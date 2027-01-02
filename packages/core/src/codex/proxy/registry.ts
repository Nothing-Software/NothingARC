export * as ProxyRegistry from "./registry.js"

import { ArcProxy } from "@opencode/schema/arc-proxy"
import type { Credential } from "@opencode/schema/credential"
import { eq, asc, sql } from "drizzle-orm"
import { Effect } from "effect"
import { CodexAccount } from "../../credential/codex.js"
import { CredentialTable } from "../../credential/sql.js"
import { Database } from "../../database/database.js"
import { protect } from "./protection.js"
import { ArcProxyBindingTable, ArcProxyTable } from "./sql.js"

export function address(input: string) {
  const url = URL.parse(input.trim())
  if (
    url &&
    (url.protocol === "http:" || url.protocol === "https:") &&
    !url.username &&
    !url.password &&
    url.pathname === "/" &&
    !url.search &&
    !url.hash
  )
    return url.origin
}

function profile(row: typeof ArcProxyTable.$inferSelect): ArcProxy.Profile {
  return {
    id: row.id,
    name: row.name,
    address: row.address,
    authenticated: row.protected_auth !== null,
  }
}

export const list = Effect.fnUntraced(function* () {
  const { db } = yield* Database.Service
  const profiles = yield* db.select().from(ArcProxyTable).orderBy(asc(ArcProxyTable.name), asc(ArcProxyTable.id)).all()
  const bindings = yield* db
    .select({
      credentialID: ArcProxyBindingTable.credential_id,
      proxyID: ArcProxyBindingTable.proxy_id,
    })
    .from(ArcProxyBindingTable)
    .all()
  return { profiles: profiles.map(profile), bindings }
})

export const save = Effect.fnUntraced(function* (input: ArcProxy.Save) {
  const { db } = yield* Database.Service
  const url = address(input.address)
  const name = input.name.trim()
  if (!name || !url) return yield* Effect.fail(new Error("Enter a proxy name and an HTTP or HTTPS proxy address."))
  if (input.auth?.username.includes(":"))
    return yield* Effect.fail(new Error("The proxy username cannot contain a colon."))
  const protectedAuth = input.auth
    ? yield* protect("Protect", Buffer.from(`${input.auth.username}:${input.auth.password}`, "utf8").toString("base64"))
    : input.auth
  if (!input.id) {
    const row = {
      id: ArcProxy.ID.create(),
      name,
      address: url,
      protected_auth: protectedAuth ?? null,
    }
    yield* db.insert(ArcProxyTable).values(row).run()
    return profile(row)
  }
  const row = yield* db
    .update(ArcProxyTable)
    .set({
      name,
      address: url,
      protected_auth:
        protectedAuth === undefined
          ? sql`case when ${ArcProxyTable.address} = ${url} then ${ArcProxyTable.protected_auth} else null end`
          : protectedAuth,
    })
    .where(eq(ArcProxyTable.id, input.id))
    .returning()
    .get()
  if (!row) return yield* Effect.fail(new Error("The proxy no longer exists."))
  return profile(row)
})

export const bind = Effect.fnUntraced(function* (credentialID: Credential.ID, proxyID: ArcProxy.ID | null) {
  const { db } = yield* Database.Service
  yield* db.transaction((tx) =>
    Effect.gen(function* () {
      const credential = yield* tx
        .select({
          integration: CredentialTable.integration_id,
          value: CredentialTable.value,
        })
        .from(CredentialTable)
        .where(eq(CredentialTable.id, credentialID))
        .get()
      if (credential?.integration !== "openai" || !CodexAccount.account(credential.value))
        return yield* Effect.fail(new Error("Choose a saved Codex account."))
      if (proxyID === null) {
        yield* tx.delete(ArcProxyBindingTable).where(eq(ArcProxyBindingTable.credential_id, credentialID)).run()
        return
      }
      const proxy = yield* tx
        .select({ id: ArcProxyTable.id })
        .from(ArcProxyTable)
        .where(eq(ArcProxyTable.id, proxyID))
        .get()
      if (!proxy) return yield* Effect.fail(new Error("The proxy no longer exists."))
      yield* tx
        .insert(ArcProxyBindingTable)
        .values({ credential_id: credentialID, proxy_id: proxyID })
        .onConflictDoUpdate({
          target: ArcProxyBindingTable.credential_id,
          set: { proxy_id: proxyID },
        })
        .run()
    }),
  )
})

export const remove = Effect.fnUntraced(function* (id: ArcProxy.ID) {
  const { db } = yield* Database.Service
  yield* db.transaction((tx) =>
    Effect.gen(function* () {
      const bound = yield* tx
        .select({ id: ArcProxyBindingTable.credential_id })
        .from(ArcProxyBindingTable)
        .where(eq(ArcProxyBindingTable.proxy_id, id))
        .limit(1)
        .get()
      if (bound) return yield* Effect.fail(new Error("Reassign accounts before deleting this proxy."))
      yield* tx.delete(ArcProxyTable).where(eq(ArcProxyTable.id, id)).run()
    }),
  )
})

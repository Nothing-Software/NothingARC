export * as CodexProxy from "./proxy.js"

import type { ArcProxy } from "@opencode/schema/arc-proxy"
import { eq } from "drizzle-orm"
import { Context, Effect, Layer } from "effect"
import { makeGlobalNode } from "@opencode/util/effect/app-node"
import type { ProxyAgent } from "undici/index.js"
import type { Credential } from "../credential.js"
import { CodexAccount } from "../credential/codex.js"
import { Database } from "../database/database.js"
import { protect } from "./proxy/protection.js"
import { ProxyRegistry } from "./proxy/registry.js"
import { relay } from "./proxy/relay.js"
import { ArcProxyBindingTable, ArcProxyTable } from "./proxy/sql.js"
import { flushTraffic, meter } from "./proxy/traffic.js"

type Db = Database.Interface["db"]
type Route = ReturnType<typeof makeRoute> & {
  proxyID: ArcProxy.ID
  address: string
  auth: string | null
}
const clients = new WeakMap<Db, Map<Credential.ID, Route>>()
const attempts = new WeakMap<Db, Set<{ proxyID: ArcProxy.ID; account: string; close: () => void }>>()
const modelEndpoint = new URL(CodexAccount.endpoint)
type FetchInput = Parameters<typeof fetch>[0]
type Send = (input: FetchInput, init: Omit<RequestInit, "dispatcher"> & { dispatcher: ProxyAgent }) => Promise<Response>

class Lifecycle extends Context.Service<Lifecycle, object>()("ARC/CodexProxy/Lifecycle") {}

export const node = makeGlobalNode({
  service: Lifecycle,
  layer: Layer.effect(
    Lifecycle,
    Effect.gen(function* () {
      const { db } = yield* Database.Service
      yield* Effect.addFinalizer(() =>
        Effect.gen(function* () {
          for (const route of clients.get(db)?.values() ?? []) route.close()
          for (const attempt of attempts.get(db) ?? []) attempt.close()
          clients.delete(db)
          attempts.delete(db)
          yield* flushTraffic(db).pipe(Effect.ignore)
        }),
      )
      return Lifecycle.of({})
    }),
  ),
  deps: [Database.node],
})

export const Fetch = Context.Reference<typeof fetch | undefined>("ARC/CodexProxy/Fetch", {
  defaultValue: () => undefined,
})

export const forAccount = Effect.fnUntraced(function* (id: Credential.ID, db: Db) {
  const binding = yield* db
    .select({ proxy: ArcProxyTable })
    .from(ArcProxyBindingTable)
    .leftJoin(ArcProxyTable, eq(ArcProxyBindingTable.proxy_id, ArcProxyTable.id))
    .where(eq(ArcProxyBindingTable.credential_id, id))
    .get()
  const pool = clients.get(db) ?? new Map<Credential.ID, Route>()
  clients.set(db, pool)
  const cached = pool.get(id)
  if (!binding) {
    cached?.close()
    pool.delete(id)
    return undefined
  }
  const row = binding.proxy
  const address = row && ProxyRegistry.address(row.address)
  if (!row || !address) return yield* Effect.fail(new Error("This Codex account requires a valid HTTP CONNECT proxy."))
  if (cached?.proxyID === row.id && cached.address === address && cached.auth === row.protected_auth) return cached
  cached?.close()
  const route = {
    ...makeRoute(address, row.protected_auth, meter(db, row.id, id)),
    proxyID: row.id,
    address,
    auth: row.protected_auth,
  }
  pool.set(id, route)
  return route
})

export const forProfile = Effect.fnUntraced(function* (
  id: ArcProxy.ID,
  db: Db,
  signIn?: { account?: Credential.ID },
) {
  const row = yield* db.select().from(ArcProxyTable).where(eq(ArcProxyTable.id, id)).get()
  const address = row && ProxyRegistry.address(row.address)
  if (!row || !address) return yield* Effect.fail(new Error("Choose a valid saved proxy."))
  const active = attempts.get(db) ?? new Set<{ proxyID: ArcProxy.ID; account: string; close: () => void }>()
  attempts.set(db, active)
  const account = signIn?.account ?? ""
  const route = makeRoute(address, row.protected_auth, meter(db, row.id, account), signIn ? "sign-in" : "codex")
  const attempt = {
    proxyID: id,
    account,
    close() {
      active.delete(attempt)
      route.close()
    },
  }
  active.add(attempt)
  return { ...route, close: attempt.close }
})

export function invalidate(db: Db, filter: { credentialID: Credential.ID } | { proxyID: ArcProxy.ID }) {
  const pool = clients.get(db)
  for (const [id, route] of pool ?? []) {
    if ("credentialID" in filter ? filter.credentialID !== id : filter.proxyID !== route.proxyID) continue
    route.close()
    pool?.delete(id)
  }
  for (const attempt of attempts.get(db) ?? []) {
    if ("credentialID" in filter ? filter.credentialID !== attempt.account : filter.proxyID !== attempt.proxyID)
      continue
    attempt.close()
  }
}

function makeRoute(
  address: string,
  auth: string | null,
  record: Parameters<typeof relay>[2],
  purpose: "codex" | "sign-in" = "codex",
) {
  let local: ReturnType<typeof relay> | undefined
  let listening: Awaited<ReturnType<typeof relay>> | undefined
  let closed = false
  const endpoint = () => {
    if (closed) return Promise.reject(new Error("The proxy assignment changed. Retry with the current assignment."))
    if (local) return local
    const open = async () => {
      const token = auth === null ? undefined : `Basic ${await Effect.runPromise(protect("Unprotect", auth))}`
      const listener = await relay(address, token, record, purpose)
      if (closed) {
        listener.close()
        throw new Error("The proxy assignment changed. Retry with the current assignment.")
      }
      listening = listener
      return listener
    }
    return (local = open().catch((error) => {
      local = undefined
      throw error
    }))
  }
  const client = async () => {
    const { ProxyAgent, fetch } = await import("undici/index.js")
    return {
      dispatcher: new ProxyAgent({
        uri: (await endpoint()).url,
        connectTimeout: 10_000,
        proxyTls: { rejectUnauthorized: true },
        requestTls: { rejectUnauthorized: true },
      }),
      // Undici implements the web Fetch interface and adds a per-call dispatcher.
      send: fetch as unknown as Send,
    }
  }
  let pending: ReturnType<typeof client> | undefined
  const request = async (input: FetchInput, init?: RequestInit) => {
    const url = new URL(typeof input === "string" || input instanceof URL ? input : input.url)
    if (
      url.username ||
      url.password ||
      !(
        (url.origin === modelEndpoint.origin && url.pathname.startsWith(`${modelEndpoint.pathname}/`)) ||
        (url.origin === "https://auth.openai.com" &&
          ["/oauth/token", "/api/accounts/deviceauth/usercode", "/api/accounts/deviceauth/token"].includes(
            url.pathname,
          ))
      )
    )
      throw new Error("The requested destination is outside the Codex proxy route.")

    if (closed) throw new Error("The proxy assignment changed. Retry with the current assignment.")
    const current = (pending ??= client())
    const { dispatcher, send } = await current.catch((error) => {
      if (pending === current) pending = undefined
      throw error
    })
    // Do not use the platform fetch or EnvHttpProxyAgent: either can bypass the proxy via NO_PROXY.
    return send(input, { ...init, dispatcher, redirect: "error" }).catch(() => {
      throw new Error("Codex could not complete the request through the assigned proxy.")
    })
  }
  // Bun's fetch type includes an optional connection hint. Never preconnect outside the dispatcher.
  return {
    fetch: Object.assign(request, {
      preconnect: () => {},
    }) satisfies typeof fetch,
    endpoint,
    close() {
      closed = true
      listening?.close()
      void pending?.then(({ dispatcher }) => dispatcher.destroy()).catch(() => {})
    },
  }
}

export * as ArcSessionAccount from "./arc-account.js"

import { createHash } from "node:crypto"
import { Integration } from "@opencode/schema/integration"
import { and, eq, inArray, sql } from "drizzle-orm"
import { Context, Effect } from "effect"
import { Bus } from "../bus.js"
import { Credential } from "../credential.js"
import { ChatGPTAccount } from "../credential/chatgpt.js"
import { CodexAccount } from "../credential/codex.js"
import { CredentialTable } from "../credential/sql.js"
import { Database } from "../database/database.js"
import type { SessionSchema } from "./schema.js"
import { SessionTable } from "./sql.js"

const metadataKey = "arc.fixedChatGPTAccount"
const autoKey = "arc.autoCodexAccount"
const jsonPath = `$."${metadataKey}"`
const autoPath = `$."${autoKey}"`
export const sharingMethod = ChatGPTAccount.method
export const chatMethods = [sharingMethod, ...CodexAccount.methods]
export const sharingEndpoint = "https://api.openai.com/v1"

/** Undefined uses the persisted selection. Null explicitly keeps the default for this turn. */
export const TurnAccount = Context.Reference<Credential.ID | null | undefined>("ARC/TurnAccount", {
  defaultValue: () => undefined,
})

export function fixedAccount(metadata: SessionSchema.Metadata | null | undefined): Credential.ID | undefined {
  const value = metadata?.[metadataKey]
  return typeof value === "string" && value !== "" ? Credential.ID.make(value) : undefined
}

// True opts in before the first selection. Subsequently the chosen ID keeps this chat on the same account.
export function automatic(metadata: SessionSchema.Metadata | null | undefined) {
  const value = metadata?.[autoKey]
  if (value === true) return true
  if (typeof value === "string" && value !== "") return Credential.ID.make(value)
}

export function preserveAccount(
  metadata: SessionSchema.Metadata,
  stored: SessionSchema.Metadata | null | undefined,
): SessionSchema.Metadata {
  const { [metadataKey]: _, [autoKey]: __, ...clean } = metadata
  const account = fixedAccount(stored)
  if (account) return { ...clean, [metadataKey]: account }
  const auto = automatic(stored)
  return auto === undefined ? clean : { ...clean, [autoKey]: auto }
}

function isChatGPTAccount(credential: Credential.Info | undefined): credential is Credential.Info {
  return (
    credential?.integrationID === "openai" &&
    credential.value.type === "oauth" &&
    (credential.value.methodID === sharingMethod || !!CodexAccount.account(credential.value))
  )
}

export const initial = Effect.fn("ArcSessionAccount.initial")(function* (
  metadata: SessionSchema.Metadata | undefined,
  pin: boolean,
) {
  const clean = metadata && preserveAccount(metadata, undefined)
  if (!pin) return clean
  const credentials = yield* Credential.Service
  const primary = (yield* credentials.list(Integration.ID.make("openai"))).at(-1)
  return isChatGPTAccount(primary) ? { ...clean, [metadataKey]: primary.id } : clean
})

export const select = Effect.fn("ArcSessionAccount.select")(function* (
  sessionID: SessionSchema.ID,
  account: Credential.ID | null,
  auto: boolean,
) {
  if (account !== null) {
    const credentials = yield* Credential.Service
    if (!isChatGPTAccount(yield* credentials.get(account))) return false
  }
  const database = yield* Database.Service
  yield* write(database.db, sessionID, auto ? true : account)
  return true
})

function binding(account: Credential.ID | null | true) {
  const clean = sql`json_remove(coalesce(${SessionTable.metadata}, '{}'), ${jsonPath}, ${autoPath})`
  if (account === null) return sql`nullif(${clean}, '{}')`
  if (account === true) return sql`json_set(${clean}, ${autoPath}, json('true'))`
  return sql`json_set(${clean}, ${jsonPath}, ${account})`
}

const notify = Effect.fn("ArcSessionAccount.notify")(function* (sessionID: SessionSchema.ID | null) {
  const bus = yield* Bus.Service
  yield* bus.publish(Credential.Event.BindingUpdated, { sessionID }, { global: true })
})

export const write = Effect.fn("ArcSessionAccount.write")(function* (
  db: Database.Interface["db"],
  sessionID: SessionSchema.ID,
  account: Credential.ID | null | true,
) {
  yield* db
    .update(SessionTable)
    .set({ metadata: binding(account) })
    .where(eq(SessionTable.id, sessionID))
    .run()
    .pipe(Effect.orDie)
  yield* notify(sessionID)
})

export const remember = Effect.fn("ArcSessionAccount.remember")(function* (
  sessionID: SessionSchema.ID,
  previous: Credential.ID | true,
  account: Credential.ID,
) {
  if (previous === account) return
  const database = yield* Database.Service
  // A manual selection made while checking quotas owns the next response.
  const changed = yield* database.db
    .update(SessionTable)
    .set({
      metadata: sql`json_set(${SessionTable.metadata}, ${autoPath}, ${account})`,
      time_updated: sql`${SessionTable.time_updated}`,
    })
    .where(
      and(
        eq(SessionTable.id, sessionID),
        sql`json_extract(${SessionTable.metadata}, ${autoPath}) = ${previous === true ? 1 : previous}`,
      ),
    )
    .returning({ id: SessionTable.id })
    .get()
    .pipe(Effect.orDie)
  if (changed) yield* notify(sessionID)
})

/** Recheck the exact preview in the transaction. An equal count can hide two chats switching places. */
export const migrate = Effect.fn("ArcSessionAccount.migrate")(function* (input: {
  source: Credential.ID
  target: Credential.ID
  confirm?: string
}) {
  const database = yield* Database.Service
  const result = yield* database.db
    .transaction((tx) =>
      Effect.gen(function* () {
        const accounts = yield* tx
          .select({ id: CredentialTable.id, value: CredentialTable.value, label: CredentialTable.label })
          .from(CredentialTable)
          .where(
            and(
              eq(CredentialTable.integration_id, Integration.ID.make("openai")),
              inArray(CredentialTable.id, [input.source, input.target]),
            ),
          )
          .all()
        const source = accounts.find((item) => item.id === input.source)
        const target = accounts.find((item) => item.id === input.target)
        if (
          source?.value.type !== "oauth" ||
          source.value.methodID !== sharingMethod ||
          target?.value.type !== "oauth" ||
          !target.value.access ||
          Credential.isInvalidated(target.value)
        )
          return "invalid" as const
        const identity = CodexAccount.account(target.value)
        if (!identity) return "invalid" as const

        const pinned = sql`json_extract(${SessionTable.metadata}, ${jsonPath}) = ${source.id}`
        const chats = yield* tx
          .select({ id: SessionTable.id })
          .from(SessionTable)
          .where(pinned)
          .orderBy(SessionTable.id)
          .all()
        const revision = createHash("sha256")
          .update(JSON.stringify([source.id, source.label, target.id, target.label, identity, chats]))
          .digest("hex")
        if (input.confirm !== undefined) {
          if (input.confirm !== revision) return "stale" as const
          if (chats.length)
            yield* tx
              .update(SessionTable)
              .set({
                metadata: binding(target.id),
                // Moving a binding should not reorder history or unarchive a chat.
                time_updated: sql`${SessionTable.time_updated}`,
              })
              .where(pinned)
              .run()
        }
        return { count: chats.length, revision, sourceLabel: source.label, targetLabel: target.label }
      }),
    )
    .pipe(Effect.orDie)
  if (input.confirm !== undefined && typeof result !== "string" && result.count > 0) yield* notify(null)
  return result
})

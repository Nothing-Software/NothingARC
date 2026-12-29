import { eq, sql } from "drizzle-orm"
import { Context, Effect } from "effect"
import { Credential } from "../credential.js"
import type { Database } from "../database/database.js"
import type { SessionSchema } from "./schema.js"
import { SessionTable } from "./sql.js"

export const metadataKey = "arc.fixedChatGPTAccount"
const jsonPath = '$."arc.fixedChatGPTAccount"'
export const sharingMethod = "chatgpt-token-sharing"
export const sharingEndpoint = "https://api.openai.com/v1"

/** Undefined uses the persisted selection. Null explicitly keeps the default for this turn. */
export const TurnAccount = Context.Reference<Credential.ID | null | undefined>("ARC/TurnAccount", {
  defaultValue: () => undefined,
})

export function fixedAccount(metadata: SessionSchema.Metadata | null | undefined): Credential.ID | undefined {
  const value = metadata?.[metadataKey]
  return typeof value === "string" && value !== "" ? Credential.ID.make(value) : undefined
}

export function preserveAccount(
  metadata: SessionSchema.Metadata,
  stored: SessionSchema.Metadata | null | undefined,
): SessionSchema.Metadata {
  const { [metadataKey]: _, ...clean } = metadata
  const account = fixedAccount(stored)
  return account === undefined ? clean : { ...clean, [metadataKey]: account }
}

export function isChatGPTAccount(credential: Credential.Info | undefined): credential is Credential.Info {
  return (
    credential?.integrationID === "openai" &&
    credential.value.type === "oauth" &&
    credential.value.methodID === sharingMethod
  )
}

export const write = Effect.fn("ArcSessionAccount.write")(function* (
  db: Database.Interface["db"],
  sessionID: SessionSchema.ID,
  account: Credential.ID | null,
) {
  yield* db
    .update(SessionTable)
    .set({
      metadata:
        account === null
          ? sql`nullif(json_remove(${SessionTable.metadata}, ${jsonPath}), '{}')`
          : sql`json_set(coalesce(${SessionTable.metadata}, '{}'), ${jsonPath}, ${account})`,
    })
    .where(eq(SessionTable.id, sessionID))
    .run()
    .pipe(Effect.orDie)
})

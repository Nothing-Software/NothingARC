export * as ChatGPTAccount from "./chatgpt.js"

import { Context, Option, Schema } from "effect"
import type { Credential } from "../credential.js"

export const method = "chatgpt-token-sharing"

export const Metadata = Schema.Struct({
  clientID: Schema.NonEmptyString,
  // Older ARC registrations stored only the issued client ID.
  sub: Schema.optional(Schema.NonEmptyString),
  email: Schema.optional(Schema.String),
  scopes: Schema.optional(Schema.Array(Schema.String)),
})
const decode = Schema.decodeUnknownOption(Metadata)

export function from(entry: Credential.Info | undefined) {
  if (entry?.integrationID !== "openai" || entry.value.type !== "oauth" || entry.value.methodID !== method) return
  const metadata = Option.getOrUndefined(decode(entry.value.metadata))
  if (metadata) return { id: entry.id, ...metadata }
}

export type Registration = NonNullable<ReturnType<typeof from>>

/** Only the pending authorization sees the selected registration. No tokens cross into the form or client. */
export const Reconnect = Context.Reference<Registration | undefined>("ARC/ChatGPTReconnect", {
  defaultValue: () => undefined,
})

/** Resolve inside the write transaction. Even the same email may have several workspace registrations. */
export function match(value: Credential.OAuth, target?: Credential.ID) {
  const identity = Schema.decodeUnknownSync(Metadata)(value.metadata)
  if (value.methodID !== method || !identity.sub) throw new Error("Missing ChatGPT registration identity")
  return (saved: readonly Credential.Info[]) => {
    const matches = saved.filter((entry) => from(entry)?.clientID === identity.clientID)
    const previous = target ? matches.find((entry) => entry.id === target) : matches[0]
    if (target && !previous) throw new Error("The selected ChatGPT account was removed or changed")
    if (!target && matches.length > 1) throw new Error("Select the ChatGPT account to reconnect")
    const registration = from(previous)
    if (registration?.sub && registration.sub !== identity.sub) throw new Error("ChatGPT account identity changed")
    return previous
  }
}

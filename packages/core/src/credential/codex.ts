export * as CodexAccount from "./codex.js"

import { Option, Schema } from "effect"
import type { Credential } from "../credential.js"

export const methods = ["chatgpt-browser", "chatgpt-headless"]
export const endpoint = "https://chatgpt.com/backend-api/codex"

const Claims = Schema.Struct({
  sub: Schema.optional(Schema.NonEmptyString),
  chatgpt_account_id: Schema.optional(Schema.NonEmptyString),
  organizations: Schema.optional(Schema.Array(Schema.Struct({ id: Schema.String }))),
  "https://api.openai.com/auth": Schema.optional(
    Schema.Struct({ chatgpt_account_id: Schema.optional(Schema.NonEmptyString) }),
  ),
})
const decode = Schema.decodeUnknownOption(Schema.fromJsonString(Claims))

// Only metadata from ARC's existing OAuth exchange. Never use a workspace or email alone to replace a login.
function claims(token: string) {
  const part = token.split(".")[1]
  if (part) return Option.getOrUndefined(decode(Buffer.from(part, "base64url").toString()))
}

function workspace(value: typeof Claims.Type | undefined) {
  return value?.chatgpt_account_id ?? value?.["https://api.openai.com/auth"]?.chatgpt_account_id
}

export function metadata(tokens: { id_token?: string; access_token: string }) {
  const identity = claims(tokens.id_token ?? "")
  const access = claims(tokens.access_token)
  const accountID =
    workspace(access) ?? workspace(identity) ?? identity?.organizations?.[0]?.id ?? access?.organizations?.[0]?.id
  const sub = access?.sub ?? identity?.sub
  return accountID ? { accountID, ...(sub ? { sub } : {}) } : undefined
}

export function account(value: Credential.Value | undefined) {
  if (value?.type !== "oauth" || !methods.includes(value.methodID)) return
  const accountID = value.metadata?.accountID
  if (typeof accountID !== "string" || !accountID) return
  const sub = value.metadata?.sub
  return { accountID, sub: typeof sub === "string" && sub ? sub : claims(value.access)?.sub }
}

export function match(value: Credential.OAuth, target?: Credential.ID) {
  const identity = account(value)
  return (saved: readonly Credential.Info[]) => {
    const matches = saved.filter((entry) => {
      const current = account(entry.value)
      return identity?.sub && current?.sub === identity.sub && current.accountID === identity.accountID
    })
    if (!target) {
      if (matches.length > 1) throw new Error("Select the Codex account to reconnect")
      return matches[0]
    }
    const previous = matches.find((entry) => entry.id === target)
    if (!previous) throw new Error("The selected Codex user or workspace changed. Sign in with the original account.")
    return previous
  }
}

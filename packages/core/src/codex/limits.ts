export * as CodexLimits from "./limits.js"

import type { UsageLimits } from "@opencode/schema/usage-limits"
import { Clock, Effect, Schema, Semaphore } from "effect"
import { Credential } from "../credential.js"
import { CodexAccount } from "../credential/codex.js"
import { Integration } from "../integration.js"
import type { Model } from "../model.js"
import type { SharedCache } from "../shared-cache.js"
import { CodexModels } from "./models.js"
import { CodexProxy } from "./proxy.js"
import { Database } from "../database/database.js"

const Window = Schema.Struct({
  usedPercent: Schema.Finite,
  windowDurationMins: Schema.NullOr(Schema.Int),
  resetsAt: Schema.NullOr(Schema.Int),
})
const Bucket = Schema.Struct({
  limitId: Schema.NullOr(Schema.String),
  planType: Schema.NullOr(Schema.String),
  primary: Schema.NullOr(Window),
  secondary: Schema.NullOr(Window),
})
const Limits = Schema.Struct({
  accountId: Schema.NullOr(Schema.String),
  rateLimits: Bucket,
  rateLimitsByLimitId: Schema.NullOr(Schema.Struct({ codex: Schema.optional(Bucket) })),
})
const Login = Schema.Struct({ type: Schema.Literal("chatgptAuthTokens") })
const workers = Semaphore.makeUnsafe(2)
type Reading = {
  access: string
  proxy: Effect.Success<ReturnType<typeof CodexProxy.forAccount>>
  read: Effect.Effect<UsageLimits.Codex | null, Error>
}
const pending = new WeakMap<Credential.Interface, Map<Credential.ID, Reading>>()

export const read = Effect.fn("CodexLimits.read")(function* (
  credentialID: Credential.ID,
  route?: { model: Model.Info; cache: SharedCache.Interface },
) {
  // Supplied by ARC's native launcher, never by a request, a project setting or PATH discovery.
  const executable = process.env.ARC_CODEX_APP_SERVER
  if (!executable) return null
  const { db } = yield* Database.Service
  const proxy = yield* CodexProxy.forAccount(credentialID, db)
  const integration = yield* Integration.Service
  const value = yield* integration.connection.resolve(
    { type: "credential", method: "oauth", id: credentialID, label: "" },
    { integrationID: Integration.ID.make("openai"), methods: CodexAccount.methods },
  )
  const identity = CodexAccount.account(value)
  if (value?.type !== "oauth" || !identity || !value.access) return null
  if (route) {
    const allowed = yield* CodexModels.catalog(route.cache, executable, credentialID, identity.accountID, value.access)
    if (!allowed(route.model)) return null
  }
  // Several desktop windows can observe the same reply. Share only the in-flight read of this grant.
  const credentials = yield* Credential.Service
  const active = pending.get(credentials) ?? new Map<Credential.ID, Reading>()
  pending.set(credentials, active)
  const current = active.get(credentialID)
  if (current?.access === value.access && current.proxy === proxy) return yield* current.read
  const read = yield* Effect.cached(
    Effect.gen(function* () {
      const limits = yield* workers.withPermit(
        Effect.tryPromise({
          try: async (signal) =>
            readWindows(
              executable,
              identity.accountID,
              value.access,
              signal,
              proxy ? (await proxy.endpoint()).url : undefined,
            ),
          catch: () => new Error("Cannot read Codex plan limits"),
        }),
      )
      const latest = (yield* credentials.get(credentialID))?.value
      if (latest?.type !== "oauth" || latest.access !== value.access) return null
      const observedAt = yield* Clock.currentTimeMillis
      return { credentialID, observedAt, ...limits }
    }).pipe(
      Effect.ensuring(
        Effect.sync(() => {
          const current = active.get(credentialID)
          if (current?.access === value.access && current.proxy === proxy) active.delete(credentialID)
        }),
      ),
    ),
  )
  active.set(credentialID, { access: value.access, proxy, read })
  return yield* read
})

async function readWindows(
  executable: string,
  accountID: string,
  accessToken: string,
  signal: AbortSignal,
  proxy?: string,
) {
  const { mkdtemp, rm } = await import("node:fs/promises")
  const { tmpdir } = await import("node:os")
  const { join, basename } = await import("node:path")
  const { connect } = await import("./server.js")
  if (basename(executable) !== (process.platform === "win32" ? "codex-app-server.exe" : "codex-app-server"))
    throw new Error("Invalid App Server executable")
  const home = await mkdtemp(join(tmpdir(), "arc-codex-"))
  try {
    const server = await connect({ executable, home, store: "ephemeral", proxy }, signal)
    try {
      // ARC owns renewal. The helper receives only the short-lived access token, never the refresh token.
      await server.call(
        "account/login/start",
        { type: "chatgptAuthTokens", accessToken, chatgptAccountId: accountID },
        Login,
      )
      const limits = await server.call("account/rateLimits/read", { excludeResetCreditDetails: true }, Limits)
      const bucket = limits.rateLimitsByLimitId?.codex ?? limits.rateLimits
      if (limits.accountId !== accountID || (bucket.limitId && bucket.limitId !== "codex"))
        throw new Error("Unexpected Codex workspace or limit bucket")
      const windows = [bucket.primary, bucket.secondary]
        .flatMap((window) => {
          if (!window?.windowDurationMins || window.windowDurationMins < 0 || window.windowDurationMins > 0xffffffff)
            return []
          const reset = window.resetsAt
          return [
            {
              minutes: window.windowDurationMins,
              usedPercent: Math.min(100, Math.max(0, window.usedPercent)),
              resetsAt: reset !== null && reset > 0 && reset <= 253_402_300_799 ? reset * 1000 : null,
            },
          ]
        })
        .sort((a, b) => a.minutes - b.minutes)
      if (!windows.length) throw new Error("Missing Codex limits")
      return { plan: bucket.planType, windows }
    } finally {
      server.close()
      await server.closed
    }
  } finally {
    await rm(home, { recursive: true, force: true, maxRetries: 3 })
  }
}

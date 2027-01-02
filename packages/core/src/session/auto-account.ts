import type { UsageLimits } from "@opencode/schema/usage-limits"
import { Clock, Effect } from "effect"
import { CodexLimits } from "../codex/limits.js"
import { CodexProxy } from "../codex/proxy.js"
import { Config } from "../config.js"
import type { Credential } from "../credential.js"
import { Database } from "../database/database.js"
import { CodexModels } from "../codex/models.js"
import { Integration } from "../integration.js"
import { ManagedPolicy } from "../managed-policy.js"
import type { Model } from "../model.js"
import { SharedCache } from "../shared-cache.js"

// The most depleted window limits the account. Prefer the earlier reset when headroom is equal.
export function bestAccount(readings: readonly (UsageLimits.Codex | null)[], now: number) {
  return readings
    .flatMap((reading) => {
      if (!reading?.windows.length) return []
      if (
        reading.windows.some(
          (window) => window.usedPercent >= 100 || (window.resetsAt !== null && window.resetsAt <= now),
        )
      )
        return []
      const limiting = reading.windows.reduce((a, b) => (a.usedPercent >= b.usedPercent ? a : b))
      return [{ id: reading.credentialID, used: limiting.usedPercent, reset: limiting.resetsAt ?? Infinity }]
    })
    .sort((a, b) => a.used - b.used || a.reset - b.reset)[0]?.id
}

export const chooseAccount = Effect.fn("ArcSessionAccount.choose")(function* (
  previous: true | Credential.ID,
  model: Model.Info,
) {
  const config = yield* Config.Service
  if (
    ManagedPolicy.decision(ManagedPolicy.statements(yield* config.entries()), "integration.connect", "openai") ===
    "deny"
  )
    return yield* new Integration.AuthorizationError({ cause: new Error("OpenAI connections are disabled by policy.") })
  const accounts = yield* CodexModels.accounts()
  const cache = yield* SharedCache.Service
  const read = (id: Credential.ID) => CodexLimits.read(id, { model, cache }).pipe(Effect.orElseSucceed(() => null))
  // The common case costs a single fresh read. A desktop snapshot cannot authorize a new request.
  if (previous !== true && accounts.includes(previous)) {
    const { db } = yield* Database.Service
    const proxy = yield* CodexProxy.forAccount(previous, db).pipe(
      Effect.mapError((cause) => new Integration.AuthorizationError({ cause })),
    )
    const current = yield* read(previous)
    if (bestAccount([current], yield* Clock.currentTimeMillis)) return previous
    if (proxy && !current)
      return yield* new Integration.AuthorizationError({
        cause: new Error(
          "Auto could not verify quota on the current proxied account. Check its proxy or choose an account explicitly.",
        ),
      })
  }
  const readings = yield* Effect.forEach(
    accounts.filter((id) => id !== previous),
    read,
    { concurrency: 2 },
  )
  const choice = bestAccount(readings, yield* Clock.currentTimeMillis)
  if (choice) return choice
  return yield* new Integration.AuthorizationError({
    cause: new Error(
      `Auto could not verify access to ${model.id} with available Codex quota. Choose another model or account.`,
    ),
  })
})

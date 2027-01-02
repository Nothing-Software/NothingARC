import { UsageLimits } from "@opencode/core/usage-limits"
import { CodexLimits } from "@opencode/core/codex/limits"
import { CodexModels } from "@opencode/core/codex/models"
import { CodexProxy } from "@opencode/core/codex/proxy"
import { ProxyRegistry } from "@opencode/core/codex/proxy/registry"
import { traffic } from "@opencode/core/codex/proxy/traffic"
import { Database } from "@opencode/core/database/database"
import { SharedCache } from "@opencode/core/shared-cache"
import { Config } from "@opencode/core/config"
import { ManagedPolicy } from "@opencode/core/managed-policy"
import { InvalidRequestError, ServiceUnavailableError } from "@opencode/protocol/errors"
import { Effect } from "effect"
import { HttpApiBuilder } from "effect/http-api"
import { Api } from "../api"
import { response } from "../location"

function localProxy<A, E, R>(operation: Effect.Effect<A, E, R>, message: string) {
  if (process.env.ARC_MANAGED_SERVER !== "1")
    return Effect.fail(new InvalidRequestError({ message: "Proxy management requires a local ARC server." }))
  return operation.pipe(Effect.mapError(() => new InvalidRequestError({ message })))
}

export const UsageHandler = HttpApiBuilder.group(Api, "server.usage", (handlers) =>
  Effect.gen(function* () {
    const cache = yield* SharedCache.Service
    return handlers
      .handle("usage.proxy.list", () => localProxy(ProxyRegistry.list(), "Could not read the saved proxies."))
      .handle("usage.proxy.save", (ctx) =>
        localProxy(
          Effect.gen(function* () {
            const profile = yield* ProxyRegistry.save(ctx.payload)
            const { db } = yield* Database.Service
            CodexProxy.invalidate(db, { proxyID: profile.id })
            return profile
          }),
          "Could not save the proxy. Check the address and authentication settings.",
        ),
      )
      .handle("usage.proxy.remove", (ctx) =>
        localProxy(
          Effect.gen(function* () {
            yield* ProxyRegistry.remove(ctx.params.proxyID)
            const { db } = yield* Database.Service
            CodexProxy.invalidate(db, { proxyID: ctx.params.proxyID })
          }),
          "Could not remove the proxy. Reassign any accounts using it first.",
        ),
      )
      .handle("usage.proxy.bind", (ctx) =>
        localProxy(
          Effect.gen(function* () {
            const { db } = yield* Database.Service
            yield* ProxyRegistry.bind(ctx.params.credentialID, ctx.payload.proxyID)
            CodexProxy.invalidate(db, { credentialID: ctx.params.credentialID })
          }),
          "Could not update the proxy assignment.",
        ),
      )
      .handle("usage.proxy.check", (ctx) =>
        localProxy(
          Effect.gen(function* () {
            const { db } = yield* Database.Service
            const route = yield* CodexProxy.forProfile(ctx.params.proxyID, db)
            yield* Effect.tryPromise({
              try: async (signal) => {
                const response = await route.fetch("https://chatgpt.com/backend-api/codex/models", {
                  method: "HEAD",
                  signal: AbortSignal.any([signal, AbortSignal.timeout(10_000)]),
                })
                await response.body?.cancel()
              },
              catch: () => new Error("Proxy connection failed."),
            }).pipe(Effect.ensuring(Effect.sync(route.close)))
          }),
          "Could not reach Codex through the saved proxy.",
        ),
      )
      .handle("usage.proxy.traffic", (ctx) =>
        localProxy(
          traffic({ day: 1, week: 7, month: 30 }[ctx.params.period]),
          "Could not read the proxy traffic totals.",
        ),
      )
      .handle(
        "usage.codexModels",
        Effect.fn("server.usage.codexModels")(function* () {
          const config = yield* Config.Service
          const policy = ManagedPolicy.statements(yield* config.entries())
          if (ManagedPolicy.decision(policy, "integration.connect", "openai") === "deny")
            return yield* response(Effect.succeed([]))
          return yield* response(CodexModels.list(cache))
        }),
      )
      .handle(
        "usage.codex",
        Effect.fn("server.usage.codex")(function* (ctx) {
          const config = yield* Config.Service
          if (
            ManagedPolicy.decision(
              ManagedPolicy.statements(yield* config.entries()),
              "integration.connect",
              "openai",
            ) === "deny"
          )
            return yield* response(Effect.succeed(null))
          return yield* response(
            CodexLimits.read(ctx.params.credentialID).pipe(
              Effect.mapError(
                () => new ServiceUnavailableError({ message: "Codex limits are unavailable", service: "codex" }),
              ),
            ),
          )
        }),
      )
      .handle(
        "usage.limits",
        Effect.fn("server.usage.limits")(function* () {
          const limits = yield* UsageLimits.Service
          return yield* response(
            limits.get().pipe(
              Effect.map((info) => info ?? null),
              Effect.mapError((error) => new ServiceUnavailableError({ message: error.message, service: "opencode" })),
            ),
          )
        }),
      )
  }),
)

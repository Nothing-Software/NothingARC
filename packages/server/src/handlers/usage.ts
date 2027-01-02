import { UsageLimits } from "@opencode/core/usage-limits"
import { CodexLimits } from "@opencode/core/codex/limits"
import { CodexModels } from "@opencode/core/codex/models"
import { SharedCache } from "@opencode/core/shared-cache"
import { Config } from "@opencode/core/config"
import { ManagedPolicy } from "@opencode/core/managed-policy"
import { ServiceUnavailableError } from "@opencode/protocol/errors"
import { Effect } from "effect"
import { HttpApiBuilder } from "effect/http-api"
import { Api } from "../api"
import { response } from "../location"

export const UsageHandler = HttpApiBuilder.group(Api, "server.usage", (handlers) =>
  Effect.gen(function* () {
    const cache = yield* SharedCache.Service
    return handlers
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

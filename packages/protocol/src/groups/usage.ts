import { Location } from "@opencode/schema/location"
import { Credential } from "@opencode/schema/credential"
import { UsageLimits } from "@opencode/schema/usage-limits"
import { Schema } from "effect"
import { HttpApiEndpoint, HttpApiGroup, OpenApi } from "effect/http-api"
import { ServiceUnavailableError } from "../errors.js"
import { LocationQuery, locationQueryOpenApi } from "./location.js"

export const UsageGroup = HttpApiGroup.make("server.usage")
  .add(
    HttpApiEndpoint.get("usage.codexModels", "/api/experimental/usage/codex-models", {
      query: LocationQuery,
      success: Location.response(Schema.Array(UsageLimits.CodexModels)),
    })
      .annotateMerge(locationQueryOpenApi)
      .annotateMerge(
        OpenApi.annotations({
          identifier: "experimental.usage.codexModels",
          summary: "List available Codex models by account",
          description:
            "Experimental: may change without compatibility guarantees. Return verified model and speed IDs per Codex connection. A null list means access could not be verified.",
        }),
      ),
  )
  .add(
    HttpApiEndpoint.get("usage.codex", "/api/experimental/usage/codex/:credentialID", {
      params: { credentialID: Credential.ID },
      query: LocationQuery,
      success: Location.response(Schema.NullOr(UsageLimits.Codex)),
      error: ServiceUnavailableError,
    })
      .annotateMerge(locationQueryOpenApi)
      .annotateMerge(
        OpenApi.annotations({
          identifier: "experimental.usage.codex",
          summary: "Read Codex plan limits",
          description:
            "Experimental: may change without compatibility guarantees. Read the selected Codex login's plan windows through the bundled App Server. Returns null for unsupported connections.",
        }),
      ),
  )
  .add(
    HttpApiEndpoint.get("usage.limits", "/api/experimental/usage/limits", {
      query: LocationQuery,
      success: Location.response(Schema.NullOr(UsageLimits.Info)),
      error: ServiceUnavailableError,
    })
      .annotateMerge(locationQueryOpenApi)
      .annotateMerge(
        OpenApi.annotations({
          identifier: "experimental.usage.limits",
          summary: "Get usage limits",
          description:
            "Return the OpenCode Go allowance and Console budgets of the OpenCode Console workspace the location is signed in to, or null when it isn't signed in.",
        }),
      ),
  )
  .annotateMerge(
    OpenApi.annotations({
      title: "usage",
      description: "Experimental usage limit routes.",
    }),
  )

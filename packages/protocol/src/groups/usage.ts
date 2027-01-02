import { Location } from "@opencode/schema/location"
import { Credential } from "@opencode/schema/credential"
import { UsageLimits } from "@opencode/schema/usage-limits"
import { ArcProxy } from "@opencode/schema/arc-proxy"
import { Schema } from "effect"
import { HttpApiEndpoint, HttpApiGroup, HttpApiSchema, OpenApi } from "effect/http-api"
import { InvalidRequestError, ServiceUnavailableError } from "../errors.js"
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
  .add(
    HttpApiEndpoint.get("usage.proxy.list", "/api/experimental/arc-proxy", {
      success: ArcProxy.Inventory,
      error: InvalidRequestError,
    }).annotateMerge(
      OpenApi.annotations({
        identifier: "experimental.arcProxy.list",
        description:
          "Experimental: may change without compatibility guarantees. List local ARC proxies and account assignments.",
      }),
    ),
  )
  .add(
    HttpApiEndpoint.post("usage.proxy.save", "/api/experimental/arc-proxy", {
      payload: ArcProxy.Save,
      success: ArcProxy.Profile,
      error: InvalidRequestError,
    }).annotateMerge(
      OpenApi.annotations({
        identifier: "experimental.arcProxy.save",
        description: "Experimental: may change without compatibility guarantees. Save a proxy on the local ARC server.",
      }),
    ),
  )
  .add(
    HttpApiEndpoint.delete("usage.proxy.remove", "/api/experimental/arc-proxy/:proxyID", {
      params: { proxyID: ArcProxy.ID },
      success: HttpApiSchema.NoContent,
      error: InvalidRequestError,
    }).annotateMerge(
      OpenApi.annotations({
        identifier: "experimental.arcProxy.remove",
        description: "Experimental: may change without compatibility guarantees. Remove an unassigned local ARC proxy.",
      }),
    ),
  )
  .add(
    HttpApiEndpoint.put("usage.proxy.bind", "/api/experimental/arc-proxy/account/:credentialID", {
      params: { credentialID: Credential.ID },
      payload: Schema.Struct({ proxyID: Schema.NullOr(ArcProxy.ID) }),
      success: HttpApiSchema.NoContent,
      error: InvalidRequestError,
    }).annotateMerge(
      OpenApi.annotations({
        identifier: "experimental.arcProxy.bind",
        description:
          "Experimental: may change without compatibility guarantees. Assign a proxy or explicitly select no proxy for a local Codex account.",
      }),
    ),
  )
  .add(
    HttpApiEndpoint.post("usage.proxy.check", "/api/experimental/arc-proxy/:proxyID/check", {
      params: { proxyID: ArcProxy.ID },
      success: HttpApiSchema.NoContent,
      error: InvalidRequestError,
    }).annotateMerge(
      OpenApi.annotations({
        identifier: "experimental.arcProxy.check",
        description:
          "Experimental: may change without compatibility guarantees. Check HTTPS connectivity through a saved proxy without sending account credentials.",
      }),
    ),
  )
  .add(
    HttpApiEndpoint.get("usage.proxy.traffic", "/api/experimental/arc-proxy/traffic/:period", {
      params: { period: Schema.Literals(["day", "week", "month"]) },
      success: Schema.Array(ArcProxy.Traffic),
      error: InvalidRequestError,
    }).annotateMerge(
      OpenApi.annotations({
        identifier: "experimental.arcProxy.traffic",
        description: "Experimental: may change without compatibility guarantees. Read local ARC proxy traffic totals.",
      }),
    ),
  )
  .annotateMerge(OpenApi.annotations({ title: "usage", description: "Experimental usage limit routes." }))

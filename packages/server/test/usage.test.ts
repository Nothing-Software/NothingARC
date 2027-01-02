import fs from "node:fs/promises"
import path from "node:path"
import { expect } from "bun:test"
import { UsageLimits } from "@opencode/core/usage-limits"
import { Money } from "@opencode/schema/money"
import { Credential } from "@opencode/schema/credential"
import { makeLocationNode } from "@opencode/util/effect/app-node"
import { Effect, Layer } from "effect"
import { tmpdir } from "../../core/test/fixture/tmpdir"
import { withEnv } from "../../core/test/fixture/env"
import { it } from "../../core/test/lib/effect"
import { ServerFetch } from "../src/fetch"

it.live("keeps local ARC proxy assignments optional and refuses to delete an assigned proxy", () =>
  withEnv({ ARC_MANAGED_SERVER: "1" }, () =>
    Effect.gen(function* () {
      const handler = yield* ServerFetch.make({
        database: { path: ":memory:" },
        fs: { filewatcher: false },
        models: { fetch: false },
      })
      const request = (method: string, route: string, value?: unknown) =>
        Effect.promise(() =>
          handler(
            new Request(`http://opencode.local/api/${route}`, {
              method,
              headers: { "content-type": "application/json" },
              ...(value === undefined ? {} : { body: JSON.stringify(value) }),
            }),
          ),
        )
      const root = "experimental/arc-proxy"
      const credential = Credential.ID.create()
      const created = yield* request("POST", "credential", {
        id: credential,
        integrationID: "openai",
        value: {
          type: "oauth",
          methodID: "chatgpt-headless",
          access: "synthetic",
          refresh: "synthetic",
          expires: 0,
          metadata: { accountID: "fixture" },
        },
      })
      expect(created.status).toBe(200)
      const saved = yield* request("POST", root, {
        name: "Corporate test proxy",
        address: "https://proxy.example.test",
      })
      expect(saved.status).toBe(200)
      const profile = yield* Effect.promise(() => saved.json())
      expect(profile).toEqual({
        id: expect.any(String),
        name: "Corporate test proxy",
        address: "https://proxy.example.test",
        authenticated: false,
      })
      const account = `${root}/account/${credential}`
      expect((yield* request("PUT", account, { proxyID: profile.id })).status).toBe(204)
      const listed = yield* request("GET", root)
      expect(yield* Effect.promise(() => listed.json())).toEqual({
        profiles: [profile],
        bindings: [{ credentialID: credential, proxyID: profile.id }],
      })
      expect((yield* request("DELETE", `${root}/${profile.id}`)).status).toBe(400)
      expect((yield* request("PUT", account, { proxyID: null })).status).toBe(204)
      expect((yield* request("DELETE", `${root}/${profile.id}`)).status).toBe(204)
      const empty = yield* request("GET", root)
      expect(yield* Effect.promise(() => empty.json())).toEqual({ profiles: [], bindings: [] })
    }),
  ),
)

/** Requests a location's usage limits from a server whose UsageLimits answers with `get`. */
const request = (get: UsageLimits.Interface["get"]) =>
  Effect.gen(function* () {
    const tmp = yield* Effect.acquireDisposable(Effect.promise(() => tmpdir("opencode-usage-endpoint-")))
    const global = path.join(tmp.path, "global")
    yield* Effect.promise(() => fs.mkdir(global))
    const handler = yield* ServerFetch.make(
      {
        database: { path: ":memory:" },
        config: { directory: global },
        fs: { filewatcher: false },
        models: { fetch: false },
      },
      {
        overrides: [
          UsageLimits.node.replace(
            makeLocationNode({
              service: UsageLimits.Service,
              layer: Layer.succeed(UsageLimits.Service, UsageLimits.Service.of({ get })),
              deps: [],
            }),
          ),
        ],
      },
    )
    const url = new URL("/api/experimental/usage/limits", "http://opencode.local")
    url.searchParams.set("location[directory]", tmp.path)
    const response = yield* Effect.promise(() => handler(new Request(url)))
    return { status: response.status, body: yield* Effect.promise(() => response.json()) }
  })

it.live("returns the usage limits of the OpenCode Console workspace a location is signed in to", () =>
  Effect.gen(function* () {
    const limits: UsageLimits.Info = {
      workspace: { id: "wrk_anomaly", usageURL: "https://opencode.ai/console/wrk_anomaly/activity/overview" },
      budgets: [
        {
          id: "rule_monthly",
          limit: Money.USD.make(50),
          spent: Money.USD.make(12.5),
          scope: "each",
          per: "set",
          coverage: "all",
          models: [],
          vendors: [],
          picked: false,
          shared: false,
          resetsAt: 1793491200000,
        },
      ],
    }
    const result = yield* request(() => Effect.succeed(limits))

    expect(result.status).toBe(200)
    expect(result.body).toMatchObject({ data: limits })
  }),
)

it.live("returns null for a location that isn't signed in to OpenCode Console", () =>
  Effect.gen(function* () {
    const result = yield* request(() => Effect.succeed(undefined))

    expect(result.status).toBe(200)
    expect(result.body).toMatchObject({ data: null })
  }),
)

it.live("excludes API keys and legacy ChatGPT logins from the Codex model catalog", () =>
  Effect.gen(function* () {
    const handler = yield* ServerFetch.make({
      database: { path: ":memory:" },
      fs: { filewatcher: false },
      models: { fetch: false },
    })
    const request = (path: string, value?: unknown) =>
      Effect.promise(() =>
        handler(
          new Request("http://opencode.local/api/" + path, {
            method: value ? "POST" : "GET",
            headers: { "content-type": "application/json" },
            body: value ? JSON.stringify({ integrationID: "openai", value, activate: false }) : undefined,
          }),
        ),
      )
    expect((yield* request("credential", { type: "key", key: "fixture" })).status).toBe(200)
    const oauth = { type: "oauth", methodID: "chatgpt-token-sharing", access: "fixture", refresh: "fixture", expires: 0 }
    expect((yield* request("credential", oauth)).status).toBe(200)
    const result = yield* request("experimental/usage/codex-models")
    expect(result.status).toBe(200)
    expect(yield* Effect.promise(() => result.json())).toMatchObject({ data: [] })
  }).pipe(Effect.scoped),
)

it.live("reports usage limits Console can't provide as unavailable", () =>
  Effect.gen(function* () {
    const result = yield* request(() =>
      Effect.fail(new UsageLimits.UnavailableError({ message: "OpenCode Console budgets are unavailable" })),
    )

    expect(result.status).toBe(503)
    expect(result.body).toMatchObject({ message: "OpenCode Console budgets are unavailable", service: "opencode" })
  }),
)

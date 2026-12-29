import { expect } from "bun:test"
import { Session } from "@opencode/schema/session"
import { Effect, Schema } from "effect"
import { it } from "../../core/test/lib/effect"
import { ServerFetch } from "../src/fetch"

const SessionResponse = Schema.Struct({ data: Schema.toEncoded(Session.Info) })
const SessionsResponse = Schema.Struct({ data: Schema.Array(Schema.toEncoded(Session.Info)) })

const makeRequest = Effect.fn(function* () {
  const handler = yield* ServerFetch.make({
    app: { version: "test" },
    database: { path: ":memory:" },
    fs: { filewatcher: false },
    models: { fetch: false },
  })
  return (path: string, method: string, body?: unknown) =>
    Effect.promise(async () => {
      const response = await handler(
        new Request(`http://opencode.local${path}`, {
          method,
          headers: { "content-type": "application/json" },
          body: body === undefined ? undefined : JSON.stringify(body),
        }),
      )
      expect(response.status).toBe(method === "PATCH" || method === "PUT" ? 204 : 200)
      return response.status === 204 ? undefined : response.json()
    })
})

it.live("updates session metadata through PATCH", () =>
  Effect.gen(function* () {
    const request = yield* makeRequest()
    const created = Schema.decodeUnknownSync(SessionResponse)(
      yield* request("/api/session", "POST", { metadata: { source: "create", stale: true } }),
    )
    yield* request(`/api/session/${created.data.id}`, "PATCH", { metadata: { source: "patch" } })
    const updated = Schema.decodeUnknownSync(SessionResponse)(yield* request(`/api/session/${created.data.id}`, "GET"))

    expect(updated.data.metadata).toEqual({ source: "patch" })
  }).pipe(Effect.scoped),
)

it.live("keeps ARC account choices separate across chats and ordinary metadata updates", () =>
  Effect.gen(function* () {
    const request = yield* makeRequest()
    // Keep an unrelated API key primary so no test OAuth token is used for model discovery.
    yield* request("/api/credential", "POST", {
      integrationID: "openai",
      label: "Fixture primary",
      value: { type: "key", key: "fixture" },
    })
    const accounts = yield* Effect.forEach(
      Array.from({ length: 10 }, (_, index) => index),
      (index) =>
        request("/api/credential", "POST", {
          integrationID: "openai",
          label: `Fixture account ${index}`,
          activate: false,
          value: {
            type: "oauth",
            methodID: "chatgpt-token-sharing",
            access: "fixture",
            refresh: "fixture",
            expires: 0,
          },
        }).pipe(Effect.map(Schema.decodeUnknownSync(Schema.Struct({ data: Schema.Struct({ id: Schema.String }) })))),
    )
    const chats = yield* Effect.forEach(["First", "Second"], (title) =>
      request("/api/session", "POST", { title, metadata: { source: "create" } }).pipe(
        Effect.map(Schema.decodeUnknownSync(SessionResponse)),
      ),
    )
    const path = (index: number) => `/api/session/${chats[index].data.id}`
    const accountAt = (index: number) => accounts[index].data.id
    const get = (index: number) =>
      request(path(index), "GET").pipe(
        Effect.map((body) => Schema.decodeUnknownSync(SessionResponse)(body).data.metadata),
      )
    yield* Effect.all(
      [
        request(`${path(0)}/arc-account`, "PUT", { accountID: accountAt(0) }),
        request(`${path(1)}/arc-account`, "PUT", { accountID: accountAt(9) }),
      ],
      { concurrency: "unbounded" },
    )
    yield* request(path(0), "PATCH", { metadata: { source: "patch" } })
    expect(yield* get(0)).toEqual({ source: "patch", "arc.fixedChatGPTAccount": accountAt(0) })
    expect(yield* get(1)).toEqual({ source: "create", "arc.fixedChatGPTAccount": accountAt(9) })
    yield* request(`${path(0)}/arc-account`, "PUT", { accountID: null })
    expect(yield* get(0)).toEqual({ source: "patch" })
    expect(yield* get(1)).toEqual({ source: "create", "arc.fixedChatGPTAccount": accountAt(9) })
  }).pipe(Effect.scoped),
)

it.live("archives and unarchives a session through PATCH", () =>
  Effect.gen(function* () {
    const request = yield* makeRequest()
    const created = Schema.decodeUnknownSync(SessionResponse)(yield* request("/api/session", "POST", {}))
    const get = () =>
      request(`/api/session/${created.data.id}`, "GET").pipe(
        Effect.map((body) => Schema.decodeUnknownSync(SessionResponse)(body).data),
      )
    const listed = (archived: boolean) =>
      request(`/api/session?archived=${archived}`, "GET").pipe(
        Effect.map((body) => Schema.decodeUnknownSync(SessionsResponse)(body).data.map((item) => item.id)),
      )

    yield* request(`/api/session/${created.data.id}`, "PATCH", { archived: true })
    expect((yield* get()).time.archived).toBeNumber()
    expect(yield* listed(true)).toContain(created.data.id)
    expect(yield* listed(false)).not.toContain(created.data.id)

    yield* request(`/api/session/${created.data.id}`, "PATCH", { archived: false })
    expect((yield* get()).time.archived).toBeUndefined()
    expect(yield* listed(false)).toContain(created.data.id)
  }).pipe(Effect.scoped),
)

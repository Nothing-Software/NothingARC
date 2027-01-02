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
  return (path: string, method: string, body?: unknown, status = method === "PATCH" || method === "PUT" ? 204 : 200) =>
    Effect.promise(async () => {
      const response = await handler(
        new Request(`http://opencode.local${path}`, {
          method,
          headers: { "content-type": "application/json" },
          body: body === undefined ? undefined : JSON.stringify(body),
        }),
      )
      expect(response.status).toBe(status)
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
    const auto = { experimental: { auto: true } }
    yield* request(`${path(0)}/arc-account`, "PUT", { accountID: null, ...auto })
    expect(yield* get(0)).toEqual({ source: "patch", "arc.autoCodexAccount": true })
    yield* request(`${path(0)}/arc-account`, "PUT", { accountID: accountAt(0), ...auto }, 400)
    yield* request(path(0), "PATCH", { metadata: { "arc.autoCodexAccount": "forged", tag: 1 } })
    expect(yield* get(0)).toEqual({ tag: 1, "arc.autoCodexAccount": true })
    yield* request(`${path(0)}/arc-account`, "PUT", { accountID: accountAt(0) })
    expect(yield* get(0)).toEqual({ tag: 1, "arc.fixedChatGPTAccount": accountAt(0) })
    yield* request(`${path(0)}/arc-account`, "PUT", { accountID: null, ...auto })
    yield* request(`${path(0)}/arc-account`, "PUT", { accountID: null })
    expect(yield* get(0)).toEqual({ tag: 1 })
  }).pipe(Effect.scoped),
)

it.live("moves only the confirmed ChatGPT bindings to Codex, including archived chats", () =>
  Effect.gen(function* () {
    const request = yield* makeRequest()
    const create = (label: string, methodID: string) =>
      request("/api/credential", "POST", {
        integrationID: "openai",
        label,
        activate: false,
        value: {
          type: "oauth",
          methodID,
          access: "fixture",
          refresh: "fixture",
          expires: 0,
          metadata: { accountID: label, sub: "fixture" },
        },
      }).pipe(Effect.map(Schema.decodeUnknownSync(Schema.Struct({ data: Schema.Struct({ id: Schema.String }) }))))
    yield* request("/api/credential", "POST", { integrationID: "openai", value: { type: "key", key: "fixture" } })
    const source = (yield* create("Old", "chatgpt-token-sharing")).data.id
    const target = (yield* create("Work", "chatgpt-browser")).data.id
    const other = (yield* create("Personal", "chatgpt-headless")).data.id
    const chat = (title: string) =>
      request("/api/session", "POST", { title, metadata: { title } }).pipe(
        Effect.map((body) => "/api/session/" + Schema.decodeUnknownSync(SessionResponse)(body).data.id),
      )
    const first = yield* chat("First")
    const archived = yield* chat("Archive")
    const separate = yield* chat("Other")
    const pin = (path: string, accountID: string) => request(path + "/arc-account", "PUT", { accountID })
    const read = (path: string) =>
      request(path, "GET").pipe(Effect.map((body) => Schema.decodeUnknownSync(SessionResponse)(body).data))
    yield* pin(first, source)
    yield* pin(archived, source)
    yield* request(archived, "PATCH", { archived: true })
    yield* pin(separate, other)
    const route = "/api/experimental/session/arc-account/migrate"
    const pair = { source, target }
    const preview = Schema.decodeUnknownSync(
      Schema.Struct({ data: Schema.Struct({ count: Schema.Number, revision: Schema.String }) }),
    )
    const before = preview(yield* request(route, "POST", pair)).data
    expect(before.count).toBe(2)
    expect((yield* read(first)).metadata?.["arc.fixedChatGPTAccount"]).toBe(source)
    yield* request(route, "POST", { source: target, target: source }, 400)
    yield* request(route, "POST", { source, target: other, confirm: before.revision }, 409)
    yield* pin(first, other)
    yield* pin(separate, source)
    yield* request(route, "POST", { ...pair, confirm: before.revision }, 409)
    expect((yield* read(archived)).metadata?.["arc.fixedChatGPTAccount"]).toBe(source)
    const current = preview(yield* request(route, "POST", pair)).data
    const saved = yield* read(archived)
    yield* request(route, "POST", { ...pair, confirm: current.revision })
    expect((yield* read(first)).metadata?.["arc.fixedChatGPTAccount"]).toBe(other)
    expect((yield* read(separate)).metadata).toEqual({ title: "Other", "arc.fixedChatGPTAccount": target })
    const after = yield* read(archived)
    expect(after.metadata).toEqual({ title: "Archive", "arc.fixedChatGPTAccount": target })
    expect(after.time).toEqual(saved.time)
    expect(preview(yield* request(route, "POST", pair)).data.count).toBe(0)
    yield* pin(separate, source)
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

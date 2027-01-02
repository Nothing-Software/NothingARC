import { expect } from "bun:test"
import { Global } from "@opencode/util/global"
import { Effect, Layer } from "effect"
import { once } from "node:events"
import { createServer } from "node:http"
import { CodexProxy } from "../src/codex/proxy.js"
import { ProxyRegistry } from "../src/codex/proxy/registry.js"
import { traffic } from "../src/codex/proxy/traffic.js"
import { Credential } from "../src/credential.js"
import { CredentialTable } from "../src/credential/sql.js"
import { Database } from "../src/database/database.js"
import { Integration } from "../src/integration.js"
import { withEnv } from "./fixture/env.js"
import { testEffect } from "./lib/effect.js"

const it = testEffect(Database.layer().pipe(Layer.provide(Global.layerWith({}))))

it.live(
  "requires the selected proxy even with NO_PROXY and leaves unassigned accounts alone",
  withEnv({ NO_PROXY: "*", no_proxy: "*" }, () =>
    Effect.gen(function* () {
      const requests: string[] = []
      const server = yield* Effect.acquireRelease(
        Effect.promise(async () => {
          const proxy = createServer()
          proxy.on("connect", (request, socket) => {
            requests.push(request.url ?? "")
            socket.end("HTTP/1.1 407 Proxy Authentication Required\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
          })
          proxy.listen(0, "127.0.0.1")
          await once(proxy, "listening")
          return proxy
        }),
        (proxy) => Effect.sync(() => proxy.close()),
      )
      const endpoint = server.address()
      if (!endpoint || typeof endpoint === "string") throw new Error("Missing test proxy address")
      const proxy = yield* ProxyRegistry.save({
        name: "Rejecting proxy",
        address: `http://127.0.0.1:${endpoint.port}`,
      })
      const account = Credential.ID.create()
      const { db } = yield* Database.Service
      yield* db
        .insert(CredentialTable)
        .values({
          id: account,
          integration_id: Integration.ID.make("openai"),
          label: "Codex test account",
          value: Credential.OAuth.make({
            type: "oauth",
            methodID: Integration.MethodID.make("chatgpt-headless"),
            access: "synthetic",
            refresh: "synthetic",
            expires: 0,
            metadata: { accountID: "test-account" },
          }),
        })
        .run()
      expect(yield* CodexProxy.forAccount(account, db)).toBeUndefined()
      yield* ProxyRegistry.bind(account, proxy.id)
      const route = yield* CodexProxy.forAccount(account, db)
      if (!route) throw new Error("Proxy assignment was not saved")
      yield* Effect.addFinalizer(() => Effect.sync(route.close))
      yield* Effect.promise(async () => {
        await expect(
          route.fetch("https://chatgpt.com/backend-api/codex/responses", {
            method: "POST",
            body: "synthetic prompt",
            signal: AbortSignal.timeout(5000),
          }),
        ).rejects.toThrow("through the assigned proxy")
      })
      expect(requests).toEqual(["chatgpt.com:443"])
      expect(yield* traffic(1)).toMatchObject([
        {
          proxyID: proxy.id,
          account,
          failed: 1,
          connected: 0,
          sent: 0,
          received: 0,
        },
      ])
      expect(yield* ProxyRegistry.remove(proxy.id).pipe(Effect.result)).toMatchObject({ _tag: "Failure" })
      yield* ProxyRegistry.bind(account, null)
      expect(yield* CodexProxy.forAccount(account, db)).toBeUndefined()
    }),
  ),
)

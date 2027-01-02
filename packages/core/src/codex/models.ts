export * as CodexModels from "./models.js"

import { Effect, Schema } from "effect"
import { Credential } from "../credential.js"
import { CodexAccount } from "../credential/codex.js"
import { Integration } from "../integration.js"
import { Model } from "../model.js"
import { SharedCache } from "../shared-cache.js"
import { CodexProxy } from "./proxy.js"
import { Database } from "../database/database.js"

const Package = Schema.Struct({ version: Schema.NonEmptyString, variant: Schema.Literal("codex-app-server") })

export const accounts = Effect.fn("CodexModels.accounts")(function* () {
  const credentials = yield* Credential.Service
  return (yield* credentials.list(Integration.ID.make("openai")))
    .filter((entry) => CodexAccount.account(entry.value) && !Credential.isInvalidated(entry.value))
    .map((entry) => entry.id)
    .reverse()
})

export const list = Effect.fn("CodexModels.list")(function* (cache: SharedCache.Interface) {
  const ids = yield* accounts()
  if (!ids.length) return []
  const integration = yield* Integration.Service
  const models = yield* Model.Service
  const available = (yield* models.available()).filter((model) => model.providerID === "openai")
  const read = Effect.fn("CodexModels.forAccount")(function* (id: Credential.ID) {
    const executable = process.env.ARC_CODEX_APP_SERVER
    if (!executable || !available.length) return null
    const grant = yield* integration.connection.resolve(
      { type: "credential", method: "oauth", id, label: "" },
      { integrationID: Integration.ID.make("openai"), methods: CodexAccount.methods },
    )
    const identity = CodexAccount.account(grant)
    if (!identity || grant?.type !== "oauth" || !grant.access) return null
    const allowed = yield* catalog(cache, executable, id, identity.accountID, grant.access)
    return available.filter(allowed).map((model) => model.id)
  })
  return yield* Effect.forEach(
    ids,
    (credentialID) =>
      read(credentialID).pipe(
        Effect.orElseSucceed(() => null),
        Effect.map((models) => ({ credentialID, models })),
      ),
    { concurrency: 2 },
  )
})

export const catalog = Effect.fn("CodexModels.catalog")(function* (
  cache: SharedCache.Interface,
  executable: string,
  credentialID: Credential.ID,
  accountID: string,
  access: string,
) {
  const { db } = yield* Database.Service
  const proxy = yield* CodexProxy.forAccount(credentialID, db)
  // App Server model/list can return its bundled defaults offline. Only the workspace catalog
  // can qualify an account for Auto. The account card still works without this lookup.
  const { OpenAISubscriptionModels } = yield* Effect.promise(
    () => import("../plugin/provider/openai-subscription-models.js"),
  )
  const models = yield* cache.get({
    key: `arc-codex-models:${credentialID}:${proxy?.proxyID ?? "direct"}:${SharedCache.fingerprint(access)}`,
    interval: "1 minute",
    keep: () => false,
    load: Effect.tryPromise({
      try: async (signal) => {
        const { readFile } = await import("node:fs/promises")
        const { dirname, join } = await import("node:path")
        const file = join(dirname(executable), "..", "codex-package.json")
        const { version } = Schema.decodeUnknownSync(Schema.fromJsonString(Package))(await readFile(file, "utf8"))
        const url = new URL(`${CodexAccount.endpoint}/models`)
        url.searchParams.set("client_version", version)
        const response = await (proxy?.fetch ?? fetch)(url, {
          headers: { authorization: `Bearer ${access}`, "chatgpt-account-id": accountID, originator: "opencode" },
          redirect: "error",
          signal: AbortSignal.any([signal, AbortSignal.timeout(5000)]),
        })
        if (!response.ok) throw new Error("Codex catalog unavailable")
        return OpenAISubscriptionModels.catalog(
          Schema.decodeUnknownSync(OpenAISubscriptionModels.Listed)(await response.json()),
        )
      },
      catch: () => new Error("Cannot verify Codex models"),
    }),
  })
  return (model: Model.Info) => OpenAISubscriptionModels.allowed(models, model)
})

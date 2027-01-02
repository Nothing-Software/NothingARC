import { Schema } from "effect"
import { connect } from "../../src/codex/server.js"

export { connect, type Profile } from "../../src/codex/server.js"

const Window = Schema.Struct({
  usedPercent: Schema.Number,
  windowDurationMins: Schema.NullOr(Schema.Number),
  resetsAt: Schema.NullOr(Schema.Number),
})
const Limits = Schema.Struct({
  accountId: Schema.String,
  rateLimits: Schema.Struct({
    primary: Schema.NullOr(Window),
    secondary: Schema.NullOr(Window),
  }),
})
const Sessions = Schema.Struct({
  sessions: Schema.Array(
    Schema.Struct({
      isActive: Schema.Boolean,
      userId: Schema.NullOr(Schema.String),
      selectedWorkspaceAccountId: Schema.NullOr(Schema.String),
    }),
  ),
})

export async function account(server: Awaited<ReturnType<typeof connect>>) {
  const info = await server.call(
    "account/read",
    { refreshToken: false },
    Schema.Struct({
      account: Schema.Struct({
        type: Schema.Literal("chatgpt"),
        planType: Schema.String,
        email: Schema.NullOr(Schema.String),
      }),
    }),
  )
  const list = await server.call("accountSession/list", { refreshWorkspaceMetadata: false }, Sessions)
  const active = list.sessions.find((session) => session.isActive)
  const quota = await server.call("account/rateLimits/read", { excludeResetCreditDetails: true }, Limits)
  if (!active?.userId || active.selectedWorkspaceAccountId !== quota.accountId)
    throw new Error("Unverified Codex account")
  return { ...info.account, userID: active.userId, workspaceID: quota.accountId, quota: quota.rateLimits }
}

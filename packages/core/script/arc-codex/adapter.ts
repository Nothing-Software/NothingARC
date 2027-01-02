// Opt-in experiment only. A Codex turn can issue several model requests. ARC owns each individual step.
import { AIError, StreamEvent, type TextRequest } from "@opencode/ai/effect"
import { Effect, Schema, Stream } from "effect"
import { account, connect, type Profile } from "./server.js"

const Thread = Schema.Struct({
  isolatedDynamicTools: Schema.Literal(true),
  thread: Schema.Struct({ id: Schema.String }),
})
const Turn = Schema.Struct({ turn: Schema.Struct({ id: Schema.String, status: Schema.String }) })
const toolCall = Schema.decodeUnknownSync(
  Schema.Struct({
    threadId: Schema.String,
    turnId: Schema.String,
    callId: Schema.String,
    tool: Schema.String,
    arguments: Schema.Unknown,
  }),
)
const delta = Schema.decodeUnknownSync(Schema.Struct({ itemId: Schema.String, delta: Schema.String }))
type Account = Awaited<ReturnType<typeof account>>
type Input = Pick<TextRequest, "messages" | "system" | "tools">

export function stream(profile: Profile, expected: Account, request: Input, refresh: () => void) {
  const fail = (error: unknown) =>
    new AIError({
      reason: new AIError.InvalidRequest({ message: error instanceof Error ? error.message : "Codex probe failed" }),
    })
  return Stream.unwrap(
    Effect.gen(function* () {
      const server = yield* Effect.acquireRelease(
        Effect.tryPromise({ try: () => connect(profile), catch: fail }),
        (server) => Effect.sync(server.close),
      )
      return Stream.fromAsyncIterable(step(server, expected, request, refresh), fail)
    }),
  )
}

async function* step(
  server: Awaited<ReturnType<typeof connect>>,
  expected: Account,
  request: Input,
  refresh: () => void,
) {
  const current = await account(server)
  if (current.userID !== expected.userID || current.workspaceID !== expected.workspaceID)
    throw new Error("The selected Codex profile changed")
  const tools = request.tools.map((tool) => {
    if (tool.type !== "tool" || tool.async || tool.freeform) throw new Error("Unsupported tool in Codex probe")
    return { name: tool.name, description: tool.description, inputSchema: tool.inputSchema, deferLoading: false }
  })
  const start = await server.call(
    "thread/start",
    {
      ephemeral: true,
      isolatedDynamicTools: true,
      environments: [],
      baseInstructions: request.system.map((part) => part.text).join("\n"),
      developerInstructions: "Use only the supplied tools. Continue from the supplied conversation.",
      dynamicTools: tools,
    },
    Thread,
  )
  const threadId = start.thread.id
  const messages = request.messages.slice()
  const last = messages.at(-1)
  if (last?.role !== "tool" && last?.role !== "user") throw new Error("Unsupported step input")
  // The RPC requires new user input even after replaying tool output. This synthetic continuation is probe-only.
  const input =
    last.role === "tool"
      ? [{ type: "text", text: "Continue from the tool result." }]
      : last.content.map((part) => {
          if (part.type !== "text") throw new Error("Only text input is supported")
          return { type: "text", text: part.text }
        })
  if (last.role === "user") messages.pop()
  const items = messages.flatMap((message) =>
    message.content.map((part) => {
      switch (part.type) {
        case "text":
          return {
            type: "message",
            role: message.role === "system" ? "developer" : message.role,
            content: [{ type: message.role === "assistant" ? "output_text" : "input_text", text: part.text }],
          }
        case "tool-call":
          return { type: "function_call", call_id: part.id, name: part.name, arguments: JSON.stringify(part.input) }
        case "tool-result":
          return { type: "function_call_output", call_id: part.id, output: JSON.stringify(part.result.value) }
        default:
          throw new Error("Unsupported history part: " + part.type)
      }
    }),
  )
  if (items.length) await server.call("thread/inject_items", { threadId, items }, Schema.Unknown)
  const started = await server.call("turn/start", { threadId, input, effort: "low" }, Turn)
  const turnId = started.turn.id
  let pending: ReturnType<typeof toolCall> | undefined
  let textID: string | undefined
  while (true) {
    const frame = await server.read()
    if (frame.error) throw new Error("Codex RPC failed")
    if (frame.id !== undefined && frame.method && frame.method !== "item/tool/call")
      throw new Error("Unexpected Codex action")
    switch (frame.method) {
      case "item/agentMessage/delta": {
        const part = delta(frame.params)
        if (textID !== part.itemId) {
          if (textID) yield StreamEvent.textEnd({ id: textID })
          textID = part.itemId
          yield StreamEvent.textStart({ id: textID })
        }
        yield StreamEvent.textDelta({ id: textID, text: part.delta })
        break
      }
      case "account/rateLimits/updated":
        refresh()
        break
      case "item/tool/call": {
        const call = toolCall(frame.params)
        if (pending || call.threadId !== threadId || call.turnId !== turnId || !tools.some((t) => t.name === call.tool))
          throw new Error("Unexpected or concurrent tool call")
        pending = call
        // Replying to the tool would let Codex run another model request behind SessionRunner.
        server.send({ id: 100, method: "turn/interrupt", params: { threadId, turnId } })
        break
      }
      case "turn/completed": {
        const result = Schema.decodeUnknownSync(Turn)(frame.params).turn
        if (result.id !== turnId || result.status !== (pending ? "interrupted" : "completed"))
          throw new Error("Unexpected Codex completion: " + result.status)
        if (textID) yield StreamEvent.textEnd({ id: textID })
        if (pending) yield StreamEvent.toolCall({ id: pending.callId, name: pending.tool, input: pending.arguments })
        yield StreamEvent.finish({ reason: pending ? "tool-calls" : "stop" })
        return
      }
    }
  }
}

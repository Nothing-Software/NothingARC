import { Message, SystemPart } from "@opencode/ai/effect"
import { Effect, Stream } from "effect"
import { stream } from "./adapter.js"
import { account, connect, type Profile } from "./server.js"

const executable = process.env.ARC_PROBE_BIN
const home = process.env.ARC_PROBE_HOME
if (!executable || !home) throw new Error("Set ARC_PROBE_BIN and ARC_PROBE_HOME to absolute paths")
const profile: Profile = { executable, home, store: process.argv.includes("--default-store") ? "default" : "keyring" }
const server = await connect(profile)
const expected = await account(server).finally(server.close)
console.log("Verified Codex profile", { windows: Object.values(expected.quota).filter(Boolean).length })

// A real model request must be explicit. Only send a fixed prompt and never print account or message content.
if (process.argv.includes("--chat")) {
  const request = {
    messages: [Message.user("Reply with ARC_PROBE only.")],
    system: [SystemPart.make("Follow the text instruction. Do not use tools.")],
    tools: [],
  }
  const result = { text: "", updates: 0 }
  await Effect.runPromise(
    stream(profile, expected, request, () => result.updates++).pipe(
      Stream.runForEach((event) =>
        Effect.sync(() => {
          if (event.type === "text-delta") result.text += event.text
        }),
      ),
    ),
  )
  if (result.text.trim() !== "ARC_PROBE") throw new Error("Unexpected Codex reply")
  console.log("Received expected reply", { updates: result.updates })
}

import { spawn } from "node:child_process"
import path from "node:path"
import { createInterface } from "node:readline"
import { Schema } from "effect"

const Frame = Schema.Struct({
  id: Schema.optional(Schema.Union([Schema.Number, Schema.String])),
  method: Schema.optional(Schema.String),
  params: Schema.optional(Schema.Unknown),
  result: Schema.optional(Schema.Unknown),
  error: Schema.optional(Schema.Unknown),
})
const decode = Schema.decodeUnknownSync(Schema.fromJsonString(Frame))

export interface Profile {
  executable: string
  home: string
  store: "keyring" | "default" | "ephemeral"
  proxy?: string
}

/** Private stdio connection. Never inherit ARC service credentials or use a project as the working directory. */
export async function connect(profile: Profile, signal?: AbortSignal) {
  if (!path.isAbsolute(profile.executable) || !path.isAbsolute(profile.home)) throw new Error("Absolute paths required")
  signal?.throwIfAborted()
  const env = Object.fromEntries(
    Object.entries(process.env).filter(
      ([key]) =>
        !/^(?:CODEX|OPENAI|OPENCODE|ARC|CHATGPT)_/i.test(key) &&
        (!profile.proxy || !/^(?:HTTPS?|ALL|NO)_PROXY$/i.test(key)),
    ),
  )
  const child = spawn(
    profile.executable,
    [
      "--listen",
      "stdio://",
      "--forced-login-method",
      "chatgpt",
      "-c",
      "check_for_update_on_startup=false",
      "-c",
      "analytics.enabled=false",
      ...(profile.store === "default" ? [] : ["-c", `cli_auth_credentials_store="${profile.store}"`]),
      "-c",
      "features.plugins=false",
      "-c",
      "features.apps=false",
    ],
    {
      cwd: profile.home,
      env: {
        ...env,
        CODEX_HOME: profile.home,
        ...(profile.proxy ? { HTTP_PROXY: profile.proxy, HTTPS_PROXY: profile.proxy, ALL_PROXY: profile.proxy } : {}),
      },
      windowsHide: true,
      stdio: ["pipe", "pipe", "ignore"],
    },
  )
  const closed = new Promise<void>((resolve) => child.once("close", () => resolve()))
  const lines = createInterface({ input: child.stdout, crlfDelay: Infinity })
  const frames = lines[Symbol.asyncIterator]()
  const close = () => {
    signal?.removeEventListener("abort", close)
    clearTimeout(deadline)
    lines.close()
    child.stdin.destroy()
    if (child.exitCode === null) child.kill()
  }
  const deadline = setTimeout(close, profile.store === "ephemeral" ? 15_000 : 60_000)
  signal?.addEventListener("abort", close, { once: true })
  child.once("error", close)
  child.stdin.once("error", close)
  const send = (frame: typeof Frame.Type) => child.stdin.write(JSON.stringify(frame) + "\n")
  const read = async () => {
    const line = await frames.next()
    if (line.done) throw new Error("Codex App Server stopped or timed out")
    if (line.value.length > 1024 * 1024) throw new Error("Oversized Codex RPC frame")
    return decode(line.value)
  }
  let sequence = 0
  // Only initialization and setup use request/response. Once a step starts, consume every frame in order.
  async function call<S extends Schema.Decoder<unknown>>(method: string, params: unknown, schema: S) {
    const id = ++sequence
    send({ id, method, params })
    while (true) {
      const frame = await read()
      if (frame.method && frame.id !== undefined) throw new Error("Unexpected request during " + method)
      if (frame.id !== id) continue
      if (frame.error) throw new Error("Codex rejected " + method)
      return Schema.decodeUnknownSync(schema)(frame.result)
    }
  }
  try {
    await call(
      "initialize",
      {
        clientInfo: { name: "nothing-arc", title: "ARC", version: "1.0.0" },
        capabilities: { experimentalApi: true },
      },
      Schema.Unknown,
    )
    send({ method: "initialized", params: {} })
    return { call, send, read, close, closed }
  } catch (error) {
    close()
    await closed
    throw error
  }
}

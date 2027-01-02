import { randomBytes, timingSafeEqual } from "node:crypto"
import { createServer, request as httpRequest } from "node:http"
import { request as httpsRequest } from "node:https"
import { isIP, type AddressInfo } from "node:net"
import type { Duplex } from "node:stream"

export type TrafficEvent = { kind: "sent" | "received"; bytes: number } | { kind: "connected" | "failed" }

const realm = "ARC account proxy"
const providerDomains = [
  "chatgpt.com",
  "openai.com",
  "oaistatic.com",
  "oaiusercontent.com",
  "challenges.cloudflare.com",
]

/** Authenticated local CONNECT listener. The only possible outbound socket is to the configured proxy. */
export async function relay(
  address: string,
  upstreamAuth: string | undefined,
  record: (event: TrafficEvent) => void,
  purpose: "codex" | "sign-in" = "codex",
) {
  const upstream = new URL(address)
  const dial = upstream.protocol === "https:" ? httpsRequest : httpRequest
  const username = randomBytes(16).toString("hex")
  const password = randomBytes(32).toString("hex")
  const expected = Buffer.from(`Basic ${Buffer.from(`${username}:${password}`).toString("base64")}`)
  const host = "127.0.0.1"
  const clients = new Set<Duplex>()
  const server = createServer({ headersTimeout: 5000, requestTimeout: 5000, maxHeaderSize: 8192 }, (_, response) => {
    response.writeHead(405, { Connection: "close" }).end()
  })
  server.maxConnections = 32
  server.on("connection", (socket) => {
    clients.add(socket)
    socket.setTimeout(5000, () => socket.destroy())
    socket.once("close", () => clients.delete(socket))
  })
  server.on("connect", (incoming, client, head) => {
    client.on("error", () => client.destroy())
    const supplied = Buffer.from(incoming.headers["proxy-authorization"] ?? "")
    if (supplied.length !== expected.length || !timingSafeEqual(supplied, expected)) {
      client.end(
        `HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm="${realm}"\r\nConnection: close\r\nContent-Length: 0\r\n\r\n`,
      )
      return
    }
    const authority = incoming.url ?? ""
    const destination = /^([a-z0-9.-]+):443$/i.exec(authority)?.[1]?.toLowerCase()
    // The isolated sign-in browser may need the organization's identity provider.
    // DNS and the organization's destination policy remain with the assigned proxy.
    const allowed =
      destination &&
      (purpose === "sign-in"
        ? destination.includes(".") && !destination.endsWith(".localhost") && isIP(destination) === 0
        : providerDomains.some((domain) => destination === domain || destination.endsWith(`.${domain}`)))
    if (!destination || !allowed) {
      record({ kind: "failed" })
      client.end("HTTP/1.1 403 Forbidden\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
      return
    }
    const request = dial(upstream, {
      agent: false,
      method: "CONNECT",
      path: `${destination}:443`,
      headers: {
        host: `${destination}:443`,
        ...(upstreamAuth ? { "proxy-authorization": upstreamAuth } : {}),
      },
      rejectUnauthorized: true,
    })
    const deadline = setTimeout(() => request.destroy(new Error("Proxy CONNECT timed out.")), 10_000)
    deadline.unref()
    const failed = () => {
      clearTimeout(deadline)
      record({ kind: "failed" })
      client.end("HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
    }
    client.once("close", () => {
      clearTimeout(deadline)
      request.destroy()
    })
    request.once("error", failed)
    request.once("response", (response) => {
      response.destroy()
      failed()
    })
    request.once("connect", (response, socket, buffered) => {
      clearTimeout(deadline)
      if (response.statusCode !== 200 || client.destroyed) {
        socket.destroy()
        if (!client.destroyed) failed()
        return
      }
      record({ kind: "connected" })
      incoming.socket.setTimeout(0)
      client.write("HTTP/1.1 200 Connection Established\r\n\r\n")
      if (head.length) {
        record({ kind: "sent", bytes: head.length })
        socket.write(head)
      }
      if (buffered.length) {
        record({ kind: "received", bytes: buffered.length })
        client.write(buffered)
      }
      socket.on("data", (chunk: Buffer) => record({ kind: "received", bytes: chunk.length }))
      client.on("data", (chunk: Buffer) => record({ kind: "sent", bytes: chunk.length }))
      socket.once("error", () => client.destroy())
      client.once("close", () => socket.destroy())
      socket.pipe(client).pipe(socket)
    })
    request.end()
  })
  await new Promise<void>((resolve, reject) => {
    server.once("error", reject)
    server.listen(0, host, resolve)
  })
  // Only errors that happen before listen prevent provisioning the route.
  server.removeAllListeners("error")
  server.on("error", () => server.close())
  server.unref()
  const port = (server.address() as AddressInfo).port
  return {
    host: "127.0.0.1" as const,
    port,
    username,
    password,
    realm,
    url: `http://${username}:${password}@${host}:${port}`,
    close() {
      server.close()
      for (const client of clients) client.destroy()
    },
  }
}

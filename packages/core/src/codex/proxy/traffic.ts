import type { ArcProxy } from "@opencode/schema/arc-proxy"
import { desc, eq, gte, sql } from "drizzle-orm"
import { Effect } from "effect"
import { Database } from "../../database/database.js"
import type { TrafficEvent } from "./relay.js"
import { ArcProxyTable, ArcProxyTrafficTable } from "./sql.js"

type Delta = Pick<
  typeof ArcProxyTrafficTable.$inferInsert,
  "sent" | "received" | "connected" | "failed" | "last_connected"
>
const buckets = new WeakMap<Database.Interface["db"], Set<() => Promise<void>>>()

export function meter(db: Database.Interface["db"], proxyID: ArcProxy.ID, account: string) {
  const active = buckets.get(db) ?? new Set<() => Promise<void>>()
  buckets.set(db, active)
  let pending = new Map<string, Delta>()
  let timer: ReturnType<typeof setTimeout> | undefined
  let flushing: Promise<void> | undefined

  const schedule = () => {
    if (timer) return
    timer = setTimeout(() => {
      timer = undefined
      void flush().catch(() => {})
    }, 1000)
    timer.unref()
  }

  const flush = (): Promise<void> => {
    if (flushing) return flushing.then(flush)
    if (!pending.size) return Promise.resolve()
    const snapshot = pending
    pending = new Map()
    flushing = Effect.runPromise(
      db.transaction((tx) =>
        Effect.gen(function* () {
          if (
            !(yield* tx.select({ id: ArcProxyTable.id }).from(ArcProxyTable).where(eq(ArcProxyTable.id, proxyID)).get())
          )
            return
          yield* Effect.forEach(snapshot, ([day, delta]) =>
            tx
              .insert(ArcProxyTrafficTable)
              .values({ proxy_id: proxyID, account, day, ...delta })
              .onConflictDoUpdate({
                target: [ArcProxyTrafficTable.proxy_id, ArcProxyTrafficTable.account, ArcProxyTrafficTable.day],
                set: {
                  sent: sql`${ArcProxyTrafficTable.sent} + ${delta.sent}`,
                  received: sql`${ArcProxyTrafficTable.received} + ${delta.received}`,
                  connected: sql`${ArcProxyTrafficTable.connected} + ${delta.connected}`,
                  failed: sql`${ArcProxyTrafficTable.failed} + ${delta.failed}`,
                  last_connected: sql`max(${ArcProxyTrafficTable.last_connected}, ${delta.last_connected})`,
                },
              })
              .run(),
          )
        }),
      ),
    )
      .then(() => {})
      .catch((error) => {
        for (const [day, delta] of snapshot) {
          const later = pending.get(day)
          pending.set(
            day,
            later
              ? {
                  sent: delta.sent + later.sent,
                  received: delta.received + later.received,
                  connected: delta.connected + later.connected,
                  failed: delta.failed + later.failed,
                  last_connected: Math.max(delta.last_connected, later.last_connected),
                }
              : delta,
          )
        }
        throw error
      })
      .finally(() => {
        flushing = undefined
        if (pending.size) schedule()
        if (!pending.size) active.delete(flush)
      })
    return flushing
  }

  return (event: TrafficEvent) => {
    active.add(flush)
    const now = new Date()
    const day = now.toISOString().slice(0, 10)
    const delta = pending.get(day) ?? {
      sent: 0,
      received: 0,
      connected: 0,
      failed: 0,
      last_connected: 0,
    }
    if (event.kind === "sent" || event.kind === "received") delta[event.kind] += event.bytes
    if (event.kind === "failed") delta.failed++
    if (event.kind === "connected") {
      delta.connected++
      delta.last_connected = now.valueOf()
    }
    pending.set(day, delta)
    schedule()
  }
}

export const traffic = Effect.fnUntraced(function* (days: number) {
  const { db } = yield* Database.Service
  yield* flushTraffic(db)
  const since = new Date()
  since.setUTCDate(since.getUTCDate() - days + 1)
  return yield* db
    .select({
      proxyID: ArcProxyTrafficTable.proxy_id,
      account: ArcProxyTrafficTable.account,
      day: ArcProxyTrafficTable.day,
      sent: ArcProxyTrafficTable.sent,
      received: ArcProxyTrafficTable.received,
      connected: ArcProxyTrafficTable.connected,
      failed: ArcProxyTrafficTable.failed,
      lastConnected: ArcProxyTrafficTable.last_connected,
    })
    .from(ArcProxyTrafficTable)
    .where(gte(ArcProxyTrafficTable.day, since.toISOString().slice(0, 10)))
    .orderBy(desc(ArcProxyTrafficTable.day))
    .all()
})

export const flushTraffic = (db: Database.Interface["db"]) =>
  Effect.tryPromise({
    try: () => Promise.all(Array.from(buckets.get(db) ?? [], (flush) => flush())),
    catch: () => new Error("Could not write the latest proxy traffic totals."),
  })

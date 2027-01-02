import { integer, primaryKey, sqliteTable, text } from "drizzle-orm/sqlite-core"
import type { ArcProxy } from "@opencode/schema/arc-proxy"
import type { Credential } from "@opencode/schema/credential"
import { CredentialTable } from "../../credential/sql.js"

export const ArcProxyTable = sqliteTable("arc_proxy", {
  id: text().$type<ArcProxy.ID>().primaryKey(),
  name: text().notNull(),
  address: text().notNull(),
  protected_auth: text(),
})

export const ArcProxyBindingTable = sqliteTable("arc_proxy_binding", {
  credential_id: text()
    .$type<Credential.ID>()
    .primaryKey()
    .references(() => CredentialTable.id, { onDelete: "cascade" }),
  proxy_id: text()
    .$type<ArcProxy.ID>()
    .notNull()
    .references(() => ArcProxyTable.id, { onDelete: "restrict" }),
})

export const ArcProxyTrafficTable = sqliteTable(
  "arc_proxy_traffic",
  {
    proxy_id: text()
      .$type<ArcProxy.ID>()
      .notNull()
      .references(() => ArcProxyTable.id, { onDelete: "cascade" }),
    // Login attempts before creating an account and connectivity checks have no saved credential ID.
    account: text().notNull(),
    day: text().notNull(),
    sent: integer().notNull(),
    received: integer().notNull(),
    connected: integer().notNull(),
    failed: integer().notNull(),
    last_connected: integer().notNull(),
  },
  (table) => [primaryKey({ columns: [table.proxy_id, table.account, table.day] })],
)

export * as ArcProxy from "./arc-proxy.js"

import { Schema } from "effect"
import { Credential } from "./credential.js"
import { ascending } from "./identifier.js"
import { optional, statics } from "./schema.js"

export const ID = Schema.String.check(Schema.isPattern(/^proxy_[0-9A-Za-z]{26}$/)).pipe(
  Schema.brand("ArcProxy.ID"),
  Schema.annotate({ identifier: "ArcProxy.ID" }),
  statics((schema) => ({ create: () => schema.make("proxy_" + ascending()) })),
)
export type ID = typeof ID.Type

export interface Profile extends Schema.Schema.Type<typeof Profile> {}
export const Profile = Schema.Struct({
  id: ID,
  name: Schema.String,
  address: Schema.String,
  authenticated: Schema.Boolean,
})

export const Binding = Schema.Struct({
  credentialID: Credential.ID,
  proxyID: ID,
})
export const Inventory = Schema.Struct({
  profiles: Schema.Array(Profile),
  bindings: Schema.Array(Binding),
})

export const Traffic = Schema.Struct({
  proxyID: ID,
  account: Schema.String,
  day: Schema.String,
  sent: Schema.Int,
  received: Schema.Int,
  connected: Schema.Int,
  failed: Schema.Int,
  lastConnected: Schema.Int,
})

// An attempt-scoped loopback endpoint for the embedded browser. These credentials only open
// the local relay and are never the saved proxy credentials.
export const BrowserEndpoint = Schema.Struct({
  host: Schema.Literal("127.0.0.1"),
  port: Schema.Int.check(Schema.isBetween({ minimum: 1, maximum: 65535 })),
  username: Schema.String,
  password: Schema.String,
  realm: Schema.String,
})

export interface Save extends Schema.Schema.Type<typeof Save> {}
export const Save = Schema.Struct({
  id: optional(ID),
  name: Schema.NonEmptyString.check(Schema.isMaxLength(100)),
  address: Schema.NonEmptyString.check(Schema.isMaxLength(512)),
  auth: optional(
    Schema.NullOr(
      Schema.Struct({
        username: Schema.NonEmptyString.check(Schema.isMaxLength(128)),
        password: Schema.String.check(Schema.isMaxLength(256)).annotate({
          jsonSchema: { writeOnly: true },
        }),
      }),
    ),
  ),
})

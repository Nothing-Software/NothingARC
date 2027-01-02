import type { DatabaseMigration } from "../migration.js"

const migration: DatabaseMigration.Migration = {
  id: "20270102045506_arc_proxy",
  statements: [
    `
        CREATE TABLE \`arc_proxy_binding\` (
          \`credential_id\` text PRIMARY KEY,
          \`proxy_id\` text NOT NULL,
          CONSTRAINT \`fk_arc_proxy_binding_credential_id_credential_id_fk\` FOREIGN KEY (\`credential_id\`) REFERENCES \`credential\`(\`id\`) ON DELETE CASCADE,
          CONSTRAINT \`fk_arc_proxy_binding_proxy_id_arc_proxy_id_fk\` FOREIGN KEY (\`proxy_id\`) REFERENCES \`arc_proxy\`(\`id\`) ON DELETE RESTRICT
        );
      `,
    `
        CREATE TABLE \`arc_proxy\` (
          \`id\` text PRIMARY KEY,
          \`name\` text NOT NULL,
          \`address\` text NOT NULL,
          \`protected_auth\` text
        );
      `,
    `
        CREATE TABLE \`arc_proxy_traffic\` (
          \`proxy_id\` text NOT NULL,
          \`account\` text NOT NULL,
          \`day\` text NOT NULL,
          \`sent\` integer NOT NULL,
          \`received\` integer NOT NULL,
          \`connected\` integer NOT NULL,
          \`failed\` integer NOT NULL,
          \`last_connected\` integer NOT NULL,
          CONSTRAINT \`arc_proxy_traffic_pk\` PRIMARY KEY(\`proxy_id\`, \`account\`, \`day\`),
          CONSTRAINT \`fk_arc_proxy_traffic_proxy_id_arc_proxy_id_fk\` FOREIGN KEY (\`proxy_id\`) REFERENCES \`arc_proxy\`(\`id\`) ON DELETE CASCADE
        );
      `,
  ],
}

export default migration

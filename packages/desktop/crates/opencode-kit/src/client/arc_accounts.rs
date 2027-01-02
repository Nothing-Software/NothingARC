use std::time::Duration;

use serde_json::{Value, json};

use super::{Server, WireError, WireKind, encode_component};

#[derive(Clone, PartialEq, Eq)]
pub enum ArcAccount {
    Primary,
    Fixed(String),
    Auto(Option<String>),
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArcAccountMigration {
    pub count: usize,
    pub revision: String,
    pub source_label: String,
    pub target_label: String,
}

#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub struct CodexLimits {
    #[serde(rename = "credentialID")]
    pub credential_id: String,
    pub plan: Option<String>,
    #[serde(rename = "observedAt")]
    pub observed_at: i64,
    pub windows: Vec<CodexWindow>,
}

#[derive(Clone, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexWindow {
    pub minutes: u32,
    pub used_percent: f64,
    pub resets_at: Option<i64>,
}

impl Server {
    pub async fn codex_models(&self) -> Option<std::collections::HashMap<String, Option<Vec<String>>>> {
        #[derive(serde::Deserialize)]
        struct Access {
            #[serde(rename = "credentialID")]
            id: String,
            models: Option<Vec<String>>,
        }
        let path = "/api/experimental/usage/codex-models";
        let (mut response, _) = self.get_json(path, None, Duration::from_secs(45)).await.ok()?;
        let rows: Vec<Access> = serde_json::from_value(response["data"].take()).ok()?;
        Some(rows.into_iter().map(|row| (row.id, row.models)).collect())
    }

    pub async fn migrate_arc_account(
        &self,
        source: &str,
        target: &str,
        confirm: Option<&str>,
    ) -> Result<ArcAccountMigration, WireError> {
        let path = "/api/experimental/session/arc-account/migrate";
        let mut body = json!({ "source": source, "target": target });
        if let Some(revision) = confirm {
            body["confirm"] = json!(revision);
        }
        let mut response = self.write("POST", path, Some(body)).await?;
        serde_json::from_value(response["data"].take())
            .map_err(|error| WireError::new("POST", path, WireKind::Shape(error.to_string())))
    }

    pub async fn codex_limits(&self, id: &str) -> Option<CodexLimits> {
        let path = format!("/api/experimental/usage/codex/{}", encode_component(id));
        // A grant renewal can take 30 seconds before the App Server's 15-second read starts.
        let (mut response, _) = self
            .get_json(&path, None, Duration::from_secs(50))
            .await
            .ok()?;
        let limits: CodexLimits = serde_json::from_value(response["data"].take()).ok()?;
        (limits.credential_id == id).then_some(limits)
    }

    /// Reads ARC's saved account choice without returning any credential contents.
    pub async fn arc_account(&self, session: &str) -> Result<ArcAccount, WireError> {
        let path = format!("/api/session/{}", encode_component(session));
        let value = self.get(&path).await?;
        let metadata = &value["data"]["metadata"];
        let fixed = &metadata["arc.fixedChatGPTAccount"];
        let auto = &metadata["arc.autoCodexAccount"];
        match (fixed, auto) {
            (Value::String(id), Value::Null) => Ok(ArcAccount::Fixed(id.clone())),
            (Value::Null, Value::Bool(true)) => Ok(ArcAccount::Auto(None)),
            (Value::Null, Value::String(id)) => Ok(ArcAccount::Auto(Some(id.clone()))),
            (Value::Null, Value::Null) if value["data"]["id"] == session => Ok(ArcAccount::Primary),
            _ => Err(WireError::new(
                "GET",
                &path,
                WireKind::Shape("Invalid account selection".into()),
            )),
        }
    }

    pub async fn set_arc_account(
        &self,
        session: &str,
        account: &ArcAccount,
    ) -> Result<ArcAccount, WireError> {
        let path = format!("/api/session/{}/arc-account", encode_component(session));
        let body = match account {
            ArcAccount::Primary => json!({ "accountID": null }),
            ArcAccount::Fixed(id) => json!({ "accountID": id }),
            ArcAccount::Auto(_) => json!({ "accountID": null, "experimental": { "auto": true } }),
        };
        self.write("PUT", &path, Some(body)).await?;
        let saved = self.arc_account(session).await?;
        if &saved == account
            || matches!(
                (account, &saved),
                (ArcAccount::Auto(_), ArcAccount::Auto(_))
            )
        {
            return Ok(saved);
        }
        Err(WireError::new(
            "PUT",
            &path,
            WireKind::Shape("Account selection was not confirmed".into()),
        ))
    }
}

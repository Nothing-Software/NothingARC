use serde_json::json;

use super::{Server, WireError, encode_component};

impl Server {
    /// Reads ARC's saved account choice without returning any credential contents.
    pub async fn arc_fixed_account(&self, session: &str) -> Result<Option<String>, WireError> {
        let value = self.get(&format!("/api/session/{}", encode_component(session))).await?;
        Ok(value["data"]["metadata"]["arc.fixedChatGPTAccount"].as_str().map(str::to_owned))
    }

    pub async fn set_arc_fixed_account(&self, session: &str, account: Option<&str>) -> Result<(), WireError> {
        let path = format!("/api/session/{}/arc-account", encode_component(session));
        self.write("PUT", &path, Some(json!({ "accountID": account }))).await.map(|_| ())
    }
}

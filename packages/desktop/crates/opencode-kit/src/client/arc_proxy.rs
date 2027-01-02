use serde::Deserialize;
use serde_json::{Value, json};

use super::{Server, encode_component};

const ROOT: &str = "/api/experimental/arc-proxy";

#[derive(Clone, Deserialize)]
pub struct ArcProxyProfile {
    pub id: String,
    pub name: String,
    pub address: String,
    pub authenticated: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArcProxyBinding {
    #[serde(rename = "credentialID")]
    pub credential_id: String,
    #[serde(rename = "proxyID")]
    pub proxy_id: String,
}

#[derive(Deserialize)]
pub struct ArcProxyInventory {
    pub profiles: Vec<ArcProxyProfile>,
    pub bindings: Vec<ArcProxyBinding>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArcProxyTraffic {
    #[serde(rename = "proxyID")]
    pub proxy_id: String,
    pub account: String,
    pub sent: u64,
    pub received: u64,
    pub connected: u64,
    pub failed: u64,
    pub last_connected: i64,
}

#[derive(Clone, Deserialize)]
pub struct ArcProxyBrowser {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub realm: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArcProxyLogin {
    #[serde(rename = "attemptID")]
    pub attempt_id: String,
    pub url: String,
    pub instructions: String,
    pub experimental: ArcProxyLoginOptions,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArcProxyLoginOptions {
    pub browser_proxy: ArcProxyBrowser,
}

impl Server {
    pub async fn arc_proxy_inventory(&self) -> Result<ArcProxyInventory, String> {
        let value = self.get(ROOT).await.map_err(|error| error.to_string())?;
        serde_json::from_value(value).map_err(|error| error.to_string())
    }

    pub async fn arc_proxy_traffic(&self, period: &str) -> Result<Vec<ArcProxyTraffic>, String> {
        let path = format!("{ROOT}/traffic/{}", encode_component(period));
        let value = self.get(&path).await.map_err(|error| error.to_string())?;
        serde_json::from_value(value).map_err(|error| error.to_string())
    }

    pub async fn arc_proxy_save(&self, form: Value) -> Result<(), String> {
        self.write("POST", ROOT, Some(form))
            .await
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    pub async fn arc_proxy_remove(&self, id: &str) -> Result<(), String> {
        let path = format!("{ROOT}/{}", encode_component(id));
        self.write("DELETE", &path, None)
            .await
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    pub async fn arc_proxy_check(&self, id: &str) -> Result<(), String> {
        let path = format!("{ROOT}/{}/check", encode_component(id));
        self.write("POST", &path, None)
            .await
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    pub async fn arc_proxy_bind(&self, account: &str, proxy: Option<&str>) -> Result<(), String> {
        let path = format!("{ROOT}/account/{}", encode_component(account));
        self.write("PUT", &path, Some(json!({ "proxyID": proxy })))
            .await
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    pub async fn arc_proxy_login(
        &self,
        proxy: &str,
        credential: Option<&str>,
    ) -> Result<ArcProxyLogin, String> {
        // The provider loads asynchronously on a cold Location. Wait on the client
        // before starting anything that could issue a device code.
        let mut ready = false;
        for delay in [0, 100, 300, 800] {
            if delay != 0 {
                crate::async_task::sleep_async(std::time::Duration::from_millis(delay)).await;
            }
            if self.integration("openai", None).await.is_ok_and(|integration| {
                integration.methods.iter().any(|method| method.id.as_deref() == Some("chatgpt-headless"))
            }) {
                ready = true;
                break;
            }
        }
        if !ready {
            return Err("Codex device sign-in is unavailable".into());
        }
        let mut options = json!({ "proxyID": proxy });
        if let Some(id) = credential {
            options["reconnectID"] = json!(id);
        }
        let body = json!({ "methodID": "chatgpt-headless", "experimental": options });
        let mut value = self
            .write("POST", "/api/integration/openai/connect/oauth", Some(body))
            .await
            .map_err(|error| error.to_string())?;
        serde_json::from_value(value["data"].take())
            .map_err(|_| "Invalid proxied sign-in reply".into())
    }
}

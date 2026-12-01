//! Minimal blocking HTTP client for the Hostsmith REST API, plus the saved
//! login configuration.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use hostsmith_core::api::ApiErrorBody;
use reqwest::blocking::{Client as Http, Response};
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct SavedConfig {
    pub server: Option<String>,
    pub token: Option<String>,
}

pub fn config_path() -> Result<PathBuf> {
    let dir = dirs::config_dir().ok_or_else(|| anyhow!("cannot determine the config directory"))?;
    Ok(dir.join("hostsmith").join("cli.json"))
}

impl SavedConfig {
    pub fn load() -> SavedConfig {
        config_path()
            .ok()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let path = config_path()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, serde_json::to_string_pretty(self)?)
            .with_context(|| format!("writing {}", path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }
}

pub struct Client {
    base: String,
    token: Option<String>,
    http: Http,
}

impl Client {
    pub fn new(server: &str, token: Option<String>, insecure: bool) -> Result<Client> {
        let mut base = server.trim().trim_end_matches('/').to_string();
        if !base.starts_with("http://") && !base.starts_with("https://") {
            base = format!("http://{base}");
        }
        let http = Http::builder()
            .timeout(Duration::from_secs(30))
            .danger_accept_invalid_certs(insecure)
            .user_agent(concat!("hostsmith-cli/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Client { base, token, http })
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        if_match: Option<&str>,
    ) -> Result<Response> {
        let url = format!("{}/api/v1{}", self.base, path);
        let mut req = self.http.request(method, &url);
        if let Some(t) = &self.token {
            req = req.bearer_auth(t);
        }
        if let Some(r) = if_match {
            req = req.header("If-Match", r);
        }
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req
            .send()
            .with_context(|| format!("cannot reach the server at {}", self.base))?;
        let status = resp.status();
        if status.is_success() {
            return Ok(resp);
        }
        let text = resp.text().unwrap_or_default();
        let msg = serde_json::from_str::<ApiErrorBody>(&text)
            .map(|e| e.error)
            .unwrap_or_else(|_| text.trim().to_string());
        if status.as_u16() == 401 {
            bail!("{msg} - run `hostsmith login` first");
        }
        bail!("{msg} (HTTP {})", status.as_u16());
    }

    pub fn json<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        if_match: Option<&str>,
    ) -> Result<T> {
        self.send(method, path, body, if_match)?
            .json::<T>()
            .context("unexpected response from the server")
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.json(Method::GET, path, None, None)
    }

    pub fn text(&self, path: &str) -> Result<String> {
        Ok(self.send(Method::GET, path, None, None)?.text()?)
    }
}

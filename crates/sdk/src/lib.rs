//! Async client for a trusted application backend. Never embed the API key in an APK.
use reqwest::{Method, StatusCode, Url, redirect::Policy};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::time::Duration;
use thiserror::Error;

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: Url,
    key: String,
}

/// A credential scoped to updating or removing one installation.
/// Intentionally has no Debug implementation.
#[derive(Serialize, Deserialize)]
pub struct Device {
    pub device_id: String,
    pub credential: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provision {
    pub device_id: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registration {
    pub token: String,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Message {
    Notification { title: String, body: String },
    Data { data: String },
}

impl Message {
    pub fn notification(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self::Notification {
            title: title.into(),
            body: body.into(),
        }
    }

    pub fn data(data: impl Into<String>) -> Self {
        Self::Data { data: data.into() }
    }
}

/// Acceptance by Honor does not guarantee delivery or display.
#[derive(Debug, Serialize, Deserialize)]
pub struct Receipt {
    pub request_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Problem {
    pub error: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub honor_code: Option<i64>,
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid gateway URL or API key")]
    Configuration,
    #[error("invalid device ID")]
    DeviceId,
    #[error("gateway transport error")]
    Transport(#[from] reqwest::Error),
    #[error("gateway HTTP {status}: {problem:?}")]
    Rejected {
        status: StatusCode,
        problem: Problem,
    },
}

pub fn valid_device_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl Client {
    /// Pass an HTTPS origin, or a loopback HTTP origin for a local gateway.
    pub fn new(origin: &str, api_key: impl Into<String>) -> Result<Self, Error> {
        let base = Url::parse(origin).map_err(|_| Error::Configuration)?;
        let key = api_key.into();
        let local = matches!(base.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if !(base.scheme() == "https" || base.scheme() == "http" && local)
            || base.path() != "/"
            || base.query().is_some()
            || base.fragment().is_some()
            || !base.username().is_empty()
            || base.password().is_some()
            || key.len() < 32
            || !key.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(Error::Configuration);
        }
        let http = reqwest::Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(50))
            .build()?;
        Ok(Self { http, base, key })
    }

    /// Creates or rotates one installation. Rotation invalidates its old credential and token.
    pub async fn provision(&self, id: &str) -> Result<Device, Error> {
        self.check_id(id)?;
        let req = self.request(Method::POST, "/v1/devices").json(&Provision {
            device_id: id.to_owned(),
        });
        self.json(req).await
    }

    pub async fn send(&self, id: &str, message: Message) -> Result<Receipt, Error> {
        self.check_id(id)?;
        let req = self
            .request(Method::POST, &format!("/v1/devices/{id}/messages"))
            .json(&message);
        self.json(req).await
    }

    /// Idempotent, including for an already removed installation.
    pub async fn revoke(&self, id: &str) -> Result<(), Error> {
        self.check_id(id)?;
        let req = self.request(Method::DELETE, &format!("/v1/devices/{id}"));
        Self::execute(req).await?;
        Ok(())
    }

    fn check_id(&self, id: &str) -> Result<(), Error> {
        valid_device_id(id).then_some(()).ok_or(Error::DeviceId)
    }

    fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        let mut url = self.base.clone();
        url.set_path(path);
        self.http.request(method, url).bearer_auth(&self.key)
    }

    async fn execute(req: reqwest::RequestBuilder) -> Result<reqwest::Response, Error> {
        let res = req.send().await?;
        let status = res.status();
        if status.is_success() {
            return Ok(res);
        }
        let problem = res.json().await.unwrap_or_else(|_| Problem {
            error: "unexpected_response".into(),
            honor_code: None,
        });
        Err(Error::Rejected { status, problem })
    }

    async fn json<T: DeserializeOwned>(&self, req: reqwest::RequestBuilder) -> Result<T, Error> {
        Ok(Self::execute(req).await?.json().await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_configuration_and_path_segments() {
        let key = "a".repeat(32);
        for bad in [
            "http://public.example",
            "https://a:b@gateway",
            "file:///tmp",
            "https://gateway/?a",
        ] {
            assert!(Client::new(bad, &key).is_err());
        }
        assert!(Client::new("https://gateway.example", "short").is_err());
        assert!(Client::new("https://gateway.example", key).is_ok());
        for id in ["", "../devices", "a/b", "a%2fb", &"x".repeat(129)] {
            assert!(!valid_device_id(id));
        }
        assert!(valid_device_id("install-01_A"));
    }
}

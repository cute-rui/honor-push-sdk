use super::{Failure, StatusCode, invalid};
use honor_push_sdk::{Message, Receipt};
use reqwest::redirect::Policy;
use serde::Deserialize;
use serde_json::json;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

struct Cached {
    value: String,
    deadline: Instant,
}

pub struct Honor {
    auth_url: String,
    push_url: String,
    client_id: String,
    secret: String,
    client: reqwest::Client,
    cache: Mutex<Option<Cached>>,
}

#[derive(Deserialize)]
struct AuthResponse {
    access_token: String,
    expires_in: u64,
}

#[derive(Deserialize)]
struct Reply {
    code: i64,
    data: Option<Details>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Details {
    send_result: Option<bool>,
    request_id: Option<String>,
    fail_tokens: Option<Vec<String>>,
    expire_tokens: Option<Vec<String>>,
}

fn upstream(code: Option<i64>) -> Failure {
    Failure(StatusCode::BAD_GATEWAY, "honor_rejected", code)
}

fn network(error: reqwest::Error) -> Failure {
    if error.is_timeout() {
        Failure(StatusCode::GATEWAY_TIMEOUT, "honor_timeout", None)
    } else {
        Failure(StatusCode::BAD_GATEWAY, "honor_transport", None)
    }
}

fn payload(token: &str, message: Message) -> Result<Vec<u8>, Failure> {
    let value = match message {
        Message::Notification { title, body }
            if !title.trim().is_empty() && !body.trim().is_empty() =>
        {
            json!({"android":{"notification":{"title":title, "body":body, "clickAction":{"type":3}}}, "token":[token]})
        }
        Message::Data { data } if !data.trim().is_empty() => json!({"data":data, "token":[token]}),
        _ => return Err(invalid()),
    };
    let bytes = serde_json::to_vec(&value).map_err(|_| invalid())?;
    if bytes.len() > 4096 {
        return Err(Failure(
            StatusCode::PAYLOAD_TOO_LARGE,
            "message_too_large",
            None,
        ));
    }
    Ok(bytes)
}

impl Honor {
    pub fn new(id: &str, client_id: String, secret: String) -> Result<Self, reqwest::Error> {
        let client = reqwest::Client::builder()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self {
            auth_url: "https://iam.developer.honor.com/auth/token".into(),
            push_url: format!("https://push-api.cloud.honor.com/api/v1/{id}/sendMessage"),
            client_id,
            secret,
            client,
            cache: Mutex::new(None),
        })
    }

    #[cfg(test)]
    pub fn mock_at(mut self, origin: &str) -> Self {
        self.auth_url = format!("{origin}/auth/token");
        self.push_url = format!("{origin}/api/v1/123/sendMessage");
        self
    }

    async fn access(&self, rejected: Option<&str>) -> Result<String, Failure> {
        // Serialize refreshes, including when concurrent requests used the same stale token.
        let mut cache = self.cache.lock().await;
        if let Some(entry) = cache.as_ref().filter(|entry| {
            Instant::now() < entry.deadline && Some(entry.value.as_str()) != rejected
        }) {
            return Ok(entry.value.clone());
        }
        *cache = None;
        let start = Instant::now();
        let response = self
            .client
            .post(&self.auth_url)
            .form(&[
                ("grant_type", "client_credentials"),
                ("client_id", &self.client_id),
                ("client_secret", &self.secret),
            ])
            .send()
            .await
            .map_err(network)?;
        if !response.status().is_success() {
            return Err(Failure(StatusCode::BAD_GATEWAY, "honor_auth", None));
        }
        let auth: AuthResponse = response.json().await.map_err(network)?;
        if auth.access_token.trim().is_empty() || auth.expires_in == 0 {
            return Err(Failure(StatusCode::BAD_GATEWAY, "honor_auth", None));
        }
        let margin = 60.min(auth.expires_in / 5);
        let ttl = Duration::from_secs((auth.expires_in - margin).min(86400));
        *cache = Some(Cached {
            value: auth.access_token.clone(),
            deadline: start + ttl,
        });
        Ok(auth.access_token)
    }

    pub async fn send(&self, token: &str, message: Message) -> Result<Receipt, Failure> {
        let body = payload(token, message)?;
        let mut access = self.access(None).await?;
        for attempt in 0..2 {
            let timestamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| upstream(None))?
                .as_millis();
            let res = self
                .client
                .post(&self.push_url)
                .bearer_auth(&access)
                .header("timestamp", timestamp.to_string())
                .header("content-type", "application/json; charset=UTF-8")
                .body(body.clone())
                .send()
                .await
                .map_err(network)?;
            let status = res.status();
            let reply = res.json::<Reply>().await;
            // Retry only an explicit auth rejection. Retrying a timeout can duplicate a push.
            if attempt == 0
                && (matches!(status.as_u16(), 401 | 403)
                    || status.is_success() && matches!(&reply, Ok(r) if r.code == 403))
            {
                access = self.access(Some(&access)).await?;
                continue;
            }
            let reply = reply.map_err(network)?;
            let code = Some(reply.code);
            if !status.is_success() {
                return Err(upstream(code));
            }
            let data = reply.data.ok_or_else(|| upstream(code))?;
            if data.expire_tokens.iter().flatten().any(|t| t == token) {
                return Err(Failure(StatusCode::GONE, "token_expired", code));
            }
            if reply.code != 200
                || data.send_result != Some(true)
                || data.fail_tokens.is_some_and(|tokens| !tokens.is_empty())
            {
                return Err(upstream(code));
            }
            return Ok(Receipt {
                request_id: data.request_id,
            });
        }
        Err(upstream(None))
    }
}

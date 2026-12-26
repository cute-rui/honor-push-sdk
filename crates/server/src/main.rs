mod honor;
mod store;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode, header::AUTHORIZATION},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use honor::Honor;
use honor_push_sdk::{Device, Message, Problem, Provision, Receipt, Registration, valid_device_id};
use sha2::{Digest, Sha256};
use std::{env, sync::Arc};
use store::Store;
use subtle::ConstantTimeEq;

struct App {
    devices: Store,
    honor: Honor,
    admin: [u8; 32],
}

#[derive(Debug)]
struct Failure(StatusCode, &'static str, Option<i64>);

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (
            self.0,
            Json(Problem {
                error: self.1.into(),
                honor_code: self.2,
            }),
        )
            .into_response()
    }
}

impl From<sqlx::Error> for Failure {
    fn from(_: sqlx::Error) -> Self {
        Self(StatusCode::INTERNAL_SERVER_ERROR, "storage", None)
    }
}

fn invalid() -> Failure {
    Failure(StatusCode::BAD_REQUEST, "invalid_request", None)
}

fn unauthorized() -> Failure {
    Failure(StatusCode::UNAUTHORIZED, "unauthorized", None)
}

fn hash(value: &str) -> [u8; 32] {
    Sha256::digest(value.as_bytes()).into()
}

fn bearer(headers: &HeaderMap) -> Result<[u8; 32], Failure> {
    let value = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|s| !s.is_empty())
        .ok_or_else(unauthorized)?;
    Ok(hash(value))
}

impl App {
    fn authorize(&self, headers: &HeaderMap) -> Result<(), Failure> {
        if self.admin.ct_eq(&bearer(headers)?).into() {
            Ok(())
        } else {
            Err(unauthorized())
        }
    }

    fn router(self) -> Router {
        Router::new()
            .route("/healthz", get(|| async { StatusCode::NO_CONTENT }))
            .route("/v1/devices", post(provision))
            .route("/v1/devices/{id}", delete(revoke))
            .route("/v1/devices/{id}/messages", post(send))
            .route("/v1/device", put(register).delete(unregister))
            .layer(DefaultBodyLimit::max(16 * 1024))
            .with_state(Arc::new(self))
    }
}

async fn provision(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    Json(Provision { device_id }): Json<Provision>,
) -> Result<impl IntoResponse, Failure> {
    app.authorize(&headers)?;
    if !valid_device_id(&device_id) {
        return Err(invalid());
    }
    let credential: String =
        rand::distr::SampleString::sample_string(&rand::distr::Alphanumeric, &mut rand::rng(), 48);
    app.devices.provision(&device_id, hash(&credential)).await?;
    Ok((
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(Device {
            device_id,
            credential,
        }),
    ))
}

async fn register(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    Json(Registration { token }): Json<Registration>,
) -> Result<StatusCode, Failure> {
    let key = bearer(&headers)?;
    if token.is_empty() || token.len() > 2048 || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(invalid());
    }
    app.devices.register(key, &token).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn unregister(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
) -> Result<StatusCode, Failure> {
    app.devices.unregister(bearer(&headers)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn revoke(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<StatusCode, Failure> {
    app.authorize(&headers)?;
    app.devices.revoke(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn send(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(message): Json<Message>,
) -> Result<Json<Receipt>, Failure> {
    app.authorize(&headers)?;
    let token = app.devices.token(&id).await?;
    let result = app.honor.send(&token, message).await;
    if matches!(result, Err(Failure(StatusCode::GONE, _, _))) {
        // A refresh can race with a rejection from Honor. Only remove the rejected token.
        app.devices.expire(&id, &token).await?;
    }
    result.map(Json)
}

fn required(name: &str) -> String {
    env::var(name)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| panic!("missing {name}"))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let key = required("PUSH_API_KEY");
    assert!(
        key.len() >= 32 && key.bytes().all(|b| b.is_ascii_graphic()),
        "invalid PUSH_API_KEY"
    );
    let id = required("HONOR_APP_ID");
    assert!(
        id.bytes().all(|b| b.is_ascii_digit()),
        "invalid HONOR_APP_ID"
    );
    let app = App {
        admin: hash(&key),
        devices: Store::open(&env::var("PUSH_DB").unwrap_or_else(|_| "push.sqlite".into())).await?,
        honor: Honor::new(
            &id,
            required("HONOR_CLIENT_ID"),
            required("HONOR_CLIENT_SECRET"),
        )?,
    };
    let bind = env::var("PUSH_BIND").unwrap_or_else(|_| "127.0.0.1:8080".into());
    let listener = tokio::net::TcpListener::bind(bind).await?;
    eprintln!("honor-push-server listening on {}", listener.local_addr()?);
    axum::serve(listener, app.router())
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests;

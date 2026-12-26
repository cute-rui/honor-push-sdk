use super::*;
use axum::Form;
use honor_push_sdk::{Client, Error};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

const KEY: &str = "test-backend-key-not-for-production";

#[derive(Default)]
struct Mock {
    auth: AtomicUsize,
    pushes: Mutex<Vec<Value>>,
}

async fn auth(
    State(mock): State<Arc<Mock>>,
    Form(fields): Form<HashMap<String, String>>,
) -> Json<Value> {
    assert_eq!(fields["grant_type"], "client_credentials");
    assert_eq!(fields["client_id"], "client");
    assert_eq!(fields["client_secret"], "secret&=+");
    let n = mock.auth.fetch_add(1, Ordering::SeqCst) + 1;
    Json(json!({"access_token":format!("access{n}"),"expires_in":3600,"token_type":"Bearer"}))
}

async fn push(
    State(mock): State<Arc<Mock>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    assert_eq!(headers["timestamp"].to_str().unwrap().len(), 13);
    let auth = headers[AUTHORIZATION].to_str().unwrap();
    assert!(auth.starts_with("Bearer access"));
    mock.pushes.lock().unwrap().push(body.clone());
    let response = match body["data"].as_str() {
        Some("refresh") if auth == "Bearer access1" => json!({"code":403}),
        Some("denied") => return StatusCode::FORBIDDEN.into_response(),
        Some("expired") => {
            json!({"code":80300007,"data":{"sendResult":false,"expireTokens":body["token"]}})
        }
        Some("partial") => {
            json!({"code":80100000,"data":{"sendResult":true,"failTokens":body["token"]}})
        }
        Some("failed") => json!({"code":200,"data":{"sendResult":false}}),
        Some("malformed") => return "bad json".into_response(),
        Some("busy") => {
            return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"code":503}))).into_response();
        }
        _ => json!({"code":200,"data":{"sendResult":true,"requestId":"accepted","failTokens":[]}}),
    };
    Json(response).into_response()
}

async fn serve(router: Router) -> String {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", socket.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(socket, router).await.unwrap() });
    origin
}

struct Fixture {
    mock: Arc<Mock>,
    origin: String,
    client: Client,
    _dir: tempfile::TempDir,
}

impl Fixture {
    async fn new() -> Self {
        let mock = Arc::new(Mock::default());
        let honor = serve(
            Router::new()
                .route("/auth/token", post(auth))
                .route("/api/v1/123/sendMessage", post(push))
                .with_state(mock.clone()),
        )
        .await;
        let dir = tempfile::tempdir().unwrap();
        let devices = Store::open(dir.path().join("test.sqlite").to_str().unwrap())
            .await
            .unwrap();
        let origin = serve(
            App {
                admin: hash(KEY),
                devices,
                honor: Honor::new("123", "client".into(), "secret&=+".into())
                    .unwrap()
                    .mock_at(&honor),
            }
            .router(),
        )
        .await;
        let client = Client::new(&origin, KEY).unwrap();
        Self {
            mock,
            client,
            origin,
            _dir: dir,
        }
    }

    async fn bind(&self, credential: &str, token: &str) -> StatusCode {
        reqwest::Client::new()
            .put(format!("{}/v1/device", self.origin))
            .bearer_auth(credential)
            .json(&json!({"token":token}))
            .send()
            .await
            .unwrap()
            .status()
    }

    async fn ready(&self) -> Device {
        let device = self.client.provision("phone").await.unwrap();
        assert_eq!(self.bind(&device.credential, "token1").await, 204);
        device
    }

    async fn failure(&self, data: &str, expected: u16) {
        match self.client.send("phone", Message::data(data)).await {
            Err(Error::Rejected { status, .. }) => assert_eq!(status, expected),
            other => panic!("unexpected result {other:?}"),
        }
    }
}

#[tokio::test]
async fn notifications_and_data_use_the_domestic_protocol() {
    let f = Fixture::new().await;
    let d = f.ready().await;
    let receipt = f
        .client
        .send("phone", Message::notification("通知", "订单已发货"))
        .await
        .unwrap();
    assert_eq!(receipt.request_id.as_deref(), Some("accepted"));
    assert_eq!(f.bind(&d.credential, "token2").await, 204);
    f.client.send("phone", Message::data("透传")).await.unwrap();
    assert_eq!(f.mock.auth.load(Ordering::SeqCst), 1);
    assert_eq!(
        *f.mock.pushes.lock().unwrap(),
        vec![
            json!({"android":{"notification":{"title":"通知","body":"订单已发货","clickAction":{"type":3}}},"token":["token1"]}),
            json!({"data":"透传","token":["token2"]}),
        ]
    );
}

#[tokio::test]
async fn credential_scope_rotation_and_revocation() {
    let f = Fixture::new().await;
    let old = f.ready().await;
    let unauthorized = Client::new(&f.origin, &old.credential).unwrap();
    assert!(matches!(
        unauthorized.send("phone", Message::data("x")).await,
        Err(Error::Rejected {
            status: StatusCode::UNAUTHORIZED,
            ..
        })
    ));
    assert!(unauthorized.provision("hijack").await.is_err());
    assert!(unauthorized.revoke("phone").await.is_err());
    assert_eq!(f.bind(KEY, "token1").await, 401);
    let other = f.client.provision("other").await.unwrap();
    assert_eq!(f.bind(&other.credential, "token1").await, 409);
    let new = f.client.provision("phone").await.unwrap();
    assert_eq!(f.bind(&old.credential, "token2").await, 401);
    f.failure("removed", 404).await;
    assert_eq!(f.bind(&new.credential, "token2").await, 204);
    let res = reqwest::Client::new()
        .delete(format!("{}/v1/device", f.origin))
        .bearer_auth(&new.credential)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 204);
    assert_eq!(f.bind(&new.credential, "token2").await, 401);
    let device = f.ready().await;
    f.client.revoke("phone").await.unwrap();
    f.client.revoke("phone").await.unwrap();
    assert_eq!(f.bind(&device.credential, "token3").await, 401);
    f.failure("removed", 404).await;
    assert_eq!(f.mock.auth.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn concurrent_sends_share_auth_and_retry_only_one_rejection() {
    let f = Fixture::new().await;
    f.ready().await;
    let (a, b) = tokio::join!(
        f.client.send("phone", Message::data("refresh")),
        f.client.send("phone", Message::data("refresh")),
    );
    a.unwrap();
    b.unwrap();
    assert_eq!(f.mock.auth.load(Ordering::SeqCst), 2);
    let before = f.mock.pushes.lock().unwrap().len();
    f.failure("denied", 502).await;
    assert_eq!(f.mock.pushes.lock().unwrap().len(), before + 2);
}

#[tokio::test]
async fn handles_expiry_and_rejects_ambiguous_failures_without_retry() {
    let f = Fixture::new().await;
    let d = f.ready().await;
    for reason in ["partial", "failed", "malformed", "busy"] {
        f.failure(reason, 502).await;
    }
    f.failure("expired", 410).await;
    f.failure("expired", 404).await;
    assert_eq!(f.mock.pushes.lock().unwrap().len(), 5);
    assert_eq!(f.bind(&d.credential, "new").await, 204);
    f.client.send("phone", Message::data("ok")).await.unwrap();
}

#[tokio::test]
async fn validates_before_contacting_honor() {
    let f = Fixture::new().await;
    let d = f.ready().await;
    assert_eq!(f.bind(&d.credential, " ").await, 400);
    f.failure("  ", 400).await;
    f.failure(&"字".repeat(1400), 413).await;
    assert_eq!(f.mock.auth.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn sqlite_preserves_refresh_across_reopen_and_late_expiry() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("db.sqlite");
    let path = file.to_str().unwrap();
    let store = Store::open(path).await.unwrap();
    let cred = hash("cred");
    store.provision("id", cred).await.unwrap();
    store.register(cred, "first").await.unwrap();
    store.register(cred, "next").await.unwrap();
    drop(store);
    let store = Store::open(path).await.unwrap();
    store.expire("id", "first").await.unwrap();
    assert_eq!(store.token("id").await.unwrap(), "next");
}

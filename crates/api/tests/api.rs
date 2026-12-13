// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use ayzek_api::hub::{EventHub, TicketStore};
use ayzek_api::ratelimit::RateLimiter;
use ayzek_api::{router, ApiConfig, AppState};
use ayzek_core::crypto::MasterKey;
use ayzek_core::provider::ProviderRegistry;
use ayzek_core::testkit::TestDb;
use ayzek_jobs::{JobsConfig, JobsCtx};
use ayzek_provider_mock::MockProvider;
use ayzek_registry::ui::UiOverrides;
use ayzek_registry::{sync_provider, Overrides, SyncOptions};
use ayzek_storage::ssrf::FetchPolicy;
use ayzek_storage::{BlobStore, NoopGate, StorageConfig, StorageCtx};
use http_body_util::BodyExt;
use secrecy::SecretString;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tower::ServiceExt;

struct T {
    db: TestDb,
    app: Router,
    state: AppState,
    mock: MockProvider,
    hook_calls: Arc<Mutex<Vec<Option<String>>>>,
    _dir: tempfile::TempDir,
}

async fn setup() -> Option<T> {
    let db = TestDb::new().await?;
    let mock = MockProvider::start("mock").await;
    let dir = tempfile::tempdir().unwrap();
    let overrides = Overrides::default();
    sync_provider(&db.pool, &mock, &overrides, &SyncOptions::default())
        .await
        .unwrap();
    let storage = StorageCtx {
        pool: db.pool.clone(),
        blobs: BlobStore::new(
            &StorageConfig::Local {
                root: dir.path().join("b"),
            },
            SecretString::from("sign-secret"),
        )
        .unwrap(),
        gate: Arc::new(NoopGate),
        fetch: FetchPolicy {
            allow_hosts: vec![mock.host_port()],
            ..Default::default()
        }, // yalnızca mock medya sunucusu; diğer loopback/özel ağ YASAK
        max_upload_bytes: 50 * 1024 * 1024,
    };
    let mut reg = ProviderRegistry::new();
    reg.register(Arc::new(mock.clone()));
    let jobs = JobsCtx {
        pool: db.pool.clone(),
        providers: reg,
        storage,
        overrides: Arc::new(overrides),
        hook_secret: SecretString::from("hook"),
        public_base_url: None,
        cfg: Arc::new(JobsConfig {
            poll_initial: Duration::from_millis(5),
            poll_max: Duration::from_millis(20),
            ..Default::default()
        }),
        extra: Arc::new(Default::default()),
    };
    let hook_calls: Arc<Mutex<Vec<Option<String>>>> = Arc::new(Mutex::new(vec![]));
    let hc = hook_calls.clone();
    let mut hooks: HashMap<String, ayzek_api::KeyHook> = HashMap::new();
    hooks.insert(
        "mock".into(),
        Arc::new(move |k: Option<SecretString>| {
            hc.lock()
                .unwrap()
                .push(k.map(|s| secrecy::ExposeSecret::expose_secret(&s).to_string()))
        }),
    );
    let state = AppState {
        pool: db.pool.clone(),
        jobs,
        cfg: Arc::new(ApiConfig::for_tests()),
        master_key: MasterKey::random(),
        ui: Arc::new(UiOverrides::default()),
        key_hooks: Arc::new(hooks),
        limiter: Arc::new(RateLimiter::default()),
        tickets: Arc::new(TicketStore::default()),
        hub: EventHub::start(db.pool.clone()),
        metrics: None,
        web_dir: None,
    };
    Some(T {
        db,
        app: router(state.clone()),
        state,
        mock,
        hook_calls,
        _dir: dir,
    })
}

async fn call(
    app: &Router,
    method: Method,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, axum::http::HeaderMap, Value) {
    call_h(app, method, path, token, body, &[]).await
}

async fn call_h(
    app: &Router,
    method: Method,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
    extra: &[(&str, &str)],
) -> (StatusCode, axum::http::HeaderMap, Value) {
    let mut b = Request::builder().method(method).uri(path);
    if let Some(t) = token {
        b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    for (k, v) in extra {
        b = b.header(*k, *v);
    }
    let req = match body {
        Some(v) => b
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string()))
            .unwrap(),
        None => b.body(Body::empty()).unwrap(),
    };
    let resp = app.clone().oneshot(req).await.unwrap();
    let (parts, body) = resp.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    let v = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()));
    (parts.status, parts.headers, v)
}

async fn setup_owner(t: &T) -> String {
    let (st, _, v) = call(
        &t.app,
        Method::POST,
        "/api/auth/setup",
        None,
        Some(
            json!({"email":"owner@example.com","password":"cok-guclu-parola-1","org_name":"Acme"}),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    v["access_token"].as_str().unwrap().to_string()
}

async fn make_member(t: &T, owner: &str, email: &str) -> String {
    let (st, _, inv) = call(
        &t.app,
        Method::POST,
        "/api/users/invite",
        Some(owner),
        Some(json!({"email": email, "role":"member"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{inv}");
    let (st, _, v) = call(
        &t.app,
        Method::POST,
        "/api/auth/accept-invite",
        None,
        Some(json!({"token": inv["token"], "password":"uye-parolasi-12345"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    v["access_token"].as_str().unwrap().to_string()
}

fn multipart(name: &str, data: &[u8], field: &str) -> (String, Vec<u8>) {
    let boundary = "----ayzekboundary";
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes());
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

async fn upload(t: &T, token: &str, name: &str, data: &[u8]) -> (StatusCode, Value) {
    let (ct, body) = multipart(name, data, "file");
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/assets")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, ct)
        .body(Body::from(body))
        .unwrap();
    let resp = t.app.clone().oneshot(req).await.unwrap();
    let st = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (st, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

macro_rules! t {
    () => {
        match setup().await {
            Some(t) => t,
            None => return,
        }
    };
}

#[tokio::test]
async fn first_user_becomes_owner_and_setup_is_one_time() {
    let t = t!();
    let (_, _, st) = call(&t.app, Method::GET, "/api/auth/status", None, None).await;
    assert_eq!(st["setup_required"], true);
    let tok = setup_owner(&t).await;
    let (_, _, st) = call(&t.app, Method::GET, "/api/auth/status", None, None).await;
    assert_eq!(
        (st["setup_required"].clone(), st["organization"].clone()),
        (json!(false), json!("Acme"))
    );
    let (s2, _, _) = call(
        &t.app,
        Method::POST,
        "/api/auth/setup",
        None,
        Some(json!({"email":"x@y.com","password":"baska-guclu-parola","org_name":"X"})),
    )
    .await;
    assert_eq!(
        s2,
        StatusCode::CONFLICT,
        "ikinci kurulum reddedilir (açık kayıt yok)"
    );
    let (_, _, me) = call(&t.app, Method::GET, "/api/me", Some(&tok), None).await;
    assert_eq!(me["user"]["role"], "owner");
    let (s3, _, _) = call(&t.app, Method::GET, "/api/me", None, None).await;
    assert_eq!(s3, StatusCode::UNAUTHORIZED);
    let (s4, _, _) = call(
        &t.app,
        Method::GET,
        "/api/me",
        Some("sahte.jwt.token"),
        None,
    )
    .await;
    assert_eq!(s4, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn weak_passwords_and_bad_logins_rejected_and_rate_limited() {
    let t = t!();
    let (st, _, _) = call(
        &t.app,
        Method::POST,
        "/api/auth/setup",
        None,
        Some(json!({"email":"a@b.co","password":"kisa","org_name":"X"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    setup_owner(&t).await;
    let (st, _, _) = call(
        &t.app,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({"email":"owner@example.com","password":"yanlis-parola-123"})),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, _, _) = call(
        &t.app,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({"email":"yok@example.com","password":"yanlis-parola-123"})),
    )
    .await;
    assert_eq!(
        st,
        StatusCode::UNAUTHORIZED,
        "kullanıcı yokluğu ayırt edilemez"
    );
    let mut limited = false;
    for _ in 0..12 {
        let (st, _, _) = call(
            &t.app,
            Method::POST,
            "/api/auth/login",
            None,
            Some(json!({"email":"owner@example.com","password":"yanlis-parola-123"})),
        )
        .await;
        if st == StatusCode::TOO_MANY_REQUESTS {
            limited = true;
        }
    }
    assert!(limited, "brute-force yavaşlatılmalı");
}

#[tokio::test]
async fn refresh_rotation_and_reuse_detection_revokes_family() {
    let t = t!();
    setup_owner(&t).await;
    let (st, h, _) = call(
        &t.app,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({"email":"owner@example.com","password":"cok-guclu-parola-1"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let cookie = h
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"));
    let rt1 = cookie.split(';').next().unwrap().to_string();
    let refresh = |c: String| {
        let app = t.app.clone();
        async move {
            let r = Request::builder()
                .method(Method::POST)
                .uri("/api/auth/refresh")
                .header(header::COOKIE, c)
                .body(Body::empty())
                .unwrap();
            let resp = app.oneshot(r).await.unwrap();
            let h = resp.headers().clone();
            (resp.status(), h)
        }
    };
    let (s1, h1) = refresh(rt1.clone()).await;
    assert_eq!(s1, StatusCode::OK);
    let rt2 = h1
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    assert_ne!(rt1, rt2);
    let (s_reuse, _) = refresh(rt1).await;
    assert_eq!(s_reuse, StatusCode::UNAUTHORIZED);
    let (s_after, _) = refresh(rt2).await;
    assert_eq!(
        s_after,
        StatusCode::UNAUTHORIZED,
        "çalıntı şüphesi: yeni token da iptal"
    );
}

#[tokio::test]
async fn invitations_roles_and_permissions() {
    let t = t!();
    let owner = setup_owner(&t).await;
    let member = make_member(&t, &owner, "uye@example.com").await;
    let (_, _, inv) = call(
        &t.app,
        Method::POST,
        "/api/users/invite",
        Some(&owner),
        Some(json!({"email":"iki@example.com"})),
    )
    .await;
    let ok = call(
        &t.app,
        Method::POST,
        "/api/auth/accept-invite",
        None,
        Some(json!({"token": inv["token"], "password":"uye-parolasi-12345"})),
    )
    .await
    .0;
    assert_eq!(ok, StatusCode::CREATED);
    let again = call(
        &t.app,
        Method::POST,
        "/api/auth/accept-invite",
        None,
        Some(json!({"token": inv["token"], "password":"uye-parolasi-12345"})),
    )
    .await
    .0;
    assert_eq!(again, StatusCode::BAD_REQUEST);
    for (m, p) in [
        (Method::GET, "/api/users"),
        (Method::GET, "/api/admin/providers"),
        (Method::GET, "/api/budgets"),
        (Method::GET, "/api/settings"),
        (Method::POST, "/api/admin/sync"),
    ] {
        let (st, _, _) = call(
            &t.app,
            m,
            p,
            Some(&member),
            if p.ends_with("sync") {
                Some(json!({}))
            } else {
                None
            },
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "{p}");
    }
    let (st, _, _) = call(
        &t.app,
        Method::POST,
        "/api/users/invite",
        Some(&member),
        Some(json!({"email":"x@y.zz"})),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (_, _, users) = call(&t.app, Method::GET, "/api/users", Some(&owner), None).await;
    let owner_id = users["users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["role"] == "owner")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (st, _, _) = call(
        &t.app,
        Method::PATCH,
        &format!("/api/users/{owner_id}"),
        Some(&owner),
        Some(json!({"status":"disabled"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "kendini devre dışı bırakamaz");
    let mid = users["users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["email"] == "uye@example.com")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (st, _, _) = call(
        &t.app,
        Method::PATCH,
        &format!("/api/users/{mid}"),
        Some(&owner),
        Some(json!({"role":"admin"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _, _) = call(
        &t.app,
        Method::PATCH,
        &format!("/api/users/{owner_id}"),
        Some(&member),
        Some(json!({"role":"member"})),
    )
    .await;
    assert_eq!(
        st,
        StatusCode::FORBIDDEN,
        "artık admin ama sahibi değiştiremez"
    );
    let (st, _, _) = call(
        &t.app,
        Method::PATCH,
        &format!("/api/users/{mid}"),
        Some(&owner),
        Some(json!({"status":"disabled"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        call(&t.app, Method::GET, "/api/me", Some(&member), None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn api_keys_work_with_scopes_and_cannot_administer() {
    let t = t!();
    let owner = setup_owner(&t).await;
    let (st, _, k) = call(
        &t.app,
        Method::POST,
        "/api/api-keys",
        Some(&owner),
        Some(json!({"name":"ci","scopes":["models:read"]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{k}");
    let key = k["key"].as_str().unwrap().to_string();
    assert!(key.starts_with("ayzek_"));
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM api_keys WHERE position($1 in encode(key_hash,'escape')) > 0",
    )
    .bind(&key)
    .fetch_one(&t.db.pool)
    .await
    .unwrap();
    assert_eq!(n, 0);
    assert_eq!(
        call(&t.app, Method::GET, "/api/models", Some(&key), None)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&t.app, Method::GET, "/api/jobs", Some(&key), None)
            .await
            .0,
        StatusCode::FORBIDDEN,
        "scope yok"
    );
    assert_eq!(
        call(&t.app, Method::GET, "/api/users", Some(&key), None)
            .await
            .0,
        StatusCode::FORBIDDEN,
        "yönetim API key'le yapılamaz"
    );
    assert_eq!(
        call(
            &t.app,
            Method::POST,
            "/api/api-keys",
            Some(&key),
            Some(json!({"name":"x"}))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (_, _, me) = call(&t.app, Method::GET, "/api/me", Some(&key), None).await;
    assert_eq!(me["via_api_key"], true);
    let (_, _, list) = call(&t.app, Method::GET, "/api/api-keys", Some(&owner), None).await;
    let id = list[0]["id"].as_str().unwrap();
    assert_eq!(
        call(
            &t.app,
            Method::DELETE,
            &format!("/api/api-keys/{id}"),
            Some(&owner),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&t.app, Method::GET, "/api/models", Some(&key), None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &t.app,
            Method::POST,
            "/api/api-keys",
            Some(&owner),
            Some(json!({"name":"y","scopes":["root"]}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn catalog_listing_filters_detail_and_estimate() {
    let t = t!();
    let owner = setup_owner(&t).await;
    let (st, _, v) = call(
        &t.app,
        Method::GET,
        "/api/models?limit=200",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(v["total"].as_i64().unwrap() >= 15);
    let (_, _, v) = call(
        &t.app,
        Method::GET,
        "/api/models?capability=image_to_video&tier=balanced",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(v["items"].as_array().unwrap().len(), 1);
    let id = v["items"][0]["id"].as_str().unwrap().to_string();
    let (_, _, f) = call(
        &t.app,
        Method::GET,
        "/api/models/facets",
        Some(&owner),
        None,
    )
    .await;
    assert!(!f["categories"].as_array().unwrap().is_empty());
    let (st, _, d) = call(
        &t.app,
        Method::GET,
        &format!("/api/models/{id}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(d["form_schema"]["required"][0], "image_url");
    assert_eq!(d["field_map"]["last_frame"], "last_image");
    let (st, _, e) = call(
        &t.app,
        Method::POST,
        &format!("/api/models/{id}/estimate"),
        Some(&owner),
        Some(json!({"raw":{"duration": 10}})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{e}");
    assert_eq!(
        (e["usd_micro"].as_i64(), e["source"].as_str()),
        (Some(200_000), Some("estimate_endpoint"))
    );
}

#[tokio::test]
async fn job_lifecycle_over_http_with_ownership_and_signed_content() {
    let t = t!();
    let owner = setup_owner(&t).await;
    let member = make_member(&t, &owner, "uye@example.com").await;
    let other = make_member(&t, &owner, "baska@example.com").await;
    let (st, asset) = upload(&t, &member, "foto.png", &t.mock.sample_bytes("image.png")).await;
    assert_eq!(st, StatusCode::CREATED, "{asset}");
    assert_eq!(asset["kind"], "image");
    assert!(asset["thumbnail_url"].is_string());
    let (st, bad) = upload(&t, &member, "x.png", b"<html>merhaba</html>").await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "uzantı PNG ama içerik değil: {bad}"
    );
    let (_, _, m) = call(
        &t.app,
        Method::GET,
        "/api/models?capability=image_to_video&tier=balanced",
        Some(&member),
        None,
    )
    .await;
    let model_id = m["items"][0]["id"].as_str().unwrap().to_string();
    let body = json!({"model_id": model_id, "raw": {"prompt":"merhaba dünya", "image_url": asset["id"], "duration": 5}});
    let (st, _, c) = call_h(
        &t.app,
        Method::POST,
        "/api/jobs",
        Some(&member),
        Some(body.clone()),
        &[("idempotency-key", "abc-1")],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{c}");
    let (st2, _, c2) = call_h(
        &t.app,
        Method::POST,
        "/api/jobs",
        Some(&member),
        Some(body),
        &[("idempotency-key", "abc-1")],
    )
    .await;
    assert_eq!(
        (st2, c2["job_id"].clone(), c2["existing"].clone()),
        (StatusCode::OK, c["job_id"].clone(), json!(true))
    );
    let job_id = c["job_id"].as_str().unwrap().to_string();
    ayzek_jobs::worker::drain(&t.state.jobs, Duration::from_secs(20))
        .await
        .unwrap();
    let (_, _, j) = call(
        &t.app,
        Method::GET,
        &format!("/api/jobs/{job_id}"),
        Some(&member),
        None,
    )
    .await;
    assert_eq!(j["job"]["status"], "completed", "{j}");
    assert_eq!(j["job"]["cost_actual_usd_micro"], 100_000);
    assert_eq!(j["job"]["inputs"].as_array().unwrap().len(), 1);
    let out = &j["job"]["outputs"][0];
    assert_eq!(out["kind"], "video");
    let url = out["url"].as_str().unwrap().to_string();
    assert!(url.starts_with("/api/assets/"));
    let (st, h, _) = call(&t.app, Method::GET, &url, None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(h.get(header::CONTENT_TYPE).unwrap(), "video/mp4");
    let req = Request::builder()
        .uri(&url)
        .header(header::RANGE, "bytes=0-99")
        .body(Body::empty())
        .unwrap();
    let resp = t.app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        resp.into_body().collect().await.unwrap().to_bytes().len(),
        100
    );
    let bad_url = url.replace("sig=", "sig=00");
    assert_eq!(
        call(&t.app, Method::GET, &bad_url, None, None).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &t.app,
            Method::GET,
            &format!("/api/jobs/{job_id}"),
            Some(&other),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &t.app,
            Method::POST,
            &format!("/api/jobs/{job_id}/cancel"),
            Some(&other),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &t.app,
            Method::GET,
            &format!("/api/assets/{}", asset["id"].as_str().unwrap()),
            Some(&other),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &t.app,
            Method::GET,
            &format!("/api/jobs/{job_id}"),
            Some(&owner),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    let (_, _, l) = call(&t.app, Method::GET, "/api/jobs", Some(&other), None).await;
    assert_eq!(l["items"].as_array().unwrap().len(), 0);
    let (_, _, l) = call(
        &t.app,
        Method::GET,
        "/api/jobs?scope=all",
        Some(&other),
        None,
    )
    .await;
    assert_eq!(
        l["items"].as_array().unwrap().len(),
        0,
        "member scope=all kullanamaz"
    );
    let (_, _, l) = call(
        &t.app,
        Method::GET,
        "/api/jobs?scope=all",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(l["items"].as_array().unwrap().len(), 1);
    let (st, _, fs) = call(
        &t.app,
        Method::GET,
        &format!("/api/jobs/{job_id}/form-state"),
        Some(&member),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(fs["raw"]["prompt"], "merhaba dünya");
    assert_eq!(fs["schema_changed"], false);
    assert_eq!(
        call(
            &t.app,
            Method::DELETE,
            &format!("/api/jobs/{job_id}"),
            Some(&member),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &t.app,
            Method::GET,
            &format!("/api/jobs/{job_id}"),
            Some(&member),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn validation_errors_are_422_with_details_and_ssrf_import_blocked() {
    let t = t!();
    let owner = setup_owner(&t).await;
    let (_, _, m) = call(
        &t.app,
        Method::GET,
        "/api/models?capability=image_to_video&tier=balanced",
        Some(&owner),
        None,
    )
    .await;
    let model_id = m["items"][0]["id"].as_str().unwrap().to_string();
    let (st, _, e) = call(
        &t.app,
        Method::POST,
        "/api/jobs",
        Some(&owner),
        Some(json!({"model_id": model_id, "raw": {"prompt":"x"}})),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(e["error"]["details"].to_string().contains("image_url"));
    assert_eq!(e["error"]["code"], "validation_failed");
    for url in [
        "http://127.0.0.1:1/x.png",
        "http://169.254.169.254/latest/meta-data",
        "file:///etc/passwd",
        "http://localhost/x",
        "http://10.0.0.5/x.png",
    ] {
        let (st, _, e) = call(
            &t.app,
            Method::POST,
            "/api/assets/import-url",
            Some(&owner),
            Some(json!({"url": url})),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{url}: {e}");
    }
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs")
        .fetch_one(&t.db.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn approval_flow_permissions_budgets_and_costs_over_http() {
    let t = t!();
    let owner = setup_owner(&t).await;
    let member = make_member(&t, &owner, "uye@example.com").await;
    let (st, _, _) = call(
        &t.app,
        Method::PUT,
        "/api/settings",
        Some(&member),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (_, _, mut s) = call(&t.app, Method::GET, "/api/settings", Some(&owner), None).await;
    s["approval_threshold_usd_micro"] = json!(5_000);
    assert_eq!(
        call(&t.app, Method::PUT, "/api/settings", Some(&owner), Some(s))
            .await
            .0,
        StatusCode::OK
    );
    let (_, _, pub_s) = call(
        &t.app,
        Method::GET,
        "/api/settings/public",
        Some(&member),
        None,
    )
    .await;
    assert!(
        pub_s["consent"]["aydinlatma_metni"]
            .as_str()
            .unwrap()
            .contains("YER TUTUCU"),
        "rıza metni yer tutucu ve yapılandırılabilir"
    );
    let (_, _, m) = call(
        &t.app,
        Method::GET,
        "/api/models?capability=text_to_image",
        Some(&member),
        None,
    )
    .await;
    let model_id = m["items"][0]["id"].as_str().unwrap().to_string();
    let (st, _, c) = call(
        &t.app,
        Method::POST,
        "/api/jobs",
        Some(&member),
        Some(json!({"model_id": model_id, "raw":{"prompt":"x"}})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(c["status"], "awaiting_approval");
    let job = c["job_id"].as_str().unwrap();
    assert_eq!(
        call(
            &t.app,
            Method::POST,
            &format!("/api/jobs/{job}/approve"),
            Some(&member),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &t.app,
            Method::POST,
            &format!("/api/jobs/{job}/approve"),
            Some(&owner),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    ayzek_jobs::worker::drain(&t.state.jobs, Duration::from_secs(20))
        .await
        .unwrap();
    let (_, _, j) = call(
        &t.app,
        Method::GET,
        &format!("/api/jobs/{job}"),
        Some(&member),
        None,
    )
    .await;
    assert_eq!(j["job"]["status"], "completed");
    let (st, _, b) = call(
        &t.app,
        Method::POST,
        "/api/budgets",
        Some(&owner),
        Some(json!({"scope":"global","period":"daily","limit_usd_micro":1,"mode":"block"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{b}");
    let (st, _, e) = call(
        &t.app,
        Method::POST,
        "/api/jobs",
        Some(&member),
        Some(json!({"model_id": model_id, "raw":{"prompt":"y"}})),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(e["error"]["code"], "budget_exceeded");
    assert_eq!(
        call(
            &t.app,
            Method::POST,
            "/api/budgets",
            Some(&owner),
            Some(json!({"scope":"user","period":"daily","limit_usd_micro":1,"mode":"block"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST,
        "kapsam anahtarı zorunlu"
    );
    let (st, _, r) = call(
        &t.app,
        Method::GET,
        "/api/costs/summary?group_by=model",
        Some(&member),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(r["total_actual_usd_micro"], 10_000);
    let (_, h, csv) = call(
        &t.app,
        Method::GET,
        "/api/costs/export.csv?group_by=provider",
        Some(&owner),
        None,
    )
    .await;
    assert!(h
        .get(header::CONTENT_TYPE)
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("text/csv"));
    assert!(csv.as_str().unwrap().contains("mock,0.010000"), "{csv}");
    let (_, _, ov) = call(
        &t.app,
        Method::GET,
        "/api/costs/overview",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(ov["approval_threshold_usd_micro"], 5_000);
    let bid = b["id"].as_str().unwrap();
    assert_eq!(
        call(
            &t.app,
            Method::DELETE,
            &format!("/api/budgets/{bid}"),
            Some(&owner),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    let (_, _, a) = call(&t.app, Method::GET, "/api/admin/audit", Some(&owner), None).await;
    let actions: Vec<&str> = a
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["action"].as_str().unwrap())
        .collect();
    for want in ["setup", "job.approve", "budget.create", "settings.update"] {
        assert!(
            actions.contains(&want),
            "{want} denetim kaydında yok: {actions:?}"
        );
    }
}

#[tokio::test]
async fn provider_key_is_encrypted_never_returned_and_applied() {
    let t = t!();
    let owner = setup_owner(&t).await;
    let (st, _, v) = call(
        &t.app,
        Method::PUT,
        "/api/admin/providers/mock/key",
        Some(&owner),
        Some(json!({"api_key":"sk-super-secret-1234"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["last4"], "1234");
    assert_eq!(
        t.hook_calls.lock().unwrap().clone(),
        vec![Some("sk-super-secret-1234".to_string())]
    );
    let (ct, nonce): (Vec<u8>, Vec<u8>) = sqlx::query_as(
        "SELECT ciphertext, nonce FROM provider_credentials WHERE provider_id='mock'",
    )
    .fetch_one(&t.db.pool)
    .await
    .unwrap();
    assert!(!String::from_utf8_lossy(&ct).contains("super-secret"));
    assert_eq!(
        t.state.master_key.decrypt(&ct, &nonce, b"mock").unwrap(),
        b"sk-super-secret-1234"
    );
    let (_, _, p) = call(
        &t.app,
        Method::GET,
        "/api/admin/providers",
        Some(&owner),
        None,
    )
    .await;
    assert!(
        !p.to_string().contains("super-secret"),
        "anahtar yanıtlarda asla görünmez"
    );
    assert_eq!(p[0]["key"]["source"], "database");
    assert_eq!(p[0]["key"]["last4"], "1234");
    assert_eq!(
        call(
            &t.app,
            Method::PUT,
            "/api/admin/providers/mock/key",
            Some(&owner),
            Some(json!({"api_key":"x"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            &t.app,
            Method::PUT,
            "/api/admin/providers/yok/key",
            Some(&owner),
            Some(json!({"api_key":"yeterince-uzun-anahtar"}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    call(
        &t.app,
        Method::DELETE,
        "/api/admin/providers/mock/key",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(t.hook_calls.lock().unwrap().last().unwrap(), &None);
    let (_, _, test) = call(
        &t.app,
        Method::POST,
        "/api/admin/providers/mock/test",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(test["balance_usd_micro"], 42_000_000);
    let (_, _, m) = call(
        &t.app,
        Method::GET,
        "/api/models?capability=text_to_image",
        Some(&owner),
        None,
    )
    .await;
    let mid = m["items"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(
        call(
            &t.app,
            Method::PATCH,
            &format!("/api/admin/models/{mid}"),
            Some(&owner),
            Some(json!({"hidden": true, "display_name_override":"Resim"}))
        )
        .await
        .0,
        StatusCode::OK
    );
    let (_, _, m2) = call(
        &t.app,
        Method::GET,
        "/api/models?capability=text_to_image",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(m2["total"], 0);
    let (_, _, m3) = call(
        &t.app,
        Method::GET,
        "/api/models?capability=text_to_image&include_hidden=true",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(m3["items"][0]["display_name"], "Resim");
}

#[tokio::test]
async fn webhook_route_requires_valid_token_and_health_endpoints() {
    let t = t!();
    let (st, _, _) = call(
        &t.app,
        Method::POST,
        &format!("/hooks/mock/{}/yanlis", uuid::Uuid::now_v7()),
        None,
        Some(json!({"id":"x"})),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, _, h) = call(&t.app, Method::GET, "/healthz", None, None).await;
    assert_eq!((st, h["status"].clone()), (StatusCode::OK, json!("ok")));
    let (st, h, _) = call(&t.app, Method::GET, "/readyz", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(h.get("x-content-type-options").unwrap(), "nosniff");
}

#[tokio::test]
async fn sse_stream_replays_missed_events_with_single_use_ticket() {
    let t = t!();
    let owner = setup_owner(&t).await;
    let (_, _, m) = call(
        &t.app,
        Method::GET,
        "/api/models?capability=text_to_image",
        Some(&owner),
        None,
    )
    .await;
    let model_id = m["items"][0]["id"].as_str().unwrap().to_string();
    let (_, _, c) = call(
        &t.app,
        Method::POST,
        "/api/jobs",
        Some(&owner),
        Some(json!({"model_id": model_id, "raw":{"prompt":"x"}})),
    )
    .await;
    ayzek_jobs::worker::drain(&t.state.jobs, Duration::from_secs(20))
        .await
        .unwrap();
    let (st, _, tk) = call(
        &t.app,
        Method::POST,
        "/api/jobs/stream-ticket",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let ticket = tk["ticket"].as_str().unwrap().to_string();
    let req = Request::builder()
        .uri(format!("/api/jobs/stream?ticket={ticket}&last_event_id=0"))
        .body(Body::empty())
        .unwrap();
    let resp = t.app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp
        .headers()
        .get(header::CONTENT_TYPE)
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("text/event-stream"));
    let mut body = resp.into_body();
    let mut text = String::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !text.contains("completed") && tokio::time::Instant::now() < deadline {
        if let Ok(Some(Ok(frame))) =
            tokio::time::timeout(Duration::from_millis(500), body.frame()).await
        {
            if let Some(d) = frame.data_ref() {
                text.push_str(&String::from_utf8_lossy(d));
            }
        }
    }
    assert!(
        text.contains("event: job")
            && text.contains(c["job_id"].as_str().unwrap())
            && text.contains("completed"),
        "{text}"
    );
    let req = Request::builder()
        .uri(format!("/api/jobs/stream?ticket={ticket}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        t.app.clone().oneshot(req).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let member = make_member(&t, &owner, "uye@example.com").await;
    let (_, _, tk) = call(
        &t.app,
        Method::POST,
        "/api/jobs/stream-ticket",
        Some(&member),
        None,
    )
    .await;
    let req = Request::builder()
        .uri(format!(
            "/api/jobs/stream?ticket={}&last_event_id=0",
            tk["ticket"].as_str().unwrap()
        ))
        .body(Body::empty())
        .unwrap();
    let mut body = t.app.clone().oneshot(req).await.unwrap().into_body();
    let mut text = String::new();
    if let Ok(Some(Ok(frame))) =
        tokio::time::timeout(Duration::from_millis(600), body.frame()).await
    {
        if let Some(d) = frame.data_ref() {
            text.push_str(&String::from_utf8_lossy(d));
        }
    }
    assert!(
        !text.contains(c["job_id"].as_str().unwrap()),
        "başka kullanıcının olayı sızdı"
    );
}

#[tokio::test]
async fn scene_editor_project_render_and_generation_actions_over_http() {
    let t = t!();
    let owner = setup_owner(&t).await;
    let member = make_member(&t, &owner, "uye@example.com").await;
    let other = make_member(&t, &owner, "baska@example.com").await;
    let (_, v1) = upload(&t, &member, "a.mp4", &t.mock.sample_bytes("video.mp4")).await;
    let (_, v2) = upload(
        &t,
        &member,
        "b.mp4",
        &t.mock.sample_bytes("video_silent.mp4"),
    )
    .await;
    let (_, img) = upload(&t, &member, "i.png", &t.mock.sample_bytes("image.png")).await;
    // proje oluştur + kaydet
    let (st, _, p) = call(
        &t.app,
        Method::POST,
        "/api/edit-projects",
        Some(&member),
        Some(json!({"name":"Reklam"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{p}");
    let pid = p["id"].as_str().unwrap().to_string();
    let doc = json!({"name":"Reklam","output":{"aspect":"9:16","fit":"crop","short_side":720},"scenes":[
        {"asset_id": v1["id"], "transition":"dissolve","transition_ms":500},
        {"asset_id": v2["id"], "transition":"none"}]});
    assert_eq!(
        call(
            &t.app,
            Method::PUT,
            &format!("/api/edit-projects/{pid}"),
            Some(&member),
            Some(doc.clone())
        )
        .await
        .0,
        StatusCode::OK
    );
    let (_, _, g) = call(
        &t.app,
        Method::GET,
        &format!("/api/edit-projects/{pid}"),
        Some(&member),
        None,
    )
    .await;
    assert_eq!(g["doc"]["scenes"].as_array().unwrap().len(), 2);
    assert_eq!(g["assets"].as_array().unwrap().len(), 2);
    // doğrulama: görsel sahne 400, geçersiz geçiş 422, başkasının projesi 404
    let mut bad = doc.clone();
    bad["scenes"][1]["asset_id"] = img["id"].clone();
    assert_eq!(
        call(
            &t.app,
            Method::PUT,
            &format!("/api/edit-projects/{pid}"),
            Some(&member),
            Some(bad)
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let mut bad = doc.clone();
    bad["scenes"][0]["transition"] = json!("wipe;evil");
    assert_eq!(
        call(
            &t.app,
            Method::PUT,
            &format!("/api/edit-projects/{pid}"),
            Some(&member),
            Some(bad)
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(
            &t.app,
            Method::GET,
            &format!("/api/edit-projects/{pid}"),
            Some(&other),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &t.app,
            Method::PUT,
            &format!("/api/edit-projects/{pid}"),
            Some(&other),
            Some(doc.clone())
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    // başkasının asset'ini sahneye koyamaz
    let (_, theirs) = upload(&t, &other, "c.mp4", &t.mock.sample_bytes("video.mp4")).await;
    let mut steal = doc.clone();
    steal["scenes"][0]["asset_id"] = theirs["id"].clone();
    assert_eq!(
        call(
            &t.app,
            Method::PUT,
            &format!("/api/edit-projects/{pid}"),
            Some(&member),
            Some(steal)
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    // render (önizleme) → tamamlanır
    let (st, _, r) = call(
        &t.app,
        Method::POST,
        &format!("/api/edit-projects/{pid}/render"),
        Some(&member),
        Some(json!({"profile":"preview"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{r}");
    assert_eq!(
        call(
            &t.app,
            Method::POST,
            &format!("/api/edit-projects/{pid}/render"),
            Some(&other),
            Some(json!({}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    ayzek_jobs::worker::drain(&t.state.jobs, Duration::from_secs(60))
        .await
        .unwrap();
    let (_, _, rs) = call(
        &t.app,
        Method::GET,
        &format!("/api/edit-projects/{pid}/renders"),
        Some(&member),
        None,
    )
    .await;
    assert_eq!(rs[0]["status"], "completed", "{rs}");
    assert_eq!(rs[0]["output"]["kind"], "video");
    assert_eq!(rs[0]["output"]["height"], 854, "9:16 önizleme: 480x854");
    // son kareden devam et
    let vid = v1["id"].as_str().unwrap();
    let (st, _, lf) = call(
        &t.app,
        Method::POST,
        &format!("/api/assets/{vid}/last-frame"),
        Some(&member),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{lf}");
    assert_eq!(lf["frame"]["kind"], "image");
    assert_eq!(lf["model"]["name"], "mock-i2v");
    assert_eq!(lf["image_field"], "image_url");
    assert_eq!(
        call(
            &t.app,
            Method::POST,
            &format!("/api/assets/{vid}/last-frame"),
            Some(&other),
            Some(json!({}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    // iki kare arası + uzat
    let body = json!({"first_asset_id": lf["frame"]["id"], "last_asset_id": img["id"], "prompt":"geçiş", "duration_s": 4});
    let (st, _, b) = call(
        &t.app,
        Method::POST,
        "/api/actions/between-frames",
        Some(&member),
        Some(body),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{b}");
    let (st, _, e) = call(
        &t.app,
        Method::POST,
        "/api/actions/extend",
        Some(&member),
        Some(json!({"asset_id": v1["id"], "prompt":"devam"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{e}");
    let (st, _, _) = call(
        &t.app,
        Method::POST,
        "/api/actions/extend",
        Some(&member),
        Some(json!({"asset_id": img["id"]})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "görsel uzatılamaz");
    ayzek_jobs::worker::drain(&t.state.jobs, Duration::from_secs(60))
        .await
        .unwrap();
    for j in [&b, &e] {
        let (_, _, d) = call(
            &t.app,
            Method::GET,
            &format!("/api/jobs/{}", j["job_id"].as_str().unwrap()),
            Some(&member),
            None,
        )
        .await;
        assert_eq!(d["job"]["status"], "completed", "{d}");
    }
    // silme
    assert_eq!(
        call(
            &t.app,
            Method::DELETE,
            &format!("/api/edit-projects/{pid}"),
            Some(&member),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &t.app,
            Method::GET,
            &format!("/api/edit-projects/{pid}"),
            Some(&member),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

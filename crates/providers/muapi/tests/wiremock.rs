// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! HTTP katmanı testleri: yalnızca `wiremock`; gerçek muapi'ye istek atılmaz.
use ayzek_core::provider::*;
use ayzek_core::{ProviderError, Usd};
use ayzek_provider_muapi::{MuapiConfig, MuapiProvider};
use futures::StreamExt;
use secrecy::SecretString;
use serde_json::json;
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn provider(server: &MockServer, key: Option<&str>) -> MuapiProvider {
    MuapiProvider::new(
        MuapiConfig {
            origin: server.uri(),
            get_retries: 1,
            ..Default::default()
        },
        key.map(SecretString::from),
    )
}

#[tokio::test]
async fn catalog_list_and_model_fetch_use_fixtures_without_key() {
    let s = MockServer::start().await;
    let list = include_str!("fixtures/models_list.json");
    Mock::given(method("GET"))
        .and(path("/api/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(list, "application/json"))
        .mount(&s)
        .await;
    let one = include_str!("fixtures/model_grok15_i2v.json");
    Mock::given(method("GET"))
        .and(path("/api/v1/models/grok-imagine-video-1-5-image-to-video"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(one, "application/json"))
        .mount(&s)
        .await;
    let p = provider(&s, None); // katalog anahtarsız çalışır (canlı doğrulama: herkese açık)
    let models = p.list_models().await.unwrap();
    assert_eq!(models.len(), 878);
    let d = p
        .fetch_model("grok-imagine-video-1-5-image-to-video")
        .await
        .unwrap();
    assert_eq!(d.form_schema["properties"]["duration"]["type"], "integer");
    assert_eq!(d.summary.input_fields.len(), 7);
    assert!(d.summary.estimate_supported);
}

#[tokio::test]
async fn submit_sends_key_endpoint_and_webhook_query_only() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/grok-imagine-video-1-5-image-to-video"))
        .and(header("x-api-key", "k-123"))
        .and(query_param(
            "webhook",
            "https://hook.example/hooks/muapi/1/tok",
        ))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("X-MuAPI-Cost-USD", "0.40")
                .set_body_json(json!({"request_id":"req-1","status":"queued"})),
        )
        .expect(1)
        .mount(&s)
        .await;
    let p = provider(&s, Some("k-123"));
    let ack = p
        .submit(SubmitRequest {
            model: "grok-imagine-video-1-5-image-to-video".into(),
            endpoint: "/api/v1/grok-imagine-video-1-5-image-to-video".into(),
            input: json!({"image_url":"https://x/a.png","duration":8}),
            webhook_url: Some("https://hook.example/hooks/muapi/1/tok".into()),
            idempotency_key: None,
        })
        .await
        .unwrap();
    assert_eq!(ack.external_id, "req-1");
    assert_eq!(ack.phase, ProviderPhase::Queued);
    assert_eq!(ack.cost.unwrap().amount_usd, Some(Usd(400_000)));
    // gövdede webhook_url alanı OLMAMALI
    let reqs = s.received_requests().await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&reqs[0].body).unwrap();
    assert!(body.get("webhook_url").is_none());
    assert_eq!(body["duration"], 8);
}

#[tokio::test]
async fn submit_without_webhook_has_no_query() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/m"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id":"r2"})))
        .mount(&s)
        .await;
    let p = provider(&s, Some("k"));
    p.submit(SubmitRequest {
        model: "m".into(),
        endpoint: "/api/v1/m".into(),
        input: json!({}),
        webhook_url: None,
        idempotency_key: None,
    })
    .await
    .unwrap();
    let reqs = s.received_requests().await.unwrap();
    assert!(
        reqs[0].url.query().is_none(),
        "PUBLIC_BASE_URL yoksa webhook gönderilmemeli"
    );
}

#[tokio::test]
async fn poll_parses_result_cost_and_nsfw() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/predictions/req-1/result"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("X-MuAPI-Cost-USD", "0.40")
                .set_body_json(json!({"id":"req-1","status":"completed","outputs":["https://cdn.example/out.mp4"],"has_nsfw_contents":[false]})),
        )
        .mount(&s)
        .await;
    let snap = provider(&s, Some("k")).poll("req-1").await.unwrap();
    assert_eq!(snap.phase, ProviderPhase::Completed);
    assert_eq!(snap.outputs, vec!["https://cdn.example/out.mp4"]);
    assert_eq!(snap.cost.unwrap().amount_usd, Some(Usd(400_000)));
}

#[tokio::test]
async fn error_statuses_are_classified() {
    let s = MockServer::start().await;
    for (code, body) in [
        (401, json!({"detail":"bad key"})),
        (402, json!({})),
        (422, json!({"detail":[{"msg":"image_url zorunlu"}]})),
        (429, json!({})),
        (503, json!({})),
    ] {
        Mock::given(method("POST"))
            .and(path(format!("/api/v1/e{code}")))
            .respond_with(ResponseTemplate::new(code).set_body_json(body))
            .mount(&s)
            .await;
    }
    let p = provider(&s, Some("k"));
    let call = |c: u16| {
        let p = p.clone();
        async move {
            p.submit(SubmitRequest {
                model: "x".into(),
                endpoint: format!("/api/v1/e{c}"),
                input: json!({}),
                webhook_url: None,
                idempotency_key: None,
            })
            .await
            .unwrap_err()
        }
    };
    assert!(matches!(call(401).await, ProviderError::Auth(_)));
    assert!(matches!(call(402).await, ProviderError::Rejected(_)));
    match call(422).await {
        ProviderError::InvalidInput(m) => assert!(m.contains("image_url zorunlu")),
        e => panic!("{e:?}"),
    }
    assert!(matches!(call(429).await, ProviderError::RateLimited(_)));
    let e = call(503).await;
    assert!(matches!(e, ProviderError::Unavailable(_)) && e.is_fallbackable());
}

#[tokio::test]
async fn missing_key_fails_fast_without_network() {
    let s = MockServer::start().await;
    let p = provider(&s, None);
    assert!(matches!(
        p.poll("x").await.unwrap_err(),
        ProviderError::Auth(_)
    ));
    assert!(matches!(
        p.estimate_cost("m", &json!({})).await.unwrap_err(),
        ProviderError::Auth(_)
    ));
    assert!(s.received_requests().await.unwrap().is_empty());
    p.set_api_key(Some(SecretString::from("late")));
    assert!(p.has_key());
}

#[tokio::test]
async fn get_retries_transient_5xx_but_post_never_retries() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/predictions/r/result"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(1)
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/predictions/r/result"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"status":"processing"})))
        .mount(&s)
        .await;
    let p = provider(&s, Some("k"));
    assert_eq!(p.poll("r").await.unwrap().phase, ProviderPhase::Running);
    Mock::given(method("POST"))
        .and(path("/api/v1/flaky"))
        .respond_with(ResponseTemplate::new(503))
        .expect(1)
        .mount(&s)
        .await;
    let _ = p
        .submit(SubmitRequest {
            model: "f".into(),
            endpoint: "/api/v1/flaky".into(),
            input: json!({}),
            webhook_url: None,
            idempotency_key: None,
        })
        .await;
}

#[tokio::test]
async fn estimate_upload_delete_balance() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/models/m/estimate-cost"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"cost": 0.64})))
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v1/upload_file"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"url":"https://cdn.muapi/up/a.png"})),
        )
        .mount(&s)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/v1/predictions/r1/media"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ok":true})))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/account/balance"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"balance_usd": 12.5})))
        .mount(&s)
        .await;
    let p = provider(&s, Some("k"));
    assert_eq!(
        p.estimate_cost("m", &json!({"duration": 8}))
            .await
            .unwrap()
            .usd,
        Usd(640_000)
    );
    let up = p
        .upload(MediaSource {
            data: bytes::Bytes::from_static(b"png"),
            filename: "a.png".into(),
            mime: "image/png".into(),
        })
        .await
        .unwrap();
    assert_eq!(up.url, "https://cdn.muapi/up/a.png");
    assert!(up.expires_at.is_some());
    p.delete_media("r1").await.unwrap();
    assert_eq!(
        p.account_balance().await.unwrap().usd,
        Some(Usd(12_500_000))
    );
    assert!(matches!(
        p.cancel("r1").await.unwrap_err(),
        ProviderError::Unsupported(_)
    ));
}

#[tokio::test]
async fn quality_hints_from_openapi_summaries() {
    let s = MockServer::start().await;
    let sums: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/openapi_summaries.json")).unwrap();
    let mut paths = serde_json::Map::new();
    for (k, v) in sums.as_object().unwrap() {
        paths.insert(k.clone(), json!({"post": {"summary": v}}));
    }
    Mock::given(method("GET"))
        .and(path("/openapi.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"paths": paths})))
        .mount(&s)
        .await;
    let hints = provider(&s, None).quality_hints().await.unwrap();
    assert!(hints.len() > 400, "etiketli op sayısı {}", hints.len());
    assert!(hints
        .values()
        .all(|v| ["best", "balanced", "fast", "budget"].contains(&v.as_str())));
}

#[tokio::test]
async fn voices_and_confirm() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/suno-voices"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"voices":[{"id":7,"name":"Benim Sesim","language":"tr"}]})),
        )
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v1/suno-voice-clone/req-9/confirm"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ok":true})))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/v1/suno-voices/7"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .expect(1)
        .mount(&s)
        .await;
    let p = provider(&s, Some("k"));
    let ops = p.voice_ops().unwrap();
    let v = ops.list_voices().await.unwrap();
    assert_eq!(
        (v[0].id.as_str(), v[0].name.as_str(), v[0].cloned),
        ("7", "Benim Sesim", true)
    );
    ops.confirm_clone("req-9").await.unwrap();
    ops.delete_voice("7").await.unwrap();
}

#[tokio::test]
async fn llm_complete_and_stream() {
    let s = MockServer::start().await;
    let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"Mer\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"haba\"}}]}\n\ndata: [DONE]\n\n";
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(wiremock::matchers::body_partial_json(
            json!({"stream": true}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_raw(sse, "text/event-stream"))
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(
                json!({"choices":[{"message":{"role":"assistant","content":"selam"}}]}),
            ),
        )
        .mount(&s)
        .await;
    let p = provider(&s, Some("k"));
    let ops = p.llm_ops().unwrap();
    let req = LlmRequest {
        model: "gpt-x".into(),
        messages: vec![LlmMessage {
            role: "user".into(),
            content: "hi".into(),
        }],
        ..Default::default()
    };
    assert_eq!(ops.complete(req.clone()).await.unwrap().text, "selam");
    let parts: Vec<String> = ops
        .stream(req)
        .await
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
        .await;
    assert_eq!(parts.concat(), "Merhaba");
}

#[test]
fn webhook_hint_parsing() {
    let p = MuapiProvider::new(MuapiConfig::default(), None);
    let h = p
        .parse_webhook(
            &http::HeaderMap::new(),
            br#"{"id":"abc","status":"completed","outputs":["x"]}"#,
        )
        .unwrap();
    assert_eq!(
        (h.external_id.as_deref(), h.status.as_deref()),
        (Some("abc"), Some("completed"))
    );
    assert!(p
        .parse_webhook(&http::HeaderMap::new(), b"not json")
        .is_err());
}

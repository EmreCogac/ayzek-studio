// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! HTTP API (axum): kimlik, katalog, job'lar, asset'ler, maliyet, yönetim, SSE, webhook (ADR-0008/0013).
pub mod auth;
pub mod error;
pub mod hub;
pub mod ratelimit;
pub mod routes;
pub mod state;

use axum::extract::DefaultBodyLimit;
use axum::http::{header, HeaderValue, Method};
use axum::routing::{delete, get, patch, post, put};
use axum::Router;
use routes::{admin, assets, auth as rauth, costs, editor, health, jobs, models, users};
pub use state::{ApiConfig, AppState, KeyHook};
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

pub fn router(state: AppState) -> Router {
    let upload_limit = state.cfg.max_upload_bytes;
    let api = Router::new()
        // kimlik
        .route("/auth/status", get(rauth::status))
        .route("/auth/setup", post(rauth::setup))
        .route("/auth/login", post(rauth::login))
        .route("/auth/refresh", post(rauth::refresh))
        .route("/auth/logout", post(rauth::logout))
        .route("/auth/accept-invite", post(rauth::accept_invite))
        .route("/me", get(rauth::me))
        // kullanıcılar / anahtarlar
        .route("/users", get(users::list))
        .route("/users/invite", post(users::invite))
        .route("/users/invitations/{id}", delete(users::revoke_invite))
        .route("/users/{id}", patch(users::patch))
        .route("/api-keys", get(users::list_keys).post(users::create_key))
        .route("/api-keys/{id}", delete(users::revoke_key))
        // katalog
        .route("/models", get(models::list))
        .route("/models/facets", get(models::facets))
        .route("/models/{id}", get(models::get))
        .route("/models/{id}/estimate", post(models::estimate))
        // job'lar
        .route("/jobs", get(jobs::list).post(jobs::create))
        .route("/jobs/stream-ticket", post(jobs::ticket))
        .route("/jobs/stream", get(jobs::stream))
        .route("/jobs/{id}", get(jobs::get).delete(jobs::delete))
        .route("/jobs/{id}/cancel", post(jobs::cancel))
        .route("/jobs/{id}/retry", post(jobs::retry))
        .route("/jobs/{id}/approve", post(jobs::approve))
        .route("/jobs/{id}/reject", post(jobs::reject))
        .route("/jobs/{id}/form-state", get(jobs::form_state))
        // asset'ler
        .route(
            "/assets",
            get(assets::list)
                .post(assets::upload)
                .layer(DefaultBodyLimit::max(upload_limit)),
        )
        .route("/assets/import-url", post(assets::import_url))
        .route("/assets/{id}", get(assets::get).delete(assets::delete))
        .route("/assets/{id}/content", get(assets::content))
        .route("/assets/{id}/last-frame", post(editor::last_frame))
        // sahne editörü + üretim aksiyonları (Faz 2)
        .route("/edit-projects", get(editor::list).post(editor::create))
        .route(
            "/edit-projects/{id}",
            get(editor::get).put(editor::save).delete(editor::delete),
        )
        .route("/edit-projects/{id}/render", post(editor::start_render))
        .route("/edit-projects/{id}/renders", get(editor::renders))
        .route("/actions/between-frames", post(editor::between_frames))
        .route("/actions/extend", post(editor::extend))
        // maliyet
        .route("/costs/summary", get(costs::summary))
        .route("/costs/export.csv", get(costs::export_csv))
        .route("/costs/overview", get(costs::overview))
        .route(
            "/budgets",
            get(costs::list_budgets).post(costs::create_budget),
        )
        .route(
            "/budgets/{id}",
            patch(costs::patch_budget).delete(costs::delete_budget),
        )
        .route(
            "/settings",
            get(costs::get_settings).put(costs::put_settings),
        )
        .route("/settings/public", get(costs::public_settings))
        // yönetim
        .route("/admin/providers", get(admin::providers))
        .route("/admin/providers/{id}", patch(admin::patch_provider))
        .route(
            "/admin/providers/{id}/key",
            put(admin::set_key).delete(admin::delete_key),
        )
        .route("/admin/providers/{id}/test", post(admin::test_provider))
        .route("/admin/sync", post(admin::sync))
        .route("/admin/models/{id}", patch(admin::patch_model))
        .route("/admin/audit", get(admin::audit))
        .route("/admin/queue", get(admin::queue_stats));

    let mut app = Router::new()
        .nest("/api", api)
        .route("/hooks/{provider}/{job_id}/{token}", post(jobs::hook))
        .route("/healthz", get(health::healthz))
        .route("/readyz", get(health::readyz))
        .route("/metrics", get(health::metrics));

    if let Some(dir) = state
        .web_dir
        .clone()
        .filter(|d| d.join("index.html").exists())
    {
        app = app
            .fallback_service(ServeDir::new(&dir).fallback(ServeFile::new(dir.join("index.html"))));
    }
    let mut app = app
        .layer(TraceLayer::new_for_http())
        .layer(axum::middleware::map_response(security_headers));
    if !state.cfg.cors_origins.is_empty() {
        let origins: Vec<HeaderValue> = state
            .cfg
            .cors_origins
            .iter()
            .filter_map(|o| o.parse().ok())
            .collect();
        app = app.layer(
            CorsLayer::new()
                .allow_origin(origins)
                .allow_methods([
                    Method::GET,
                    Method::POST,
                    Method::PUT,
                    Method::PATCH,
                    Method::DELETE,
                ])
                .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE])
                .allow_credentials(true),
        );
    }
    app.with_state(state)
}

async fn security_headers(mut resp: axum::response::Response) -> axum::response::Response {
    let h = resp.headers_mut();
    h.entry("x-content-type-options")
        .or_insert(HeaderValue::from_static("nosniff"));
    h.entry("x-frame-options")
        .or_insert(HeaderValue::from_static("DENY"));
    h.entry("referrer-policy")
        .or_insert(HeaderValue::from_static("same-origin"));
    resp
}

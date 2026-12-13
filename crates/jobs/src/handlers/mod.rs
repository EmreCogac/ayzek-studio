// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Görev işleyicileri ve dağıtıcı.
pub mod mirror;
pub mod periodic;
pub mod poll;
pub mod prepare;

use crate::config::JobsCtx;
use crate::queue::Task;
use crate::state::{self, Patch};
use async_trait::async_trait;
use ayzek_core::job::JobStatus;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use uuid::Uuid;

/// İşleyici sonucu.
#[derive(Debug)]
pub enum Outcome {
    Done,
    /// Aynı görevi (yeni payload ile) ileri bir zamana planla.
    RetryAt(DateTime<Utc>, Option<Value>),
}

pub type HResult = Result<Outcome, String>;

/// Dış crate'lerin (avatar flow'ları, render) kaydettiği işleyiciler.
#[async_trait]
pub trait TaskHandler: Send + Sync {
    async fn run(&self, ctx: &JobsCtx, task: &Task) -> HResult;
}

pub async fn dispatch(
    ctx: &JobsCtx,
    task: &Task,
    extra: &std::collections::HashMap<String, std::sync::Arc<dyn TaskHandler>>,
) -> HResult {
    match task.kind.as_str() {
        "prepare_submit" => prepare::run(ctx, task).await,
        "poll" => poll::run(ctx, task).await,
        "mirror" => mirror::run(ctx, task).await,
        "sync_catalog" => periodic::sync_catalog(ctx, task).await,
        "balance_check" => periodic::balance_check(ctx, task).await,
        "reconcile" => periodic::reconcile(ctx, task).await,
        "render" => crate::editor::render::run(ctx, task).await,
        other => match extra.get(other) {
            Some(h) => h.run(ctx, task).await,
            None => Err(format!("bilinmeyen görev türü: {other}")),
        },
    }
}

/// Job'u hata koduyla `failed` yapar (+ deneme kaydı). Zaten terminal ise sessizce geçer.
pub async fn fail_job(ctx: &JobsCtx, job_id: Uuid, code: &str, message: &str) {
    let r = state::transition(
        &ctx.pool,
        job_id,
        JobStatus::Failed,
        json!({"error_code": code, "error": message}),
        Patch {
            error_code: Some(code.into()),
            error_message: Some(message.chars().take(2000).collect()),
            ..Default::default()
        },
    )
    .await;
    match r {
        Ok(_) => tracing::warn!(%job_id, code, message, "job başarısız"),
        Err(state::StateError::Invalid { .. }) => {}
        Err(e) => tracing::error!(%job_id, error = %e, "job failed durumuna alınamadı"),
    }
}

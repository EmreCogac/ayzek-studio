// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
#![allow(dead_code)]
use ayzek_core::provider::ProviderRegistry;
use ayzek_core::testkit::TestDb;
use ayzek_jobs::{create_generation, CreateJob, CreatedJob, JobsConfig, JobsCtx};
use ayzek_provider_mock::MockProvider;
use ayzek_registry::query::{self, ModelRow};
use ayzek_registry::{sync_provider, Overrides, SyncOptions};
use ayzek_storage::ssrf::FetchPolicy;
use ayzek_storage::{BlobStore, IngestOptions, NoopGate, StorageConfig, StorageCtx};
use bytes::Bytes;
use secrecy::SecretString;
use serde_json::{json, Map, Value};
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

pub struct Env {
    pub db: TestDb,
    pub ctx: JobsCtx,
    pub mock: MockProvider,
    pub user: Uuid,
    pub dir: tempfile::TempDir,
}

pub async fn setup() -> Option<Env> {
    setup_with(|_| {}, None).await
}

pub async fn setup_with(
    tweak: impl FnOnce(&mut JobsConfig),
    public_base: Option<&str>,
) -> Option<Env> {
    let db = TestDb::new().await?;
    let mock = MockProvider::start("mock").await;
    let dir = tempfile::tempdir().unwrap();
    let overrides = Overrides::from_yaml_str("models:\n  - match: [\"mock-talking-avatar\"]\n    traits: { audio_seconds: [2.0, 60.0] }\n").unwrap();
    sync_provider(&db.pool, &mock, &overrides, &SyncOptions::default())
        .await
        .unwrap();
    sqlx::query("INSERT INTO organization (id, name) VALUES (1, 'Test Org')")
        .execute(&db.pool)
        .await
        .unwrap();
    let user = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO users (id,email,password_hash,role) VALUES ($1,'owner@test.io','x','owner')",
    )
    .bind(user)
    .execute(&db.pool)
    .await
    .unwrap();
    let storage = StorageCtx {
        pool: db.pool.clone(),
        blobs: BlobStore::new(
            &StorageConfig::Local {
                root: dir.path().join("blobs"),
            },
            SecretString::from("sign"),
        )
        .unwrap(),
        gate: Arc::new(NoopGate),
        fetch: FetchPolicy {
            allow_private: true,
            ..Default::default()
        }, // mock medya sunucusu 127.0.0.1'de
        max_upload_bytes: 100 * 1024 * 1024,
    };
    let mut cfg = JobsConfig {
        poll_initial: Duration::from_millis(5),
        poll_max: Duration::from_millis(20),
        ..Default::default()
    };
    tweak(&mut cfg);
    let mut reg = ProviderRegistry::new();
    reg.register(Arc::new(mock.clone()));
    let ctx = JobsCtx {
        pool: db.pool.clone(),
        providers: reg,
        storage,
        overrides: Arc::new(overrides),
        hook_secret: SecretString::from("hook-secret"),
        public_base_url: public_base.map(String::from),
        cfg: Arc::new(cfg),
        extra: Arc::new(Default::default()),
    };
    Some(Env {
        db,
        ctx,
        mock,
        user,
        dir,
    })
}

impl Env {
    pub async fn model(&self, name: &str) -> ModelRow {
        query::get_by_name(&self.db.pool, "mock", name)
            .await
            .unwrap()
            .unwrap_or_else(|| panic!("model yok: {name}"))
    }

    pub async fn upload(&self, sample: &str) -> ayzek_storage::Asset {
        let data: Bytes = self.mock.sample_bytes(sample);
        ayzek_storage::ingest_bytes(
            &self.ctx.storage,
            data,
            IngestOptions::upload(sample, self.user),
        )
        .await
        .unwrap()
    }

    pub async fn create(
        &self,
        model: &str,
        raw: Value,
    ) -> Result<CreatedJob, ayzek_core::AppError> {
        let m = self.model(model).await;
        create_generation(
            &self.ctx,
            CreateJob {
                user_id: self.user,
                model_id: m.id,
                raw: raw.as_object().cloned().unwrap_or_default(),
                ..Default::default()
            },
        )
        .await
    }

    pub async fn create_canonical(
        &self,
        model: &str,
        canonical: Value,
    ) -> Result<CreatedJob, ayzek_core::AppError> {
        let m = self.model(model).await;
        create_generation(
            &self.ctx,
            CreateJob {
                user_id: self.user,
                model_id: m.id,
                canonical: canonical.as_object().cloned().unwrap_or_else(Map::new),
                ..Default::default()
            },
        )
        .await
    }

    pub async fn drain(&self) {
        ayzek_jobs::worker::drain(&self.ctx, Duration::from_secs(20))
            .await
            .unwrap();
    }

    pub async fn job(&self, id: Uuid) -> ayzek_jobs::repo::JobRow {
        ayzek_jobs::repo::get(&self.db.pool, id)
            .await
            .unwrap()
            .unwrap()
    }

    pub async fn statuses(&self, id: Uuid) -> Vec<String> {
        ayzek_jobs::repo::events_for_job(&self.db.pool, id)
            .await
            .unwrap()
            .into_iter()
            .filter(|e| e.from_status.as_deref() != Some(e.to_status.as_str()))
            .map(|e| e.to_status)
            .collect()
    }
}

pub fn json_obj(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

pub fn jstr(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

pub fn _unused() -> Value {
    json!({})
}

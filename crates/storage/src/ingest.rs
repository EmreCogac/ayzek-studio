// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use crate::blob::{blob_key, BlobError, BlobStore};
use crate::magic;
use crate::repo::{self, Asset, AssetKind, NewAsset};
use crate::ssrf::{self, FetchError, FetchPolicy};
use async_trait::async_trait;
use ayzek_media::{probe, thumbnail};
use bytes::Bytes;
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum IngestError {
    #[error("dosya çok büyük (sınır {0} bayt)")]
    TooLarge(u64),
    #[error("desteklenmeyen dosya türü (magic bytes)")]
    UnsupportedType,
    #[error("içerik moderasyon tarafından reddedildi: {0}")]
    Blocked(String),
    #[error(transparent)]
    Blob(#[from] BlobError),
    #[error(transparent)]
    Db(#[from] sqlx::Error),
    #[error(transparent)]
    Fetch(#[from] FetchError),
    #[error("medya işlenemedi: {0}")]
    Media(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModerationStatus {
    Skipped,
    Clean,
    Flagged,
    Blocked,
}

impl ModerationStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            ModerationStatus::Skipped => "skipped",
            ModerationStatus::Clean => "clean",
            ModerationStatus::Flagged => "flagged",
            ModerationStatus::Blocked => "blocked",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ModerationOutcome {
    pub status: ModerationStatus,
    pub detail: String,
}

/// Moderasyon kancası (S-A6): Faz 1'de `NoopGate`, Faz 3'te sağlayıcı tabanlı uygulama.
#[async_trait]
pub trait ModerationGate: Send + Sync {
    async fn check(&self, kind: AssetKind, data: &Bytes) -> ModerationOutcome;
}

pub struct NoopGate;

#[async_trait]
impl ModerationGate for NoopGate {
    async fn check(&self, _kind: AssetKind, _data: &Bytes) -> ModerationOutcome {
        ModerationOutcome {
            status: ModerationStatus::Skipped,
            detail: String::new(),
        }
    }
}

#[derive(Clone)]
pub struct StorageCtx {
    pub pool: PgPool,
    pub blobs: BlobStore,
    pub gate: Arc<dyn ModerationGate>,
    pub fetch: FetchPolicy,
    pub max_upload_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct IngestOptions {
    pub name: String,
    /// upload | job_output | edit_render | derived
    pub source: &'static str,
    pub owner_user_id: Option<Uuid>,
    pub source_job_id: Option<Uuid>,
    pub make_thumbnail: bool,
}

impl IngestOptions {
    pub fn upload(name: impl Into<String>, owner: Uuid) -> Self {
        IngestOptions {
            name: name.into(),
            source: "upload",
            owner_user_id: Some(owner),
            source_job_id: None,
            make_thumbnail: true,
        }
    }
    pub fn job_output(name: impl Into<String>, owner: Uuid, job: Uuid) -> Self {
        IngestOptions {
            name: name.into(),
            source: "job_output",
            owner_user_id: Some(owner),
            source_job_id: Some(job),
            make_thumbnail: true,
        }
    }
}

/// Baytları doğrular (magic), blob'a yazar, probe+thumbnail çıkarır, `assets` satırı ekler.
pub async fn ingest_bytes(
    ctx: &StorageCtx,
    data: Bytes,
    opts: IngestOptions,
) -> Result<Asset, IngestError> {
    if data.len() as u64 > ctx.max_upload_bytes {
        return Err(IngestError::TooLarge(ctx.max_upload_bytes));
    }
    let (kind, mime, ext) = magic::detect(&data).ok_or(IngestError::UnsupportedType)?;
    let sha = ayzek_core::sha256_hex(&data);

    // Aynalama idempotency: aynı job'ın aynı içerikli çıktısı zaten varsa yeniden yazma.
    if let Some(job) = opts.source_job_id {
        if opts.source == "job_output" {
            if let Some(existing) = repo::find_job_output_by_sha(&ctx.pool, job, &sha).await? {
                return Ok(existing);
            }
        }
    }

    let outcome = ctx.gate.check(kind, &data).await;
    if outcome.status == ModerationStatus::Blocked && opts.source == "upload" {
        return Err(IngestError::Blocked(outcome.detail));
    }

    ctx.blobs.put(&sha, data.clone()).await?;

    // probe + thumbnail için geçici dosya
    let tmp = tempfile::tempdir().map_err(|e| IngestError::Media(e.to_string()))?;
    let src = tmp.path().join(format!("in.{ext}"));
    tokio::fs::write(&src, &data)
        .await
        .map_err(|e| IngestError::Media(e.to_string()))?;
    let info = probe(&src)
        .await
        .map_err(|e| IngestError::Media(e.to_string()))?;
    if kind == AssetKind::Video && !info.has_video {
        return Err(IngestError::UnsupportedType);
    }

    let mut thumb_id = None;
    if opts.make_thumbnail && matches!(kind, AssetKind::Image | AssetKind::Video) {
        let out = tmp.path().join("thumb.jpg");
        let at = info
            .duration_ms
            .map(|d| (d as f64 / 1000.0 / 3.0).min(5.0))
            .unwrap_or(0.0);
        if thumbnail::thumbnail(&src, &out, at, 480, kind == AssetKind::Video)
            .await
            .is_ok()
        {
            if let Ok(tb) = tokio::fs::read(&out).await {
                let tb = Bytes::from(tb);
                let tsha = ayzek_core::sha256_hex(&tb);
                ctx.blobs.put(&tsha, tb.clone()).await?;
                let t = repo::insert(
                    &ctx.pool,
                    &NewAsset {
                        owner_user_id: opts.owner_user_id,
                        kind: AssetKind::Image,
                        mime: "image/jpeg".into(),
                        name: format!("{}.thumb.jpg", opts.name),
                        size_bytes: tb.len() as i64,
                        duration_ms: None,
                        width: None,
                        height: None,
                        fps: None,
                        has_audio: None,
                        sha256: tsha.clone(),
                        storage_key: blob_key(&tsha),
                        thumbnail_asset_id: None,
                        source: "derived".into(),
                        source_job_id: opts.source_job_id,
                        moderation_status: "skipped".into(),
                    },
                )
                .await?;
                thumb_id = Some(t.id);
            }
        }
    }

    let asset = repo::insert(
        &ctx.pool,
        &NewAsset {
            owner_user_id: opts.owner_user_id,
            kind,
            mime: mime.to_string(),
            name: opts.name,
            size_bytes: data.len() as i64,
            duration_ms: info.duration_ms.map(|d| d as i32),
            width: info.width,
            height: info.height,
            fps: info.fps,
            has_audio: Some(info.has_audio),
            sha256: sha.clone(),
            storage_key: blob_key(&sha),
            thumbnail_asset_id: thumb_id,
            source: opts.source.to_string(),
            source_job_id: opts.source_job_id,
            moderation_status: outcome.status.as_str().to_string(),
        },
    )
    .await?;
    Ok(asset)
}

/// SSRF korumalı URL'den indirip asset olarak kaydeder (aynalama ve "URL'den içe aktar").
pub async fn mirror_url(
    ctx: &StorageCtx,
    url: &str,
    opts: IngestOptions,
) -> Result<Asset, IngestError> {
    let mut policy = ctx.fetch.clone();
    policy.max_bytes = policy.max_bytes.min(ctx.max_upload_bytes);
    let data = ssrf::fetch(url, &policy).await?;
    ingest_bytes(ctx, data, opts).await
}

/// "Kalıcı sil": asset (ve thumbnail) soft-delete; hiçbir canlı referans kalmayan blob'lar fiziksel silinir.
pub async fn purge_asset(ctx: &StorageCtx, id: Uuid) -> Result<(), IngestError> {
    let Some(a) = repo::get_any(&ctx.pool, id).await? else {
        return Ok(());
    };
    let mut ids = vec![a];
    if let Some(t) = ids[0].thumbnail_asset_id {
        if let Some(ta) = repo::get_any(&ctx.pool, t).await? {
            ids.push(ta);
        }
    }
    for a in ids {
        repo::soft_delete(&ctx.pool, a.id).await?;
        if repo::live_refs(&ctx.pool, &a.storage_key).await? == 0 {
            ctx.blobs.delete(&a.storage_key).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blob::StorageConfig;
    use ayzek_core::test_db;
    use secrecy::SecretString;

    async fn ctx(pool: PgPool, dir: &std::path::Path) -> StorageCtx {
        StorageCtx {
            pool,
            blobs: BlobStore::new(
                &StorageConfig::Local {
                    root: dir.to_path_buf(),
                },
                SecretString::from("s"),
            )
            .unwrap(),
            gate: Arc::new(NoopGate),
            fetch: FetchPolicy {
                allow_private: true,
                ..Default::default()
            },
            max_upload_bytes: 50 * 1024 * 1024,
        }
    }

    async fn user(pool: &PgPool) -> Uuid {
        let id = ayzek_core::new_id();
        sqlx::query("INSERT INTO users (id,email,password_hash,role) VALUES ($1,$2,'x','owner')")
            .bind(id)
            .bind(format!("{id}@t.io"))
            .execute(pool)
            .await
            .unwrap();
        id
    }

    #[tokio::test]
    async fn ingest_image_creates_asset_and_thumbnail() {
        let db = test_db!();
        let dir = tempfile::tempdir().unwrap();
        let c = ctx(db.pool.clone(), dir.path()).await;
        let u = user(&db.pool).await;
        let p = dir.path().join("x.png");
        ayzek_media::testgen::gen_image(&p, 128, 96).await.unwrap();
        let data = Bytes::from(std::fs::read(&p).unwrap());
        let a = ingest_bytes(&c, data.clone(), IngestOptions::upload("x.png", u))
            .await
            .unwrap();
        assert_eq!(
            (a.kind.as_str(), a.width, a.height),
            ("image", Some(128), Some(96))
        );
        assert!(a.thumbnail_asset_id.is_some());
        assert!(c.blobs.exists(&a.storage_key).await.unwrap());
        // aynı içerik yeniden yüklenince blob tek kalır, iki asset satırı olur
        let b = ingest_bytes(&c, data, IngestOptions::upload("y.png", u))
            .await
            .unwrap();
        assert_eq!(a.storage_key, b.storage_key);
        assert_ne!(a.id, b.id);
        // kalıcı sil: ilki silinince blob durur (ikincisi referans veriyor), ikincisi silinince gider
        purge_asset(&c, a.id).await.unwrap();
        assert!(c.blobs.exists(&b.storage_key).await.unwrap());
        purge_asset(&c, b.id).await.unwrap();
        assert!(!c.blobs.exists(&b.storage_key).await.unwrap());
    }

    #[tokio::test]
    async fn rejects_non_media_and_oversize() {
        let db = test_db!();
        let dir = tempfile::tempdir().unwrap();
        let mut c = ctx(db.pool.clone(), dir.path()).await;
        let u = user(&db.pool).await;
        let e = ingest_bytes(
            &c,
            Bytes::from_static(b"<script>alert(1)</script>"),
            IngestOptions::upload("x.html", u),
        )
        .await;
        assert!(matches!(e, Err(IngestError::UnsupportedType)));
        c.max_upload_bytes = 10;
        let e = ingest_bytes(
            &c,
            Bytes::from(vec![0u8; 100]),
            IngestOptions::upload("big", u),
        )
        .await;
        assert!(matches!(e, Err(IngestError::TooLarge(10))));
    }

    #[tokio::test]
    async fn job_output_mirroring_is_idempotent() {
        let db = test_db!();
        let dir = tempfile::tempdir().unwrap();
        let c = ctx(db.pool.clone(), dir.path()).await;
        let u = user(&db.pool).await;
        let job = ayzek_core::new_id();
        sqlx::query("INSERT INTO jobs (id,user_id) VALUES ($1,$2)")
            .bind(job)
            .bind(u)
            .execute(&db.pool)
            .await
            .unwrap();
        let p = dir.path().join("v.mp4");
        ayzek_media::testgen::gen_video(&p, 1.0, 160, 90, 25, false)
            .await
            .unwrap();
        let data = Bytes::from(std::fs::read(&p).unwrap());
        let a = ingest_bytes(&c, data.clone(), IngestOptions::job_output("o.mp4", u, job))
            .await
            .unwrap();
        let b = ingest_bytes(&c, data, IngestOptions::job_output("o.mp4", u, job))
            .await
            .unwrap();
        assert_eq!(a.id, b.id);
        assert!(a.duration_ms.unwrap() >= 900);
    }
}

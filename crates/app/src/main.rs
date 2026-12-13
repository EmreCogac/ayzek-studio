// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Tek binary, roller: `--role api|worker|all|migrate|rotate-keys` (ADR-0017).
mod config;
mod legacy_import;

use anyhow::{Context, Result};
use ayzek_api::{ApiConfig, AppState, KeyHook};
use ayzek_core::crypto::MasterKey;
use ayzek_core::provider::ProviderRegistry;
use ayzek_jobs::{JobsConfig, JobsCtx};
use ayzek_provider_muapi::{MuapiConfig, MuapiProvider};
use ayzek_registry::ui::UiOverrides;
use ayzek_registry::Overrides;
use ayzek_storage::ssrf::FetchPolicy;
use ayzek_storage::{BlobStore, NoopGate, StorageConfig, StorageCtx};
use chrono::{DateTime, Utc};
use clap::{Parser, ValueEnum};
use secrecy::SecretString;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

#[derive(Copy, Clone, Debug, ValueEnum, PartialEq, Eq)]
enum Role {
    Api,
    Worker,
    All,
    Migrate,
    RotateKeys,
    /// Eski panel yedeğinden üretim kayıtlarını aktarır (`--legacy-sql`)
    ImportLegacy,
}

#[derive(Parser)]
#[command(
    name = "ayzek-app",
    version,
    about = "ayzek-studio: sağlayıcı-bağımsız AI medya platformu"
)]
struct Cli {
    #[arg(long, env = "AYZEK_ROLE", value_enum, default_value = "all")]
    role: Role,
    /// `import-legacy` rolü için eski panelin pg_dump .sql dosyası
    #[arg(long)]
    legacy_sql: Option<String>,
}

fn init_tracing(format: &str) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "info,sqlx=warn,tower_http=info".into());
    let b = tracing_subscriber::fmt().with_env_filter(filter);
    if format == "json" {
        b.json().init();
    } else {
        b.init();
    }
}

async fn migrate(pool: &PgPool) -> Result<()> {
    sqlx::migrate!("./migrations")
        .run(pool)
        .await
        .context("migration başarısız")?;
    tracing::info!("migration'lar uygulandı");
    Ok(())
}

async fn rotate_keys(pool: &PgPool, cfg: &config::RawConfig) -> Result<()> {
    anyhow::ensure!(
        !cfg.app_master_key_new.is_empty(),
        "APP_MASTER_KEY_NEW tanımlı değil"
    );
    let old = MasterKey::from_base64(&cfg.app_master_key)?;
    let new = MasterKey::from_base64(&cfg.app_master_key_new)?;
    let rows: Vec<(String, Vec<u8>, Vec<u8>)> =
        sqlx::query_as("SELECT provider_id, ciphertext, nonce FROM provider_credentials")
            .fetch_all(pool)
            .await?;
    let mut tx = pool.begin().await?;
    for (pid, ct, nonce) in &rows {
        let plain = old
            .decrypt(ct, nonce, pid.as_bytes())
            .map_err(|e| anyhow::anyhow!("{pid}: {e}"))?;
        let (nct, nn) = new.encrypt(&plain, pid.as_bytes());
        sqlx::query("UPDATE provider_credentials SET ciphertext=$2, nonce=$3, key_version = key_version + 1, updated_at = now() WHERE provider_id=$1").bind(pid).bind(nct).bind(nn).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    tracing::info!(
        count = rows.len(),
        "anahtarlar yeni ana anahtarla yeniden şifrelendi; APP_MASTER_KEY'i güncelleyin"
    );
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("SIGTERM");
        tokio::select! { _ = ctrl_c => {}, _ = term.recv() => {} }
    }
    #[cfg(not(unix))]
    ctrl_c.await;
}

/// DB'deki sağlayıcı anahtarlarını sağlayıcı örneklerine uygular; yalnızca değişenleri günceller.
/// Silinen anahtar için env anahtarına (varsa) geri döner.
async fn sync_keys(
    pool: &sqlx::PgPool,
    master: &MasterKey,
    hooks: &HashMap<String, KeyHook>,
    seen: &mut HashMap<String, DateTime<Utc>>,
    env_muapi: &str,
    sync_on_change: bool,
) -> Result<()> {
    let rows: Vec<(String, Vec<u8>, Vec<u8>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT provider_id, ciphertext, nonce, updated_at FROM provider_credentials WHERE status = 'active'",
    )
    .fetch_all(pool)
    .await?;
    let mut present = std::collections::HashSet::new();
    for (pid, ct, nonce, updated) in rows {
        present.insert(pid.clone());
        if seen.get(&pid) == Some(&updated) {
            continue;
        }
        match master.decrypt(&ct, &nonce, pid.as_bytes()) {
            Ok(p) => {
                if let Some(h) = hooks.get(&pid) {
                    h(Some(SecretString::from(
                        String::from_utf8_lossy(&p).to_string(),
                    )));
                    tracing::info!(provider = %pid, "sağlayıcı anahtarı DB'den yüklendi");
                }
                // Panelden yeni anahtar girildiğinde ilk katalog senkronu hemen başlasın: api'nin
                // eklediği görev, anahtar bu sürece ulaşmadan koşup atlanmış olabilir.
                if sync_on_change {
                    let _ = ayzek_jobs::queue::enqueue(
                        pool,
                        ayzek_jobs::queue::NewTask::now("sync_catalog", None)
                            .payload(
                                serde_json::json!({"provider": pid, "force": false, "once": true}),
                            )
                            .dedupe(format!("sync_now:{pid}")),
                    )
                    .await;
                }
                seen.insert(pid, updated);
            }
            Err(e) => {
                tracing::error!(provider = %pid, error = %e, "sağlayıcı anahtarı çözülemedi (APP_MASTER_KEY değişmiş olabilir)");
                seen.insert(pid, updated);
            }
        }
    }
    let removed: Vec<String> = seen
        .keys()
        .filter(|k| !present.contains(*k))
        .cloned()
        .collect();
    for pid in removed {
        seen.remove(&pid);
        if let Some(h) = hooks.get(&pid) {
            let env = (pid == "muapi" && !env_muapi.is_empty())
                .then(|| SecretString::from(env_muapi.to_string()));
            h(env);
            tracing::info!(provider = %pid, "sağlayıcı anahtarı silindi");
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let cfg = config::load()?;
    init_tracing(&cfg.log_format);
    let pool = PgPoolOptions::new()
        .max_connections(20)
        .acquire_timeout(Duration::from_secs(10))
        .connect(&cfg.database_url)
        .await
        .context("veritabanına bağlanılamadı")?;

    match cli.role {
        Role::Migrate => return migrate(&pool).await,
        Role::RotateKeys => return rotate_keys(&pool, &cfg).await,
        Role::ImportLegacy => {
            let f = cli.legacy_sql.context("--legacy-sql <dosya.sql> gerekli")?;
            return legacy_import::run(&pool, &f).await;
        }
        Role::All => migrate(&pool).await?,
        Role::Api | Role::Worker => {}
    }

    let master = MasterKey::from_base64(&cfg.app_master_key)?;
    let metrics = metrics_exporter_prometheus::PrometheusBuilder::new()
        .install_recorder()
        .ok();

    // ── sağlayıcılar ──
    let mut registry = ProviderRegistry::new();
    let mut mock_host: Option<String> = None;
    let mut hooks: HashMap<String, KeyHook> = HashMap::new();
    let env_key =
        (!cfg.muapi_api_key.is_empty()).then(|| SecretString::from(cfg.muapi_api_key.clone()));
    let muapi = MuapiProvider::new(
        MuapiConfig {
            origin: cfg.muapi_origin.clone(),
            ..Default::default()
        },
        env_key,
    );
    let m2 = muapi.clone();
    hooks.insert("muapi".into(), Arc::new(move |k| m2.set_api_key(k)));
    registry.register(Arc::new(muapi));
    if cfg.enable_mock_provider {
        tracing::warn!(
            "ENABLE_MOCK_PROVIDER açık: sahte sağlayıcı kayıtlı (yalnızca demo/geliştirme)"
        );
        let mock = ayzek_provider_mock::MockProvider::start("mock").await;
        mock_host = Some(mock.host_port());
        registry.register(Arc::new(mock));
    }
    for id in registry.ids() {
        sqlx::query(
            "INSERT INTO providers (id, display_name) VALUES ($1,$1) ON CONFLICT DO NOTHING",
        )
        .bind(&id)
        .execute(&pool)
        .await?;
    }
    // DB'de saklı (admin panelden girilmiş) anahtarlar env'in önüne geçer. api ve worker ayrı
    // süreçlerdir: panelden girilen anahtarın worker'a ulaşması için DB periyodik izlenir.
    let hooks = Arc::new(hooks);
    let mut key_seen: HashMap<String, DateTime<Utc>> = HashMap::new();
    sync_keys(
        &pool,
        &master,
        &hooks,
        &mut key_seen,
        &cfg.muapi_api_key,
        false,
    )
    .await?;
    {
        let (pool, master, hooks, env_muapi) = (
            pool.clone(),
            master.clone(),
            hooks.clone(),
            cfg.muapi_api_key.clone(),
        );
        tokio::spawn(async move {
            let mut seen = key_seen;
            loop {
                tokio::time::sleep(Duration::from_secs(10)).await;
                if let Err(e) = sync_keys(&pool, &master, &hooks, &mut seen, &env_muapi, true).await
                {
                    tracing::warn!(error = %e, "sağlayıcı anahtarları yeniden okunamadı");
                }
            }
        });
    }

    // ── yapılandırma dosyaları ──
    let cfg_dir = std::path::PathBuf::from(&cfg.config_dir);
    let overrides =
        Overrides::load_dir(&cfg_dir.join("model-overrides")).map_err(|e| anyhow::anyhow!(e))?;
    let ui =
        UiOverrides::load_dir(&cfg_dir.join("ui-overrides")).map_err(|e| anyhow::anyhow!(e))?;
    tracing::info!(model_overrides = overrides.len(), "yapılandırma yüklendi");

    // ── depolama ──
    let sign_secret = SecretString::from(format!("{}:assets", cfg.hook_secret));
    let storage_cfg = if cfg.storage_backend == "s3" {
        StorageConfig::S3 {
            endpoint: (!cfg.s3_endpoint.is_empty()).then(|| cfg.s3_endpoint.clone()),
            bucket: cfg.s3_bucket.clone(),
            region: cfg.s3_region.clone(),
            access_key: cfg.s3_access_key.clone(),
            secret_key: SecretString::from(cfg.s3_secret_key.clone()),
            allow_http: cfg.s3_allow_http,
        }
    } else {
        StorageConfig::Local {
            root: std::path::Path::new(&cfg.data_dir).join("blobs"),
        }
    };
    let storage = StorageCtx {
        pool: pool.clone(),
        blobs: BlobStore::new(&storage_cfg, sign_secret).context("depolama başlatılamadı")?,
        gate: Arc::new(NoopGate),
        // sahte sağlayıcının yerel medya sunucusu dışında özel ağ/loopback yasak (SSRF)
        fetch: FetchPolicy {
            allow_hosts: mock_host.into_iter().collect(),
            ..FetchPolicy::default()
        },
        max_upload_bytes: (cfg.max_upload_mb as u64) * 1024 * 1024,
    };

    let jobs_cfg = JobsConfig {
        concurrency: cfg.worker_concurrency,
        render_concurrency: cfg.render_concurrency,
        ..Default::default()
    };
    let jobs = JobsCtx {
        pool: pool.clone(),
        providers: registry,
        storage,
        overrides: Arc::new(overrides),
        hook_secret: config::RawConfig::secret(&cfg.hook_secret),
        public_base_url: cfg.public_base_url(),
        cfg: Arc::new(jobs_cfg),
        extra: Arc::new(Default::default()),
    };
    if jobs.public_base_url.is_none() {
        tracing::info!(
            "PUBLIC_BASE_URL boş: webhook gönderilmeyecek, sistem yalnızca poller ile çalışır"
        );
    }

    let (stop_tx, stop_rx) = watch::channel(false);
    let mut handles = Vec::new();

    if matches!(cli.role, Role::Worker | Role::All) {
        let id = format!("worker-{}", uuid::Uuid::new_v4().simple());
        handles.push(tokio::spawn(ayzek_jobs::worker::run_worker(
            jobs.clone(),
            id,
            stop_rx.clone(),
        )));
    }
    if matches!(cli.role, Role::Api | Role::All) {
        let api_cfg = ApiConfig {
            jwt_secret: config::RawConfig::secret(&cfg.jwt_secret),
            access_ttl: Duration::from_secs(900),
            refresh_ttl: Duration::from_secs(86_400 * 14),
            cookie_secure: cfg.cookie_secure,
            max_upload_bytes: cfg.max_upload_mb * 1024 * 1024,
            cors_origins: cfg.cors(),
            signed_url_ttl: Duration::from_secs(900),
            use_presigned_urls: cfg.s3_presign && cfg.storage_backend == "s3",
            metrics_token: (!cfg.metrics_token.is_empty())
                .then(|| SecretString::from(cfg.metrics_token.clone())),
            env_keys: [("muapi".to_string(), !cfg.muapi_api_key.is_empty())].into(),
        };
        let state = AppState {
            pool: pool.clone(),
            jobs: jobs.clone(),
            cfg: Arc::new(api_cfg),
            master_key: master,
            ui: Arc::new(ui),
            key_hooks: hooks.clone(),
            limiter: Arc::new(Default::default()),
            tickets: Arc::new(Default::default()),
            hub: ayzek_api::hub::EventHub::start(pool.clone()),
            metrics,
            web_dir: cfg.web_dir(),
        };
        let listener = tokio::net::TcpListener::bind(&cfg.bind)
            .await
            .with_context(|| format!("{} dinlenemedi", cfg.bind))?;
        tracing::info!(bind = %cfg.bind, web = state.web_dir.is_some(), "API dinleniyor");
        let app = ayzek_api::router(state);
        let mut stop = stop_rx.clone();
        handles.push(tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = stop.changed().await;
                })
                .await;
        }));
    }

    shutdown_signal().await;
    tracing::info!("kapanıyor…");
    let _ = stop_tx.send(true);
    for h in handles {
        let _ = tokio::time::timeout(Duration::from_secs(35), h).await;
    }
    Ok(())
}

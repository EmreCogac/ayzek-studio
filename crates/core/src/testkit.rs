// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Test yardımcıları: her test için geçici Postgres veritabanı (ADR-0019).
//! `TEST_DATABASE_URL` yoksa testler atlanır.
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{ConnectOptions, PgPool};
use std::str::FromStr;

pub struct TestDb {
    pub pool: PgPool,
    admin_url: String,
    name: String,
}

impl TestDb {
    /// `None`: `TEST_DATABASE_URL` tanımlı değil (test atlanmalı).
    pub async fn new() -> Option<TestDb> {
        let admin_url = match std::env::var("TEST_DATABASE_URL") {
            Ok(u) if !u.is_empty() => u,
            _ => {
                eprintln!("TEST_DATABASE_URL tanımlı değil — DB testi atlandı");
                return None;
            }
        };
        let name = format!("t_{}", uuid::Uuid::new_v4().simple());
        let opts = PgConnectOptions::from_str(&admin_url).expect("geçersiz TEST_DATABASE_URL");
        let mut admin = opts.clone().connect().await.expect("admin bağlantısı");
        sqlx::query(&format!("CREATE DATABASE {name}"))
            .execute(&mut admin)
            .await
            .expect("create db");
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .connect_with(opts.database(&name))
            .await
            .expect("test db bağlantısı");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/migrations");
        let migrator = sqlx::migrate::Migrator::new(dir).await.expect("migrator");
        migrator.run(&pool).await.expect("migrations");
        Some(TestDb {
            pool,
            admin_url,
            name,
        })
    }
}

impl Drop for TestDb {
    fn drop(&mut self) {
        let url = self.admin_url.clone();
        let name = self.name.clone();
        let pool = self.pool.clone();
        let _ = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            if let Ok(rt) = rt {
                rt.block_on(async move {
                    let _ =
                        tokio::time::timeout(std::time::Duration::from_secs(2), pool.close()).await;
                    if let Ok(opts) = PgConnectOptions::from_str(&url) {
                        if let Ok(mut c) = opts.connect().await {
                            let _ = sqlx::query(&format!(
                                "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
                            ))
                            .execute(&mut c)
                            .await;
                        }
                    }
                });
            }
        })
        .join();
    }
}

/// Test başında: DB yoksa erken dön.
#[macro_export]
macro_rules! test_db {
    () => {
        match $crate::testkit::TestDb::new().await {
            Some(db) => db,
            None => return,
        }
    };
}

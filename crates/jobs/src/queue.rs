// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Postgres kuyruğu (ADR-0004): `FOR UPDATE SKIP LOCKED`, lease, dedupe.
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgExecutor, PgPool};
use std::time::Duration;
use uuid::Uuid;

#[derive(Debug, Clone, FromRow)]
pub struct Task {
    pub id: Uuid,
    pub kind: String,
    pub job_id: Option<Uuid>,
    pub payload: Value,
    pub run_at: DateTime<Utc>,
    pub state: String,
    pub attempts: i32,
    pub max_attempts: i32,
    pub locked_by: Option<String>,
    pub dedupe_key: Option<String>,
}

pub struct NewTask<'a> {
    pub kind: &'a str,
    pub job_id: Option<Uuid>,
    pub payload: Value,
    pub run_at: DateTime<Utc>,
    pub dedupe_key: Option<String>,
    pub max_attempts: i32,
}

impl<'a> NewTask<'a> {
    pub fn now(kind: &'a str, job_id: Option<Uuid>) -> Self {
        NewTask {
            kind,
            job_id,
            payload: serde_json::json!({}),
            run_at: Utc::now(),
            dedupe_key: job_id.map(|j| format!("{kind}:{j}")),
            max_attempts: 5,
        }
    }
    pub fn at(mut self, run_at: DateTime<Utc>) -> Self {
        self.run_at = run_at;
        self
    }
    pub fn payload(mut self, p: Value) -> Self {
        self.payload = p;
        self
    }
    pub fn dedupe(mut self, k: impl Into<String>) -> Self {
        self.dedupe_key = Some(k.into());
        self
    }
    pub fn no_dedupe(mut self) -> Self {
        self.dedupe_key = None;
        self
    }
}

/// Görev ekler. Aynı `dedupe_key` ile bekleyen/çalışan görev varsa eklenmez (`None` döner).
pub async fn enqueue<'e>(
    ex: impl PgExecutor<'e>,
    t: NewTask<'_>,
) -> Result<Option<Uuid>, sqlx::Error> {
    let id = ayzek_core::new_id();
    let r = sqlx::query(
        "INSERT INTO tasks (id, kind, job_id, payload, run_at, dedupe_key, max_attempts) VALUES ($1,$2,$3,$4,$5,$6,$7)
         ON CONFLICT (dedupe_key) WHERE dedupe_key IS NOT NULL AND state IN ('ready','running') DO NOTHING",
    )
    .bind(id)
    .bind(t.kind)
    .bind(t.job_id)
    .bind(t.payload)
    .bind(t.run_at)
    .bind(t.dedupe_key)
    .bind(t.max_attempts)
    .execute(ex)
    .await?;
    Ok(if r.rows_affected() > 0 {
        Some(id)
    } else {
        None
    })
}

/// Bekleyen görevin zamanını öne çeker (webhook ipucu); yoksa yeni görev ekler.
pub async fn expedite_or_enqueue(
    pool: &PgPool,
    kind: &str,
    job_id: Uuid,
) -> Result<(), sqlx::Error> {
    let key = format!("{kind}:{job_id}");
    let r = sqlx::query("UPDATE tasks SET run_at = now(), updated_at = now() WHERE dedupe_key = $1 AND state = 'ready' AND run_at > now()").bind(&key).execute(pool).await?;
    if r.rows_affected() == 0 {
        enqueue(pool, NewTask::now(kind, Some(job_id))).await?;
    }
    Ok(())
}

/// Hazır bir görevi kilitler. `kinds` boşsa hepsi.
pub async fn claim(
    pool: &PgPool,
    worker: &str,
    kinds: &[String],
    lease: Duration,
) -> Result<Option<Task>, sqlx::Error> {
    sqlx::query_as::<_, Task>(
        "UPDATE tasks SET state='running', locked_by=$1, locked_until = now() + make_interval(secs => $2), attempts = attempts + 1, updated_at = now()
         WHERE id = (SELECT id FROM tasks WHERE state='ready' AND run_at <= now() AND (cardinality($3::text[]) = 0 OR kind = ANY($3)) ORDER BY run_at, created_at FOR UPDATE SKIP LOCKED LIMIT 1)
         RETURNING id, kind, job_id, payload, run_at, state, attempts, max_attempts, locked_by, dedupe_key",
    )
    .bind(worker)
    .bind(lease.as_secs_f64())
    .bind(kinds)
    .fetch_optional(pool)
    .await
}

pub async fn complete(pool: &PgPool, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE tasks SET state='done', locked_by=NULL, locked_until=NULL, updated_at=now() WHERE id=$1").bind(id).execute(pool).await?;
    Ok(())
}

/// Aynı görevi (yeni payload ile) ileri bir zamana yeniden planlar; deneme sayacı sıfırlanır (poll döngüsü).
pub async fn reschedule(
    pool: &PgPool,
    id: Uuid,
    run_at: DateTime<Utc>,
    payload: Option<Value>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE tasks SET state='ready', run_at=$2, payload=COALESCE($3,payload), attempts=0, locked_by=NULL, locked_until=NULL, updated_at=now() WHERE id=$1").bind(id).bind(run_at).bind(payload).execute(pool).await?;
    Ok(())
}

/// Hata: deneme hakkı varsa üstel backoff ile tekrar, yoksa `dead`.
pub async fn fail(pool: &PgPool, t: &Task, err: &str) -> Result<bool, sqlx::Error> {
    if t.attempts >= t.max_attempts {
        sqlx::query("UPDATE tasks SET state='dead', last_error=$2, locked_by=NULL, locked_until=NULL, updated_at=now() WHERE id=$1").bind(t.id).bind(err).execute(pool).await?;
        return Ok(true);
    }
    let backoff = 2f64.powi(t.attempts.clamp(0, 10)) * 2.0;
    sqlx::query("UPDATE tasks SET state='ready', last_error=$2, run_at = now() + make_interval(secs => $3), locked_by=NULL, locked_until=NULL, updated_at=now() WHERE id=$1").bind(t.id).bind(err).bind(backoff).execute(pool).await?;
    Ok(false)
}

/// Lease'i dolmuş (worker çökmüş) görevleri geri alır.
pub async fn reap(pool: &PgPool) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query("UPDATE tasks SET state='ready', locked_by=NULL, locked_until=NULL, updated_at=now() WHERE state='running' AND locked_until < now()").execute(pool).await?.rows_affected())
}

/// Uzun görevler için lease uzatır.
pub async fn heartbeat(pool: &PgPool, id: Uuid, lease: Duration) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE tasks SET locked_until = now() + make_interval(secs => $2) WHERE id=$1 AND state='running'").bind(id).bind(lease.as_secs_f64()).execute(pool).await?;
    Ok(())
}

/// Bir job'un bekleyen görevlerini kapatır (iptal).
pub async fn cancel_for_job(pool: &PgPool, job_id: Uuid) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query(
        "UPDATE tasks SET state='done', updated_at=now() WHERE job_id=$1 AND state='ready'",
    )
    .bind(job_id)
    .execute(pool)
    .await?
    .rows_affected())
}

pub async fn pending_count(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM tasks WHERE state IN ('ready','running')")
        .fetch_one(pool)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use ayzek_core::test_db;

    #[tokio::test]
    async fn dedupe_claim_and_skip_locked() {
        let db = test_db!();
        let p = &db.pool;
        assert!(enqueue(p, NewTask::now("poll", None).dedupe("poll:a"))
            .await
            .unwrap()
            .is_some());
        assert!(
            enqueue(p, NewTask::now("poll", None).dedupe("poll:a"))
                .await
                .unwrap()
                .is_none(),
            "aynı dedupe_key tek görev"
        );
        enqueue(p, NewTask::now("poll", None).dedupe("poll:b"))
            .await
            .unwrap();
        // iki "worker" eşzamanlı alır: farklı görevler gelmeli
        let (a, b) = tokio::join!(
            claim(p, "w1", &[], Duration::from_secs(60)),
            claim(p, "w2", &[], Duration::from_secs(60))
        );
        let (a, b) = (a.unwrap().unwrap(), b.unwrap().unwrap());
        assert_ne!(a.id, b.id);
        assert!(claim(p, "w3", &[], Duration::from_secs(60))
            .await
            .unwrap()
            .is_none());
        complete(p, a.id).await.unwrap();
        // tamamlanan görevin anahtarı yeniden kullanılabilir
        assert!(enqueue(p, NewTask::now("poll", None).dedupe("poll:a"))
            .await
            .unwrap()
            .is_some());
    }

    #[tokio::test]
    async fn future_tasks_wait_and_expedite_pulls_forward() {
        let db = test_db!();
        let p = &db.pool;
        let user = ayzek_core::new_id();
        sqlx::query(
            "INSERT INTO users (id,email,password_hash,role) VALUES ($1,'a@b.c','x','owner')",
        )
        .bind(user)
        .execute(p)
        .await
        .unwrap();
        let job = ayzek_core::new_id();
        sqlx::query("INSERT INTO jobs (id,user_id) VALUES ($1,$2)")
            .bind(job)
            .bind(user)
            .execute(p)
            .await
            .unwrap();
        enqueue(
            p,
            NewTask::now("poll", Some(job)).at(Utc::now() + chrono::Duration::seconds(300)),
        )
        .await
        .unwrap();
        assert!(claim(p, "w", &[], Duration::from_secs(60))
            .await
            .unwrap()
            .is_none());
        expedite_or_enqueue(p, "poll", job).await.unwrap();
        assert!(claim(p, "w", &[], Duration::from_secs(60))
            .await
            .unwrap()
            .is_some());
        assert_eq!(
            pending_count(p).await.unwrap(),
            1,
            "çalışan görev saymalı, kopya eklenmemeli"
        );
    }

    #[tokio::test]
    async fn expired_lease_is_reaped_and_failures_back_off_then_die() {
        let db = test_db!();
        let p = &db.pool;
        enqueue(p, NewTask::now("x", None).no_dedupe())
            .await
            .unwrap();
        let t = claim(p, "crashed", &[], Duration::from_millis(1))
            .await
            .unwrap()
            .unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(reap(p).await.unwrap(), 1);
        let t2 = claim(p, "w", &[], Duration::from_secs(60))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(t2.id, t.id);
        assert_eq!(t2.attempts, 2);
        // hata → tekrar planlanır (gelecekte), max'a ulaşınca dead
        assert!(!fail(p, &t2, "boom").await.unwrap());
        assert!(
            claim(p, "w", &[], Duration::from_secs(60))
                .await
                .unwrap()
                .is_none(),
            "backoff'ta bekliyor"
        );
        let mut dead = t2.clone();
        dead.attempts = dead.max_attempts;
        assert!(fail(p, &dead, "boom").await.unwrap());
        let st: String = sqlx::query_scalar("SELECT state FROM tasks WHERE id=$1")
            .bind(t.id)
            .fetch_one(p)
            .await
            .unwrap();
        assert_eq!(st, "dead");
    }

    #[tokio::test]
    async fn kind_filter_works() {
        let db = test_db!();
        let p = &db.pool;
        enqueue(p, NewTask::now("render", None).no_dedupe())
            .await
            .unwrap();
        assert!(
            claim(p, "w", &["poll".to_string()], Duration::from_secs(60))
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            claim(p, "w", &["render".to_string()], Duration::from_secs(60))
                .await
                .unwrap()
                .is_some()
        );
    }
}

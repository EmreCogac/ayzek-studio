// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use ayzek_core::Usd;
use chrono::{DateTime, Datelike, Duration, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetScope {
    Global,
    User,
    Provider,
    Model,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetPeriod {
    Daily,
    Weekly,
    Monthly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetMode {
    Warn,
    Block,
    Approve,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Budget {
    pub id: Uuid,
    pub scope: String,
    pub scope_key: String,
    pub period: String,
    pub limit_usd_micro: i64,
    pub mode: String,
    pub active: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewBudget {
    pub scope: BudgetScope,
    #[serde(default)]
    pub scope_key: String,
    pub period: BudgetPeriod,
    pub limit_usd_micro: i64,
    pub mode: BudgetMode,
}

fn s(v: &impl Serialize) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|x| x.as_str().map(String::from))
        .unwrap_or_default()
}

pub async fn create(pool: &PgPool, b: &NewBudget) -> Result<Budget, sqlx::Error> {
    sqlx::query_as::<_, Budget>("INSERT INTO budgets (id, scope, scope_key, period, limit_usd_micro, mode) VALUES ($1,$2,$3,$4,$5,$6) RETURNING id, scope, scope_key, period, limit_usd_micro, mode, active")
        .bind(ayzek_core::new_id())
        .bind(s(&b.scope))
        .bind(&b.scope_key)
        .bind(s(&b.period))
        .bind(b.limit_usd_micro)
        .bind(s(&b.mode))
        .fetch_one(pool)
        .await
}

pub async fn list(pool: &PgPool) -> Result<Vec<Budget>, sqlx::Error> {
    sqlx::query_as::<_, Budget>("SELECT id, scope, scope_key, period, limit_usd_micro, mode, active FROM budgets ORDER BY created_at").fetch_all(pool).await
}

pub async fn set_active(pool: &PgPool, id: Uuid, active: bool) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query("UPDATE budgets SET active = $2 WHERE id = $1")
        .bind(id)
        .bind(active)
        .execute(pool)
        .await?
        .rows_affected()
        > 0)
}

pub async fn delete(pool: &PgPool, id: Uuid) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query("DELETE FROM budgets WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?
        .rows_affected()
        > 0)
}

/// Dönem başlangıcı (UTC): günlük = gün başı, haftalık = Pazartesi, aylık = ayın 1'i.
pub fn period_start(period: &str, now: DateTime<Utc>) -> DateTime<Utc> {
    let day = Utc
        .with_ymd_and_hms(now.year(), now.month(), now.day(), 0, 0, 0)
        .unwrap();
    match period {
        "weekly" => day - Duration::days(now.weekday().num_days_from_monday() as i64),
        "monthly" => Utc
            .with_ymd_and_hms(now.year(), now.month(), 1, 0, 0, 0)
            .unwrap(),
        _ => day,
    }
}

#[derive(Debug, Clone)]
pub struct BudgetInput {
    pub user_id: Uuid,
    pub provider_id: String,
    pub model_name: String,
    pub estimate: Usd,
    pub now: DateTime<Utc>,
    /// Org onay eşiği (mikro-USD).
    pub approval_threshold: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BudgetDecision {
    Allow { warnings: Vec<String> },
    Block { reason: String },
    NeedsApproval { reason: String },
}

async fn spent(
    pool: &PgPool,
    since: DateTime<Utc>,
    user: Option<Uuid>,
    provider: Option<&str>,
    model: Option<&str>,
) -> Result<Usd, sqlx::Error> {
    let v: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount_usd_micro),0)::bigint FROM cost_records
         WHERE kind IN ('actual','adjustment') AND at >= $1 AND ($2::uuid IS NULL OR user_id = $2) AND ($3::text IS NULL OR provider_id = $3) AND ($4::text IS NULL OR model_name = $4)",
    )
    .bind(since)
    .bind(user)
    .bind(provider)
    .bind(model)
    .fetch_one(pool)
    .await?;
    Ok(Usd(v))
}

/// Henüz gerçek maliyeti oluşmamış (devam eden/onay bekleyen) kök job tahminleri.
async fn pending(
    pool: &PgPool,
    since: DateTime<Utc>,
    user: Option<Uuid>,
    provider: Option<&str>,
    model: Option<&str>,
) -> Result<Usd, sqlx::Error> {
    let v: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(cost_estimate_usd_micro),0)::bigint FROM jobs
         WHERE deleted_at IS NULL AND status NOT IN ('completed','failed','cancelled') AND cost_actual_usd_micro IS NULL AND cost_estimate_usd_micro IS NOT NULL
           AND approval_state <> 'rejected' AND (billing_job_id IS NULL OR billing_job_id = id) AND created_at >= $1
           AND ($2::uuid IS NULL OR user_id = $2) AND ($3::text IS NULL OR provider_id = $3) AND ($4::text IS NULL OR model_name = $4)",
    )
    .bind(since)
    .bind(user)
    .bind(provider)
    .bind(model)
    .fetch_one(pool)
    .await?;
    Ok(Usd(v))
}

/// Yeni job için bütçe + onay eşiği kararı. En kısıtlayıcı karar kazanır: Block > NeedsApproval > Allow(warn).
/// Çağıran, org için `pg_advisory_xact_lock` altında çağırmalıdır (yarış koşulu; ADR-0007).
pub async fn evaluate(pool: &PgPool, inp: &BudgetInput) -> Result<BudgetDecision, sqlx::Error> {
    let mut warnings = Vec::new();
    let mut approval: Option<String> = None;
    if let Some(th) = inp.approval_threshold {
        if inp.estimate.micro() >= th {
            approval = Some(format!(
                "tahmini maliyet {} onay eşiğini ({}) aşıyor",
                inp.estimate,
                Usd(th)
            ));
        }
    }
    for b in list(pool).await?.into_iter().filter(|b| b.active) {
        let (user, provider, model) = match b.scope.as_str() {
            "global" => (None, None, None),
            "user" if b.scope_key == inp.user_id.to_string() => (Some(inp.user_id), None, None),
            "provider" if b.scope_key == inp.provider_id => {
                (None, Some(inp.provider_id.as_str()), None)
            }
            "model" if b.scope_key == inp.model_name => (None, None, Some(inp.model_name.as_str())),
            _ => continue,
        };
        let since = period_start(&b.period, inp.now);
        let used = spent(pool, since, user, provider, model).await?
            + pending(pool, since, user, provider, model).await?;
        let after = used + inp.estimate;
        if after.micro() > b.limit_usd_micro {
            let msg = format!(
                "{} {} bütçesi aşılıyor: {} + {} > {}",
                b.scope,
                b.period,
                used,
                inp.estimate,
                Usd(b.limit_usd_micro)
            );
            match b.mode.as_str() {
                "block" => return Ok(BudgetDecision::Block { reason: msg }),
                "approve" => {
                    approval = Some(approval.map(|a| format!("{a}; {msg}")).unwrap_or(msg))
                }
                _ => warnings.push(msg),
            }
        } else if b.limit_usd_micro > 0 && after.micro() * 10 >= b.limit_usd_micro * 8 {
            warnings.push(format!(
                "{} {} bütçesinin %80'i aşıldı ({} / {})",
                b.scope,
                b.period,
                after,
                Usd(b.limit_usd_micro)
            ));
        }
    }
    Ok(match approval {
        Some(reason) => BudgetDecision::NeedsApproval { reason },
        None => BudgetDecision::Allow { warnings },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn period_boundaries() {
        let wed = Utc.with_ymd_and_hms(2026, 12, 2, 15, 30, 0).unwrap(); // Çarşamba
        assert_eq!(
            period_start("daily", wed),
            Utc.with_ymd_and_hms(2026, 12, 2, 0, 0, 0).unwrap()
        );
        assert_eq!(
            period_start("weekly", wed),
            Utc.with_ymd_and_hms(2026, 11, 30, 0, 0, 0).unwrap()
        );
        assert_eq!(
            period_start("monthly", wed),
            Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap()
        );
    }
}

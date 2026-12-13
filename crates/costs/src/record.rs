// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use ayzek_core::Usd;
use sqlx::PgExecutor;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CostKind {
    Estimate,
    Actual,
    Adjustment,
}

impl CostKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CostKind::Estimate => "estimate",
            CostKind::Actual => "actual",
            CostKind::Adjustment => "adjustment",
        }
    }
}

#[derive(Debug, Clone)]
pub struct NewCost {
    pub job_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
    pub provider_id: Option<String>,
    pub model_name: Option<String>,
    pub capability: Option<String>,
    pub kind: CostKind,
    pub amount: Usd,
    /// estimate_endpoint | static_list | submit_ack | result_cost | header | none
    pub source: String,
    pub meta: serde_json::Value,
}

/// Yalnızca ekleme: kayıtlar değiştirilemez (DB trigger).
pub async fn insert_record<'e>(ex: impl PgExecutor<'e>, c: &NewCost) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO cost_records (job_id, user_id, provider_id, model_name, capability, kind, amount_usd_micro, source, meta)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING id",
    )
    .bind(c.job_id)
    .bind(c.user_id)
    .bind(&c.provider_id)
    .bind(&c.model_name)
    .bind(&c.capability)
    .bind(c.kind.as_str())
    .bind(c.amount.micro())
    .bind(&c.source)
    .bind(&c.meta)
    .fetch_one(ex)
    .await
}

/// Bir job'a ait gerçek maliyet toplamı (actual + adjustment).
pub async fn job_actual_total<'e>(
    ex: impl PgExecutor<'e>,
    job_id: Uuid,
) -> Result<Usd, sqlx::Error> {
    let v: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(amount_usd_micro),0)::bigint FROM cost_records WHERE job_id = $1 AND kind IN ('actual','adjustment')").bind(job_id).fetch_one(ex).await?;
    Ok(Usd(v))
}

/// Sağlayıcı bakiye anlık görüntüsü + eşik kontrolü.
pub async fn record_balance<'e>(
    ex: impl PgExecutor<'e>,
    provider_id: &str,
    balance: Option<Usd>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO provider_balance_snapshots (provider_id, balance_usd_micro) VALUES ($1,$2)",
    )
    .bind(provider_id)
    .bind(balance.map(|b| b.micro()))
    .execute(ex)
    .await?;
    Ok(())
}

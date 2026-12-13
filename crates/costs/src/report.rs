// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupBy {
    Day,
    Provider,
    Model,
    User,
    Capability,
}

impl GroupBy {
    fn expr(self) -> &'static str {
        match self {
            GroupBy::Day => "to_char(date_trunc('day', at AT TIME ZONE 'UTC'), 'YYYY-MM-DD')",
            GroupBy::Provider => "COALESCE(provider_id, '-')",
            GroupBy::Model => "COALESCE(model_name, '-')",
            GroupBy::User => "COALESCE(user_id::text, '-')",
            GroupBy::Capability => "COALESCE(capability, '-')",
        }
    }
}

#[derive(Debug, Clone, FromRow, Serialize, PartialEq)]
pub struct ReportRow {
    pub key: String,
    /// Gerçek (actual + adjustment) maliyet.
    pub actual_usd_micro: i64,
    /// Yalnızca tahmin kayıtları (bilgi amaçlı; gerçekle toplanmaz).
    pub estimate_usd_micro: i64,
    pub jobs: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ReportFilter {
    pub user_id: Option<uuid::Uuid>,
    pub provider_id: Option<String>,
    pub model_name: Option<String>,
}

pub async fn summary(
    pool: &PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    group: GroupBy,
    f: &ReportFilter,
) -> Result<Vec<ReportRow>, sqlx::Error> {
    let e = group.expr();
    sqlx::query_as::<_, ReportRow>(&format!(
        "SELECT {e} AS key,
                COALESCE(SUM(amount_usd_micro) FILTER (WHERE kind IN ('actual','adjustment')),0)::bigint AS actual_usd_micro,
                COALESCE(SUM(amount_usd_micro) FILTER (WHERE kind = 'estimate'),0)::bigint AS estimate_usd_micro,
                COUNT(DISTINCT job_id) FILTER (WHERE kind = 'actual')::bigint AS jobs
         FROM cost_records WHERE at >= $1 AND at < $2
           AND ($3::uuid IS NULL OR user_id = $3) AND ($4::text IS NULL OR provider_id = $4) AND ($5::text IS NULL OR model_name = $5)
         GROUP BY 1 ORDER BY 2 DESC, 1"
    ))
    .bind(from)
    .bind(to)
    .bind(f.user_id)
    .bind(&f.provider_id)
    .bind(&f.model_name)
    .fetch_all(pool)
    .await
}

fn fmt_usd(micro: i64) -> String {
    format!("{}.{:06}", micro / 1_000_000, (micro % 1_000_000).abs())
}

/// Rapor satırlarını CSV'ye çevirir (Excel uyumlu; virgül içeren anahtarlar tırnaklanır).
pub fn to_csv(rows: &[ReportRow]) -> String {
    let mut out = String::from("key,actual_usd,estimate_usd,jobs\n");
    for r in rows {
        let key = if r.key.contains([',', '"', '\n']) {
            format!("\"{}\"", r.key.replace('"', "\"\""))
        } else {
            r.key.clone()
        };
        out.push_str(&format!(
            "{key},{},{},{}\n",
            fmt_usd(r.actual_usd_micro),
            fmt_usd(r.estimate_usd_micro),
            r.jobs
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_formats_usd_and_escapes() {
        let rows = vec![ReportRow {
            key: "a,b".into(),
            actual_usd_micro: 1_500_000,
            estimate_usd_micro: 250,
            jobs: 3,
        }];
        assert_eq!(
            to_csv(&rows),
            "key,actual_usd,estimate_usd,jobs\n\"a,b\",1.500000,0.000250,3\n"
        );
    }
}

// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Katalog senkronizasyonu (ADR-0003 §3.2): liste → hash → değişen modellerin şeması → yeni sürüm + diff.
use crate::jsonutil::hash_json;
use crate::normalize;
use crate::overrides::Overrides;
use ayzek_core::provider::{ModelDescriptor, ModelSummary, Provider};
use chrono::{DateTime, Duration, Utc};
use futures::StreamExt;
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct SyncOptions {
    /// Tüm şemaları yeniden çek.
    pub force: bool,
    /// Bu süreden eski şemalar yeniden çekilir (haftalık tam tarama).
    pub full_rescan_after: Duration,
    pub concurrency: usize,
}

impl Default for SyncOptions {
    fn default() -> Self {
        SyncOptions {
            force: false,
            full_rescan_after: Duration::days(7),
            concurrency: 8,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SyncReport {
    pub provider: String,
    pub listed: usize,
    pub added: usize,
    pub changed: usize,
    pub schemas_fetched: usize,
    pub schema_versions_created: usize,
    pub removed: usize,
    pub errors: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("sağlayıcı: {0}")]
    Provider(#[from] ayzek_core::ProviderError),
    #[error("veritabanı: {0}")]
    Db(#[from] sqlx::Error),
}

struct Existing {
    id: Uuid,
    list_hash: String,
    current_schema_id: Option<Uuid>,
    schema_fetched_at: Option<DateTime<Utc>>,
}

pub async fn sync_provider(
    pool: &PgPool,
    provider: &dyn Provider,
    overrides: &Overrides,
    opts: &SyncOptions,
) -> Result<SyncReport, SyncError> {
    let pid = provider.id().to_string();
    let mut report = SyncReport {
        provider: pid.clone(),
        ..Default::default()
    };
    sqlx::query("INSERT INTO providers (id, display_name) VALUES ($1, $1) ON CONFLICT DO NOTHING")
        .bind(&pid)
        .execute(pool)
        .await?;

    let summaries = provider.list_models().await?;
    report.listed = summaries.len();
    let hints = provider.quality_hints().await.unwrap_or_default();

    let rows: Vec<(Uuid, String, String, Option<Uuid>, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT id, name, list_hash, current_schema_id, schema_fetched_at FROM provider_models WHERE provider_id = $1").bind(&pid).fetch_all(pool).await?;
    let existing: HashMap<String, Existing> = rows
        .into_iter()
        .map(
            |(id, name, list_hash, current_schema_id, schema_fetched_at)| {
                (
                    name,
                    Existing {
                        id,
                        list_hash,
                        current_schema_id,
                        schema_fetched_at,
                    },
                )
            },
        )
        .collect();

    let mut seen: HashSet<String> = HashSet::new();
    let mut need_schema: Vec<(Uuid, String)> = Vec::new();
    let now = Utc::now();

    for s in &summaries {
        if !seen.insert(s.name.clone()) {
            continue;
        }
        let list_hash = hash_json(&s.raw);
        let ovs = overrides.for_model(&pid, &s.name);
        let inf = normalize::infer(
            s,
            s.quality_hint
                .as_deref()
                .or_else(|| hints.get(&s.name).map(|x| x.as_str())),
            &ovs,
        );
        let caps: Vec<String> = inf
            .capabilities
            .iter()
            .map(|c| c.as_str().to_string())
            .collect();
        let traits = serde_json::to_value(&inf.traits).unwrap_or(json!({}));
        let prev = existing.get(&s.name);
        let id = prev.map(|p| p.id).unwrap_or_else(ayzek_core::new_id);
        let changed = prev.map(|p| p.list_hash != list_hash).unwrap_or(true);
        if prev.is_none() {
            report.added += 1;
        } else if changed {
            report.changed += 1;
        }
        upsert_model(
            pool,
            id,
            &pid,
            s,
            &caps,
            &traits,
            inf.tier.as_str(),
            inf.tier_source,
            &list_hash,
        )
        .await?;
        let stale = prev
            .and_then(|p| p.schema_fetched_at)
            .map(|t| now - t > opts.full_rescan_after)
            .unwrap_or(true);
        let missing = prev.map(|p| p.current_schema_id.is_none()).unwrap_or(true);
        if (opts.force || changed || missing || stale) && !s.coming_soon {
            need_schema.push((id, s.name.clone()));
        }
    }

    // kaldırılanlar: silinmez, işaretlenir
    let seen_vec: Vec<String> = seen.into_iter().collect();
    let r = sqlx::query("UPDATE provider_models SET removed_at = now() WHERE provider_id = $1 AND removed_at IS NULL AND NOT (name = ANY($2))").bind(&pid).bind(&seen_vec).execute(pool).await?;
    report.removed = r.rows_affected() as usize;

    // şemalar (eşzamanlı)
    let fetched: Vec<(
        Uuid,
        String,
        Result<ModelDescriptor, ayzek_core::ProviderError>,
    )> = futures::stream::iter(need_schema)
        .map(|(id, name)| async move {
            let r = provider.fetch_model(&name).await;
            (id, name, r)
        })
        .buffer_unordered(opts.concurrency.max(1))
        .collect()
        .await;
    for (id, name, res) in fetched {
        match res {
            Ok(d) => {
                report.schemas_fetched += 1;
                match store_schema(pool, id, &d).await {
                    Ok(true) => report.schema_versions_created += 1,
                    Ok(false) => {}
                    Err(e) => report.errors.push(format!("{name}: {e}")),
                }
            }
            Err(e) => report.errors.push(format!("{name}: {e}")),
        }
    }
    sqlx::query("UPDATE providers SET last_catalog_sync_at = now() WHERE id = $1")
        .bind(&pid)
        .execute(pool)
        .await?;
    tracing::info!(provider = %pid, listed = report.listed, added = report.added, changed = report.changed, versions = report.schema_versions_created, removed = report.removed, errors = report.errors.len(), "katalog senkronize edildi");
    Ok(report)
}

#[allow(clippy::too_many_arguments)]
async fn upsert_model(
    pool: &PgPool,
    id: Uuid,
    pid: &str,
    s: &ModelSummary,
    caps: &[String],
    traits: &Value,
    tier: &str,
    tier_src: &str,
    list_hash: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO provider_models (id, provider_id, name, description, category, family, group_of, capabilities, capability_traits, quality_tier, quality_tier_source,
            list_cost_usd_micro, dynamic_pricing, estimate_supported, endpoint, input_fields, required_fields, enabled_upstream, coming_soon, list_hash)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20)
         ON CONFLICT (provider_id, name) DO UPDATE SET description=EXCLUDED.description, category=EXCLUDED.category, family=EXCLUDED.family, group_of=EXCLUDED.group_of,
            capabilities=EXCLUDED.capabilities, capability_traits=EXCLUDED.capability_traits, quality_tier=EXCLUDED.quality_tier, quality_tier_source=EXCLUDED.quality_tier_source,
            list_cost_usd_micro=EXCLUDED.list_cost_usd_micro, dynamic_pricing=EXCLUDED.dynamic_pricing, estimate_supported=EXCLUDED.estimate_supported, endpoint=EXCLUDED.endpoint,
            input_fields=EXCLUDED.input_fields, required_fields=EXCLUDED.required_fields, enabled_upstream=EXCLUDED.enabled_upstream, coming_soon=EXCLUDED.coming_soon,
            list_hash=EXCLUDED.list_hash, removed_at=NULL, last_seen_at=now()",
    )
    .bind(id)
    .bind(pid)
    .bind(&s.name)
    .bind(&s.description)
    .bind(&s.category)
    .bind(&s.family)
    .bind(&s.group_of)
    .bind(caps)
    .bind(traits)
    .bind(tier)
    .bind(tier_src)
    .bind(s.list_cost.map(|c| c.micro()))
    .bind(s.dynamic_pricing)
    .bind(s.estimate_supported)
    .bind(&s.endpoint)
    .bind(&s.input_fields)
    .bind(&s.required_fields)
    .bind(s.enabled)
    .bind(s.coming_soon)
    .bind(list_hash)
    .execute(pool)
    .await?;
    Ok(())
}

/// Şema değiştiyse yeni sürüm yazar. `true`: yeni sürüm oluşturuldu.
async fn store_schema(
    pool: &PgPool,
    model_id: Uuid,
    d: &ModelDescriptor,
) -> Result<bool, sqlx::Error> {
    let raw_hash = hash_json(&d.raw_schema);
    let mut tx = pool.begin().await?;
    let cur: Option<(Uuid, i32, String, Value)> = sqlx::query_as(
        "SELECT s.id, s.version, s.raw_hash, s.form_schema FROM model_schema_versions s WHERE s.provider_model_id = $1 ORDER BY s.version DESC LIMIT 1",
    )
    .bind(model_id)
    .fetch_optional(&mut *tx)
    .await?;
    sqlx::query("UPDATE provider_models SET schema_fetched_at = now() WHERE id = $1")
        .bind(model_id)
        .execute(&mut *tx)
        .await?;
    if let Some((id, _, h, _)) = &cur {
        if *h == raw_hash {
            // içerik aynı; güncel işaretçi doğru olsun
            sqlx::query("UPDATE provider_models SET current_schema_id = $2 WHERE id = $1 AND current_schema_id IS DISTINCT FROM $2").bind(model_id).bind(id).execute(&mut *tx).await?;
            tx.commit().await?;
            return Ok(false);
        }
    }
    let version = cur.as_ref().map(|c| c.1 + 1).unwrap_or(1);
    let diff = cur.as_ref().map(|c| schema_diff(&c.3, &d.form_schema));
    if let Some(df) = &diff {
        tracing::info!(model = %d.summary.name, version, diff = %df, "model şeması değişti");
    }
    let sid = ayzek_core::new_id();
    sqlx::query("INSERT INTO model_schema_versions (id, provider_model_id, version, raw_hash, raw_schema, form_schema, output_schema, diff_from_prev) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)")
        .bind(sid)
        .bind(model_id)
        .bind(version)
        .bind(&raw_hash)
        .bind(&d.raw_schema)
        .bind(&d.form_schema)
        .bind(&d.output_schema)
        .bind(&diff)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE provider_models SET current_schema_id = $2 WHERE id = $1")
        .bind(model_id)
        .bind(sid)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

/// İnsan okunur şema farkı: eklenen/silinen alanlar ve değişen özellikler.
pub fn schema_diff(old: &Value, new: &Value) -> Value {
    let empty = serde_json::Map::new();
    let op = old
        .get("properties")
        .and_then(|p| p.as_object())
        .unwrap_or(&empty);
    let np = new
        .get("properties")
        .and_then(|p| p.as_object())
        .unwrap_or(&empty);
    let added: Vec<&String> = np.keys().filter(|k| !op.contains_key(*k)).collect();
    let removed: Vec<&String> = op.keys().filter(|k| !np.contains_key(*k)).collect();
    let mut changed = serde_json::Map::new();
    for (k, nv) in np {
        if let Some(ov) = op.get(k) {
            if ov != nv {
                let mut keys = Vec::new();
                for key in [
                    "type", "enum", "default", "minimum", "maximum", "maxItems", "x-field",
                ] {
                    if ov.get(key) != nv.get(key) {
                        keys.push(json!({"key": key, "old": ov.get(key), "new": nv.get(key)}));
                    }
                }
                changed.insert(k.clone(), Value::Array(keys));
            }
        }
    }
    let req = |v: &Value| v.get("required").cloned().unwrap_or(json!([]));
    json!({"added": added, "removed": removed, "changed": changed, "required_old": req(old), "required_new": req(new)})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_reports_added_removed_changed() {
        let old = json!({"properties":{"a":{"type":"string"},"b":{"type":"integer","maximum":10}},"required":["a"]});
        let new = json!({"properties":{"b":{"type":"integer","maximum":15},"c":{"type":"boolean"}},"required":[]});
        let d = schema_diff(&old, &new);
        assert_eq!(d["added"], json!(["c"]));
        assert_eq!(d["removed"], json!(["a"]));
        assert_eq!(d["changed"]["b"][0]["key"], "maximum");
        assert_eq!(d["changed"]["b"][0]["new"], 15);
    }
}

// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

/// Katalog satırı + admin ayarları (görünen ad/kategori birleştirilmiş).
#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ModelRow {
    pub id: Uuid,
    pub provider_id: String,
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub category: String,
    pub family: String,
    pub group_of: String,
    pub capabilities: Vec<String>,
    pub capability_traits: Value,
    pub quality_tier: String,
    pub quality_tier_source: String,
    pub list_cost_usd_micro: Option<i64>,
    pub dynamic_pricing: bool,
    pub estimate_supported: bool,
    pub endpoint: String,
    pub input_fields: Vec<String>,
    pub required_fields: Vec<String>,
    pub enabled_upstream: bool,
    pub coming_soon: bool,
    pub removed_at: Option<DateTime<Utc>>,
    pub current_schema_id: Option<Uuid>,
    pub hidden: bool,
    pub default_for_capabilities: Vec<String>,
}

const SELECT: &str = "SELECT m.id, m.provider_id, m.name,
    COALESCE(a.display_name_override, m.name) AS display_name, m.description,
    COALESCE(a.category_override, m.category) AS category, m.family, m.group_of,
    COALESCE(a.capability_overrides, m.capabilities) AS capabilities, m.capability_traits,
    m.quality_tier, m.quality_tier_source, m.list_cost_usd_micro, m.dynamic_pricing, m.estimate_supported,
    m.endpoint, m.input_fields, m.required_fields, m.enabled_upstream, m.coming_soon, m.removed_at, m.current_schema_id,
    COALESCE(a.hidden, false) AS hidden, COALESCE(a.default_for_capabilities, '{}') AS default_for_capabilities
  FROM provider_models m LEFT JOIN model_admin_settings a ON a.provider_model_id = m.id";

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ModelFilter {
    pub provider: Option<String>,
    pub category: Option<String>,
    pub capability: Option<String>,
    pub tier: Option<String>,
    pub q: Option<String>,
    pub min_cost_usd_micro: Option<i64>,
    pub max_cost_usd_micro: Option<i64>,
    #[serde(default)]
    pub include_hidden: bool,
    #[serde(default)]
    pub include_coming_soon: bool,
    #[serde(default)]
    pub include_removed: bool,
}

const WHERE: &str = " WHERE ($1::text IS NULL OR m.provider_id = $1)
    AND ($2::text IS NULL OR COALESCE(a.category_override, m.category) = $2)
    AND ($3::text IS NULL OR $3 = ANY(COALESCE(a.capability_overrides, m.capabilities)))
    AND ($4::text IS NULL OR m.quality_tier = $4)
    AND ($5::text IS NULL OR m.name ILIKE '%' || $5 || '%' OR m.description ILIKE '%' || $5 || '%' OR COALESCE(a.display_name_override,'') ILIKE '%' || $5 || '%')
    AND ($6::bigint IS NULL OR m.list_cost_usd_micro >= $6)
    AND ($7::bigint IS NULL OR m.list_cost_usd_micro <= $7)
    AND ($8 OR NOT COALESCE(a.hidden, false))
    AND ($9 OR NOT m.coming_soon)
    AND ($10 OR m.removed_at IS NULL)";

pub async fn list_models(
    pool: &PgPool,
    f: &ModelFilter,
    limit: i64,
    offset: i64,
) -> Result<(Vec<ModelRow>, i64), sqlx::Error> {
    macro_rules! binds {
        ($q:expr) => {
            $q.bind(&f.provider)
                .bind(&f.category)
                .bind(&f.capability)
                .bind(&f.tier)
                .bind(&f.q)
                .bind(f.min_cost_usd_micro)
                .bind(f.max_cost_usd_micro)
                .bind(f.include_hidden)
                .bind(f.include_coming_soon)
                .bind(f.include_removed)
        };
    }
    let total: i64 = binds!(sqlx::query_scalar(&format!("SELECT count(*) FROM provider_models m LEFT JOIN model_admin_settings a ON a.provider_model_id = m.id{WHERE}"))).fetch_one(pool).await?;
    let rows = binds!(sqlx::query_as::<_, ModelRow>(&format!(
        "{SELECT}{WHERE} ORDER BY m.category, m.name LIMIT $11 OFFSET $12"
    )))
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok((rows, total))
}

pub async fn get_model(pool: &PgPool, id: Uuid) -> Result<Option<ModelRow>, sqlx::Error> {
    sqlx::query_as::<_, ModelRow>(&format!("{SELECT} WHERE m.id = $1"))
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn get_by_name(
    pool: &PgPool,
    provider: &str,
    name: &str,
) -> Result<Option<ModelRow>, sqlx::Error> {
    sqlx::query_as::<_, ModelRow>(&format!(
        "{SELECT} WHERE m.provider_id = $1 AND m.name = $2"
    ))
    .bind(provider)
    .bind(name)
    .fetch_optional(pool)
    .await
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct SchemaVersion {
    pub id: Uuid,
    pub provider_model_id: Uuid,
    pub version: i32,
    pub raw_hash: String,
    pub form_schema: Value,
    pub raw_schema: Value,
    pub output_schema: Value,
    pub fetched_at: DateTime<Utc>,
}

pub async fn get_schema(
    pool: &PgPool,
    schema_id: Uuid,
) -> Result<Option<SchemaVersion>, sqlx::Error> {
    sqlx::query_as::<_, SchemaVersion>("SELECT id, provider_model_id, version, raw_hash, form_schema, raw_schema, output_schema, fetched_at FROM model_schema_versions WHERE id = $1")
        .bind(schema_id)
        .fetch_optional(pool)
        .await
}

pub async fn current_schema(
    pool: &PgPool,
    model_id: Uuid,
) -> Result<Option<SchemaVersion>, sqlx::Error> {
    sqlx::query_as::<_, SchemaVersion>(
        "SELECT s.id, s.provider_model_id, s.version, s.raw_hash, s.form_schema, s.raw_schema, s.output_schema, s.fetched_at
         FROM model_schema_versions s JOIN provider_models m ON m.current_schema_id = s.id WHERE m.id = $1",
    )
    .bind(model_id)
    .fetch_optional(pool)
    .await
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AdminPatch {
    pub hidden: Option<bool>,
    pub display_name_override: Option<String>,
    pub category_override: Option<String>,
    pub default_for_capabilities: Option<Vec<String>>,
    pub capability_overrides: Option<Vec<String>>,
}

pub async fn set_admin_settings(
    pool: &PgPool,
    model_id: Uuid,
    p: &AdminPatch,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO model_admin_settings (provider_model_id) VALUES ($1) ON CONFLICT DO NOTHING",
    )
    .bind(model_id)
    .execute(pool)
    .await?;
    sqlx::query(
        "UPDATE model_admin_settings SET
           hidden = COALESCE($2, hidden),
           display_name_override = CASE WHEN $3::text IS NULL THEN display_name_override WHEN $3 = '' THEN NULL ELSE $3 END,
           category_override = CASE WHEN $4::text IS NULL THEN category_override WHEN $4 = '' THEN NULL ELSE $4 END,
           default_for_capabilities = COALESCE($5, default_for_capabilities),
           capability_overrides = COALESCE($6, capability_overrides)
         WHERE provider_model_id = $1",
    )
    .bind(model_id)
    .bind(p.hidden)
    .bind(&p.display_name_override)
    .bind(&p.category_override)
    .bind(&p.default_for_capabilities)
    .bind(&p.capability_overrides)
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Facet {
    pub value: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Facets {
    pub categories: Vec<Facet>,
    pub tiers: Vec<Facet>,
    pub capabilities: Vec<Facet>,
    pub providers: Vec<Facet>,
}

pub async fn facets(pool: &PgPool) -> Result<Facets, sqlx::Error> {
    let visible = "FROM provider_models m LEFT JOIN model_admin_settings a ON a.provider_model_id = m.id WHERE m.removed_at IS NULL AND NOT COALESCE(a.hidden,false)";
    Ok(Facets {
        categories: sqlx::query_as(&format!("SELECT COALESCE(a.category_override, m.category) AS value, count(*) AS count {visible} GROUP BY 1 ORDER BY 2 DESC")).fetch_all(pool).await?,
        tiers: sqlx::query_as(&format!("SELECT m.quality_tier AS value, count(*) AS count {visible} GROUP BY 1 ORDER BY 2 DESC")).fetch_all(pool).await?,
        capabilities: sqlx::query_as("SELECT c AS value, count(*) AS count FROM provider_models m LEFT JOIN model_admin_settings a ON a.provider_model_id = m.id CROSS JOIN LATERAL unnest(COALESCE(a.capability_overrides, m.capabilities)) c WHERE m.removed_at IS NULL AND NOT COALESCE(a.hidden,false) GROUP BY 1 ORDER BY 2 DESC").fetch_all(pool).await?,
        providers: sqlx::query_as(&format!("SELECT m.provider_id AS value, count(*) AS count {visible} GROUP BY 1 ORDER BY 2 DESC")).fetch_all(pool).await?,
    })
}

const TIER_RANK: &str = "CASE m.quality_tier WHEN 'best' THEN 0 WHEN 'balanced' THEN 1 WHEN 'fast' THEN 2 WHEN 'budget' THEN 3 ELSE 4 END";

/// Capability için varsayılan model: admin'in "varsayılan yap" seçimi → yoksa en yüksek katman (şeması olan, aktif).
pub async fn default_model_for(
    pool: &PgPool,
    capability: &str,
) -> Result<Option<ModelRow>, sqlx::Error> {
    sqlx::query_as::<_, ModelRow>(&format!(
        "{SELECT} WHERE m.removed_at IS NULL AND NOT m.coming_soon AND m.enabled_upstream AND NOT COALESCE(a.hidden,false)
           AND m.current_schema_id IS NOT NULL AND $1 = ANY(COALESCE(a.capability_overrides, m.capabilities))
         ORDER BY ($1 = ANY(COALESCE(a.default_for_capabilities,'{{}}'))) DESC, {TIER_RANK}, m.list_cost_usd_micro NULLS LAST, m.name LIMIT 1"
    ))
    .bind(capability)
    .fetch_optional(pool)
    .await
}

/// Capability'yi (ve isteğe bağlı özelliği) karşılayan adaylar, varsayılan sıralamayla.
pub async fn candidates_for(
    pool: &PgPool,
    capability: &str,
    require_last_frame: bool,
    limit: i64,
) -> Result<Vec<ModelRow>, sqlx::Error> {
    sqlx::query_as::<_, ModelRow>(&format!(
        "{SELECT} WHERE m.removed_at IS NULL AND NOT m.coming_soon AND m.enabled_upstream AND NOT COALESCE(a.hidden,false)
           AND m.current_schema_id IS NOT NULL AND $1 = ANY(COALESCE(a.capability_overrides, m.capabilities))
           AND (NOT $2 OR COALESCE((m.capability_traits->>'last_frame')::boolean,false))
         ORDER BY ($1 = ANY(COALESCE(a.default_for_capabilities,'{{}}'))) DESC, {TIER_RANK}, m.list_cost_usd_micro NULLS LAST, m.name LIMIT $3"
    ))
    .bind(capability)
    .bind(require_last_frame)
    .bind(limit)
    .fetch_all(pool)
    .await
}

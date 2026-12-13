// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use ayzek_core::{AppError, AppResult};
use ayzek_media::spec::{MusicSpec, OutputSpec, OverlaySpec, RenderSpec, SceneSpec};
use ayzek_storage::repo as assets;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, PgPool};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneDoc {
    pub asset_id: Uuid,
    #[serde(default)]
    pub source_job_id: Option<Uuid>,
    #[serde(default)]
    pub trim_in_ms: i64,
    #[serde(default)]
    pub trim_out_ms: Option<i64>,
    #[serde(default)]
    pub reverse: bool,
    #[serde(default = "one")]
    pub speed: f64,
    #[serde(default = "one")]
    pub volume: f64,
    #[serde(default)]
    pub muted: bool,
    #[serde(default = "none_s")]
    pub transition: String,
    #[serde(default)]
    pub transition_ms: i64,
}
fn one() -> f64 {
    1.0
}
fn none_s() -> String {
    "none".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MusicDoc {
    pub asset_id: Uuid,
    #[serde(default = "mv")]
    pub volume: f64,
    #[serde(default)]
    pub fade_in_ms: i64,
    #[serde(default)]
    pub fade_out_ms: i64,
    #[serde(default)]
    pub ducking: bool,
}
fn mv() -> f64 {
    0.3
}

/// Overlay: `text` alanları ya da `logo` için `asset_id` (medya katmanı serde etiketiyle aynı biçim).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OverlayDoc {
    Text {
        text: String,
        start_ms: i64,
        end_ms: i64,
        #[serde(default = "bottom")]
        position: String,
        #[serde(default = "tsize")]
        size_pct: f64,
        #[serde(default = "white")]
        color: String,
    },
    Logo {
        asset_id: Uuid,
        start_ms: i64,
        end_ms: i64,
        #[serde(default = "br")]
        position: String,
        #[serde(default = "lsize")]
        width_pct: f64,
    },
}
fn bottom() -> String {
    "bottom".into()
}
fn tsize() -> f64 {
    5.0
}
fn white() -> String {
    "FFFFFF".into()
}
fn br() -> String {
    "br".into()
}
fn lsize() -> f64 {
    15.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectDoc {
    pub name: String,
    #[serde(default)]
    pub output: OutputSpec,
    #[serde(default)]
    pub music: Option<MusicDoc>,
    #[serde(default)]
    pub scenes: Vec<SceneDoc>,
    #[serde(default)]
    pub overlays: Vec<OverlayDoc>,
}

impl ProjectDoc {
    pub fn asset_ids(&self) -> Vec<Uuid> {
        let mut v: Vec<Uuid> = self.scenes.iter().map(|s| s.asset_id).collect();
        if let Some(m) = &self.music {
            v.push(m.asset_id);
        }
        for o in &self.overlays {
            if let OverlayDoc::Logo { asset_id, .. } = o {
                v.push(*asset_id);
            }
        }
        v
    }

    /// Dosya yollarıyla birlikte medya render spec'ine çevirir. `path_of`: asset → yerel dosya.
    pub fn to_render_spec(&self, preview: bool, path_of: &dyn Fn(Uuid) -> PathBuf) -> RenderSpec {
        RenderSpec {
            scenes: self
                .scenes
                .iter()
                .map(|s| SceneSpec {
                    path: path_of(s.asset_id),
                    trim_in_ms: s.trim_in_ms,
                    trim_out_ms: s.trim_out_ms,
                    reverse: s.reverse,
                    speed: s.speed,
                    volume: s.volume,
                    muted: s.muted,
                    transition: s.transition.clone(),
                    transition_ms: s.transition_ms,
                })
                .collect(),
            output: self.output.clone(),
            music: self.music.as_ref().map(|m| MusicSpec {
                path: path_of(m.asset_id),
                volume: m.volume,
                fade_in_ms: m.fade_in_ms,
                fade_out_ms: m.fade_out_ms,
                ducking: m.ducking,
            }),
            overlays: self
                .overlays
                .iter()
                .map(|o| match o {
                    OverlayDoc::Text {
                        text,
                        start_ms,
                        end_ms,
                        position,
                        size_pct,
                        color,
                    } => OverlaySpec::Text {
                        text: text.clone(),
                        start_ms: *start_ms,
                        end_ms: *end_ms,
                        position: position.clone(),
                        size_pct: *size_pct,
                        color: color.clone(),
                    },
                    OverlayDoc::Logo {
                        asset_id,
                        start_ms,
                        end_ms,
                        position,
                        width_pct,
                    } => OverlaySpec::Logo {
                        path: path_of(*asset_id),
                        start_ms: *start_ms,
                        end_ms: *end_ms,
                        position: position.clone(),
                        width_pct: *width_pct,
                    },
                })
                .collect(),
            preview,
        }
    }

    /// Medya katmanının doğrulamasını (whitelist/aralık) yer tutucu yollarla çalıştırır. Boş proje (taslak) geçerlidir.
    pub fn validate(&self) -> AppResult<()> {
        if self.name.trim().is_empty() || self.name.chars().count() > 120 {
            return Err(AppError::BadRequest(
                "proje adı 1–120 karakter olmalı".into(),
            ));
        }
        if self.scenes.is_empty() {
            return Ok(());
        }
        self.to_render_spec(false, &|_| PathBuf::from("x"))
            .validate()
            .map_err(|e| AppError::Validation(vec![e.to_string()]))
    }
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ProjectRow {
    pub id: Uuid,
    pub owner_user_id: Uuid,
    pub name: String,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub async fn create(pool: &PgPool, owner: Uuid, name: &str) -> Result<ProjectRow, sqlx::Error> {
    sqlx::query_as("INSERT INTO edit_projects (id, owner_user_id, name, output_settings) VALUES ($1,$2,$3,$4) RETURNING id, owner_user_id, name, status, created_at, updated_at")
        .bind(ayzek_core::new_id())
        .bind(owner)
        .bind(name)
        .bind(serde_json::to_value(OutputSpec::default()).unwrap())
        .fetch_one(pool)
        .await
}

pub async fn row(pool: &PgPool, id: Uuid) -> Result<Option<ProjectRow>, sqlx::Error> {
    sqlx::query_as("SELECT id, owner_user_id, name, status, created_at, updated_at FROM edit_projects WHERE id = $1 AND deleted_at IS NULL").bind(id).fetch_optional(pool).await
}

pub async fn list(pool: &PgPool, owner: Option<Uuid>) -> Result<Vec<ProjectRow>, sqlx::Error> {
    sqlx::query_as("SELECT id, owner_user_id, name, status, created_at, updated_at FROM edit_projects WHERE deleted_at IS NULL AND ($1::uuid IS NULL OR owner_user_id = $1) ORDER BY updated_at DESC LIMIT 200").bind(owner).fetch_all(pool).await
}

pub async fn delete(pool: &PgPool, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE edit_projects SET deleted_at = now() WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn load(pool: &PgPool, id: Uuid) -> AppResult<ProjectDoc> {
    let (name, output, music_asset, music_settings): (String, Value, Option<Uuid>, Value) =
        sqlx::query_as("SELECT name, output_settings, music_asset_id, music_settings FROM edit_projects WHERE id = $1 AND deleted_at IS NULL").bind(id).fetch_optional(pool).await.map_err(AppError::internal)?.ok_or_else(|| AppError::NotFound("proje".into()))?;
    let scenes: Vec<(Uuid, Option<Uuid>, i32, Option<i32>, bool, f64, f64, bool, String, i32)> = sqlx::query_as(
        "SELECT source_asset_id, source_job_id, trim_in_ms, trim_out_ms, reverse, speed::float8, volume::float8, muted, transition_kind, transition_ms FROM edit_scenes WHERE project_id = $1 ORDER BY position",
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .map_err(AppError::internal)?;
    let overlays: Vec<(Value,)> =
        sqlx::query_as("SELECT data FROM edit_overlays WHERE project_id = $1 ORDER BY position")
            .bind(id)
            .fetch_all(pool)
            .await
            .map_err(AppError::internal)?;
    let music = music_asset.map(|a| {
        let mut m = music_settings.clone();
        m["asset_id"] = serde_json::json!(a);
        serde_json::from_value::<MusicDoc>(m).unwrap_or(MusicDoc {
            asset_id: a,
            volume: 0.3,
            fade_in_ms: 0,
            fade_out_ms: 0,
            ducking: false,
        })
    });
    Ok(ProjectDoc {
        name,
        output: serde_json::from_value(output).unwrap_or_default(),
        music,
        scenes: scenes
            .into_iter()
            .map(|s| SceneDoc {
                asset_id: s.0,
                source_job_id: s.1,
                trim_in_ms: s.2 as i64,
                trim_out_ms: s.3.map(|v| v as i64),
                reverse: s.4,
                speed: s.5,
                volume: s.6,
                muted: s.7,
                transition: s.8,
                transition_ms: s.9 as i64,
            })
            .collect(),
        overlays: overlays
            .into_iter()
            .filter_map(|o| serde_json::from_value(o.0).ok())
            .collect(),
    })
}

/// Projeyi tek transaction'da değiştirir. `can_use(asset)`: çağıranın erişimi (sahip/yönetici) kontrolü.
pub async fn save(
    pool: &PgPool,
    id: Uuid,
    doc: &ProjectDoc,
    can_use: &(dyn Fn(&assets::Asset) -> bool + Sync),
) -> AppResult<()> {
    doc.validate()?;
    for aid in doc.asset_ids() {
        let a = assets::get(pool, aid)
            .await
            .map_err(AppError::internal)?
            .ok_or_else(|| AppError::BadRequest(format!("asset bulunamadı: {aid}")))?;
        if !can_use(&a) {
            return Err(AppError::BadRequest(format!("asset kullanılamaz: {aid}")));
        }
    }
    for s in &doc.scenes {
        let a = assets::get(pool, s.asset_id)
            .await
            .map_err(AppError::internal)?
            .expect("yukarıda doğrulandı");
        if a.kind != "video" {
            return Err(AppError::BadRequest(format!(
                "sahne kaynağı video olmalı ({} bulundu)",
                a.kind
            )));
        }
    }
    if let Some(m) = &doc.music {
        let a = assets::get(pool, m.asset_id)
            .await
            .map_err(AppError::internal)?
            .expect("doğrulandı");
        if !matches!(a.kind.as_str(), "audio" | "video") {
            return Err(AppError::BadRequest("müzik ses dosyası olmalı".into()));
        }
    }
    let mut tx = pool.begin().await.map_err(AppError::internal)?;
    let music_settings = doc.music.as_ref().map(|m| serde_json::json!({"volume": m.volume, "fade_in_ms": m.fade_in_ms, "fade_out_ms": m.fade_out_ms, "ducking": m.ducking})).unwrap_or(serde_json::json!({}));
    sqlx::query("UPDATE edit_projects SET name=$2, output_settings=$3, music_asset_id=$4, music_settings=$5 WHERE id=$1 AND deleted_at IS NULL")
        .bind(id)
        .bind(doc.name.trim())
        .bind(serde_json::to_value(&doc.output).unwrap())
        .bind(doc.music.as_ref().map(|m| m.asset_id))
        .bind(music_settings)
        .execute(&mut *tx)
        .await
        .map_err(AppError::internal)?;
    sqlx::query("DELETE FROM edit_scenes WHERE project_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(AppError::internal)?;
    sqlx::query("DELETE FROM edit_overlays WHERE project_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(AppError::internal)?;
    for (i, s) in doc.scenes.iter().enumerate() {
        sqlx::query("INSERT INTO edit_scenes (id, project_id, position, source_asset_id, source_job_id, trim_in_ms, trim_out_ms, reverse, speed, volume, muted, transition_kind, transition_ms) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)")
            .bind(ayzek_core::new_id())
            .bind(id)
            .bind(i as i32)
            .bind(s.asset_id)
            .bind(s.source_job_id)
            .bind(s.trim_in_ms as i32)
            .bind(s.trim_out_ms.map(|v| v as i32))
            .bind(s.reverse)
            .bind(s.speed)
            .bind(s.volume)
            .bind(s.muted)
            .bind(&s.transition)
            .bind(s.transition_ms as i32)
            .execute(&mut *tx)
            .await
            .map_err(AppError::internal)?;
    }
    for (i, o) in doc.overlays.iter().enumerate() {
        let (kind, asset) = match o {
            OverlayDoc::Text { .. } => ("text", None),
            OverlayDoc::Logo { asset_id, .. } => ("logo", Some(*asset_id)),
        };
        sqlx::query("INSERT INTO edit_overlays (id, project_id, position, kind, asset_id, data) VALUES ($1,$2,$3,$4,$5,$6)").bind(ayzek_core::new_id()).bind(id).bind(i as i32).bind(kind).bind(asset).bind(serde_json::to_value(o).unwrap()).execute(&mut *tx).await.map_err(AppError::internal)?;
    }
    tx.commit().await.map_err(AppError::internal)?;
    Ok(())
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct RenderRow {
    pub id: Uuid,
    pub job_id: Uuid,
    pub profile: String,
    pub output_asset_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

pub async fn renders(pool: &PgPool, project_id: Uuid) -> Result<Vec<RenderRow>, sqlx::Error> {
    sqlx::query_as("SELECT id, job_id, profile, output_asset_id, created_at FROM edit_renders WHERE project_id = $1 ORDER BY created_at DESC LIMIT 50").bind(project_id).fetch_all(pool).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> ProjectDoc {
        serde_json::from_value(serde_json::json!({"name":"Deneme","scenes":[
            {"asset_id":"00000000-0000-0000-0000-000000000001","transition":"dissolve","transition_ms":500},
            {"asset_id":"00000000-0000-0000-0000-000000000002"}]})).unwrap()
    }

    #[test]
    fn validates_through_media_rules() {
        assert!(doc().validate().is_ok());
        let mut d = doc();
        d.scenes[0].transition = "evil;".into();
        assert!(d.validate().is_err());
        let mut d = doc();
        d.scenes[0].speed = 5.0;
        assert!(d.validate().is_err());
        let mut d = doc();
        d.name = " ".into();
        assert!(d.validate().is_err());
        d.name = "x".into();
        d.scenes.clear();
        assert!(d.validate().is_ok(), "boş taslak geçerli");
    }

    #[test]
    fn collects_all_asset_ids() {
        let mut d = doc();
        d.music = Some(MusicDoc {
            asset_id: Uuid::nil(),
            volume: 0.3,
            fade_in_ms: 0,
            fade_out_ms: 0,
            ducking: false,
        });
        d.overlays.push(OverlayDoc::Logo {
            asset_id: Uuid::nil(),
            start_ms: 0,
            end_ms: 1000,
            position: "br".into(),
            width_pct: 10.0,
        });
        assert_eq!(d.asset_ids().len(), 4);
    }
}

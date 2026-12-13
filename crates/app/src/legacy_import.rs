// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Tek seferlik: eski panelin `pg_dump` yedeğindeki `Creation` kayıtlarını galeriye aktarır.
//!
//! Yalnızca üretim kayıtları (prompt, model, çıktı URL'si) taşınır; kullanıcı, parola ve anahtarlar
//! **taşınmaz**. Her kayıt `mirroring` durumunda bir job olarak eklenir; çalışan worker çıktı URL'sini
//! kendi depomuza aynalar (SSRF korumalı) ve job `completed` olur. Yeniden çalıştırmak güvenlidir
//! (`idempotency_key = legacy:<id>`).
use anyhow::{bail, Context, Result};
use ayzek_jobs::queue::{self, NewTask};
use chrono::{DateTime, NaiveDateTime, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::collections::HashMap;
use uuid::Uuid;

/// `COPY public."Creation" (...) FROM stdin;` bloğunu satır sözlüklerine ayırır.
pub fn parse_creations(sql: &str) -> Result<Vec<HashMap<String, Option<String>>>> {
    let mut cols: Vec<String> = Vec::new();
    let mut rows = Vec::new();
    let mut inside = false;
    for line in sql.lines() {
        if !inside {
            if line.starts_with("COPY public.\"Creation\" (") {
                let start = line.find('(').unwrap() + 1;
                let end = line.find(')').context("COPY başlığı bozuk")?;
                cols = line[start..end]
                    .split(',')
                    .map(|c| c.trim().trim_matches('"').to_string())
                    .collect();
                inside = true;
            }
            continue;
        }
        if line == "\\." {
            break;
        }
        let vals: Vec<&str> = line.split('\t').collect();
        if vals.len() != cols.len() {
            bail!(
                "satır {} sütun, {} bekleniyordu: {line:.80}",
                vals.len(),
                cols.len()
            );
        }
        rows.push(
            cols.iter()
                .cloned()
                .zip(vals.into_iter().map(unescape))
                .collect(),
        );
    }
    if !inside {
        bail!("yedekte \"Creation\" tablosu bulunamadı");
    }
    Ok(rows)
}

/// pg_dump COPY metin biçimi: `\N` = NULL; `\\ \t \n \r` kaçışları.
fn unescape(s: &str) -> Option<String> {
    if s == "\\N" {
        return None;
    }
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(o) => out.push(o),
            None => out.push('\\'),
        }
    }
    Some(out)
}

fn parse_ts(s: &str) -> Option<DateTime<Utc>> {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f")
        .ok()
        .map(|n| n.and_utc())
}

pub async fn run(pool: &PgPool, file: &str) -> Result<()> {
    let sql = std::fs::read_to_string(file).with_context(|| format!("{file} okunamadı"))?;
    let rows = parse_creations(&sql)?;
    let owner: Uuid =
        sqlx::query_scalar("SELECT id FROM users WHERE role = 'owner' ORDER BY created_at LIMIT 1")
            .fetch_optional(pool)
            .await?
            .context("önce İlk Kurulum ile owner hesabını oluşturun")?;
    let (mut added, mut skipped, mut failed) = (0, 0, 0);
    for r in rows {
        let g = |k: &str| r.get(k).cloned().flatten();
        let Some(legacy_id) = g("id") else { continue };
        let status = g("status").unwrap_or_default();
        let url = g("url").filter(|u| u.starts_with("http"));
        if status != "completed" || url.is_none() {
            skipped += 1;
            continue;
        }
        let url = url.unwrap();
        let images: Vec<String> = g("inputImages")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let model = g("modelId").unwrap_or_default();
        let kind = g("type").unwrap_or_else(|| "video".into());
        let capability = match (kind.as_str(), images.is_empty()) {
            ("video", true) => "text_to_video",
            ("video", false) => "image_to_video",
            ("image", true) => "text_to_image",
            _ => "image_to_image",
        };
        let mut input = json!({"legacy": true, "legacy_id": legacy_id});
        for (key, from) in [
            ("prompt", "prompt"),
            ("aspect_ratio", "aspectRatio"),
            ("resolution", "resolution"),
            ("mode", "mode"),
        ] {
            if let Some(v) = g(from) {
                input[key] = Value::String(v);
            }
        }
        if let Some(d) = g("duration").and_then(|d| d.parse::<i64>().ok()) {
            input["duration"] = json!(d);
        }
        if !images.is_empty() {
            input["images_list"] = json!(images);
        }
        let created = g("createdAt")
            .and_then(|t| parse_ts(&t))
            .unwrap_or_else(Utc::now);
        let title: String = g("title")
            .or_else(|| g("prompt"))
            .unwrap_or_default()
            .chars()
            .take(80)
            .collect();
        let job_id = ayzek_core::new_id();
        let mut tx = pool.begin().await?;
        let res = sqlx::query(
            "INSERT INTO jobs (id, user_id, kind, title, billing_job_id, capability, provider_id, provider_model_id, model_name,
                input, status, result, idempotency_key, created_at, completed_at)
             VALUES ($1,$2,'generation',$3,$1,$4,'muapi',
                (SELECT id FROM provider_models WHERE provider_id='muapi' AND name=$5 AND removed_at IS NULL LIMIT 1),
                $5,$6,'mirroring',$7,$8,$9,$9)
             ON CONFLICT (user_id, idempotency_key) WHERE idempotency_key IS NOT NULL DO NOTHING",
        )
        .bind(job_id)
        .bind(owner)
        .bind(&title)
        .bind(capability)
        .bind(&model)
        .bind(&input)
        .bind(json!({"outputs": [url], "legacy": true}))
        .bind(format!("legacy:{legacy_id}"))
        .bind(created)
        .execute(&mut *tx)
        .await;
        match res {
            Ok(r) if r.rows_affected() == 1 => {
                queue::enqueue(&mut *tx, NewTask::now("mirror", Some(job_id))).await?;
                tx.commit().await?;
                added += 1;
            }
            Ok(_) => {
                tx.rollback().await?;
                skipped += 1;
            }
            Err(e) => {
                tracing::warn!(legacy_id, error = %e, "kayıt aktarılamadı");
                failed += 1;
            }
        }
    }
    tracing::info!(
        added,
        skipped,
        failed,
        "eski kayıtlar aktarıldı: çıktılar worker tarafından aynalanıyor"
    );
    println!("eklendi: {added}, atlandı (zaten var/tamamlanmamış): {skipped}, hata: {failed}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_copy_block_with_nulls_and_escapes() {
        let sql = "COPY public.\"Creation\" (id, type, title, url) FROM stdin;\na1\tvideo\tSatır\\nİki\\ttab\thttps://x/y.mp4\na2\tvideo\t\\N\t\\N\n\\.\n";
        let rows = parse_creations(sql).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["title"].as_deref(), Some("Satır\nİki\ttab"));
        assert_eq!(rows[1]["title"], None);
    }

    #[test]
    fn missing_table_is_an_error() {
        assert!(parse_creations("-- boş").is_err());
    }

    #[test]
    fn timestamp_parses_with_fraction() {
        assert!(parse_ts("2026-11-05 22:18:13.057").is_some());
        assert!(parse_ts("2026-11-05 22:18:13").is_some());
    }
}

// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Kanonik ↔ sağlayıcı alanı eşlemesi (ADR-0002 §2.3). 878 model için elle eşleme yok: kural tabanlı + YAML override.
use crate::overrides::ModelOverride;
use ayzek_core::canonical as c;
use ayzek_core::canonical::CanonicalRole;
use serde_json::{Map, Value};
use std::collections::HashMap;

const IMAGE: &[&str] = &[
    "image_url",
    "image",
    "input_image",
    "first_frame_image",
    "start_image_url",
    "init_image_url",
];
const IMAGES: &[&str] = &[
    "images_list",
    "image_urls",
    "reference_images",
    "images",
    "input_images",
];
const LAST: &[&str] = &[
    "last_image",
    "last_frame",
    "end_image_url",
    "last_frame_image",
    "tail_image_url",
    "end_image",
];
const VIDEO: &[&str] = &["video_url", "video", "input_video", "video_file"];
const AUDIO: &[&str] = &["audio_url", "audio", "voice_url", "audio_file"];

#[derive(Debug, Clone, Default)]
pub struct FieldMap {
    pub map: HashMap<String, String>,
}

fn props(schema: &Value) -> Option<&Map<String, Value>> {
    schema.get("properties").and_then(|p| p.as_object())
}

fn first_present(p: &Map<String, Value>, names: &[&str]) -> Option<String> {
    names
        .iter()
        .find(|n| p.contains_key(**n))
        .map(|n| n.to_string())
}

/// Şema + override'lardan eşleme tablosu üretir.
pub fn build_field_map(form_schema: &Value, overrides: &[&ModelOverride]) -> FieldMap {
    let mut m: HashMap<String, String> = HashMap::new();
    if let Some(p) = props(form_schema) {
        let pairs: [(&str, &[&str]); 5] = [
            (c::IMAGE, IMAGE),
            (c::IMAGES, IMAGES),
            (c::LAST_FRAME, LAST),
            (c::VIDEO, VIDEO),
            (c::AUDIO, AUDIO),
        ];
        for (canon, names) in pairs {
            if let Some(f) = first_present(p, names) {
                m.insert(canon.into(), f);
            }
        }
        // `x-field` ipucu: ad sözlüğünde olmayan tekil görsel/ses/video alanı
        for (name, def) in p {
            let hint = def.get("x-field").and_then(|x| x.as_str()).unwrap_or("");
            let is_array = def.get("type").and_then(|t| t.as_str()) == Some("array");
            let canon = match (hint, is_array) {
                ("image", false) if !LAST.contains(&name.as_str()) => Some(c::IMAGE),
                ("image" | "images", true) | ("images", _) => Some(c::IMAGES),
                ("video", _) => Some(c::VIDEO),
                ("audio", _) => Some(c::AUDIO),
                _ => None,
            };
            if let Some(k) = canon {
                m.entry(k.into()).or_insert_with(|| name.clone());
            }
        }
        for (canon, names) in [
            (c::PROMPT, &["prompt", "text_prompt"][..]),
            (c::NEGATIVE_PROMPT, &["negative_prompt"][..]),
            (c::ASPECT_RATIO, &["aspect_ratio"][..]),
            (c::RESOLUTION, &["resolution"][..]),
            (
                c::DURATION_S,
                &["duration", "duration_seconds", "video_length"][..],
            ),
            (c::SEED, &["seed"][..]),
            (c::GENERATE_AUDIO, &["generate_audio"][..]),
            (c::TEXT, &["text", "script", "input_text"][..]),
            (c::VOICE, &["voice", "voice_id"][..]),
        ] {
            if let Some(f) = first_present(p, names) {
                m.insert(canon.into(), f);
            }
        }
    }
    for o in overrides {
        for (k, v) in &o.canonical {
            m.insert(k.clone(), v.clone());
        }
    }
    FieldMap { map: m }
}

impl FieldMap {
    pub fn raw_field(&self, canon: &str) -> Option<&str> {
        self.map.get(canon).map(|s| s.as_str())
    }
    /// Formdaki hangi alan bu medya rolünü karşılıyor ("son kareden devam" vb.).
    pub fn role_field(&self, role: CanonicalRole) -> Option<&str> {
        self.raw_field(role.canonical_name())
    }
}

#[derive(Debug, Clone)]
pub struct Mapped {
    pub raw: Value,
    /// Modelin desteklemediği için düşürülen kanonik alanlar.
    pub dropped: Vec<String>,
}

/// "720p", "5s", 5, 5.0 → sayı.
fn num_of(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| {
        v.as_str().and_then(|s| {
            s.trim()
                .trim_end_matches(['s', 'p', 'k'])
                .parse::<f64>()
                .ok()
        })
    })
}

fn coerce(prop: Option<&Value>, v: &Value) -> Value {
    let Some(prop) = prop else { return v.clone() };
    let ty = prop.get("type").and_then(|t| t.as_str()).unwrap_or("");
    if let Some(en) = prop.get("enum").and_then(|e| e.as_array()) {
        if en.contains(v) {
            return v.clone();
        }
        // sayısal değeri en yakın enum değerine çek ("5" / 5 / 5.0)
        let want = num_of(v);
        if let Some(w) = want {
            let best = en
                .iter()
                .filter_map(|e| num_of(e).map(|n| (n, e)))
                .min_by(|a, b| {
                    (a.0 - w)
                        .abs()
                        .partial_cmp(&(b.0 - w).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
            if let Some((_, e)) = best {
                return e.clone();
            }
        }
        return v.clone();
    }
    match (ty, v) {
        ("integer", Value::Number(n)) => n
            .as_f64()
            .map(|f| Value::from(f.round() as i64))
            .unwrap_or_else(|| v.clone()),
        ("string", Value::Number(n)) => Value::String(n.to_string()),
        ("number", Value::String(s)) | ("integer", Value::String(s)) => s
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number)
            .unwrap_or_else(|| v.clone()),
        _ => v.clone(),
    }
}

/// Kanonik girdiyi ham alanlara çevirir. `raw` (açık ham değerler) kanoniğin üzerine yazar.
pub fn to_raw(
    form_schema: &Value,
    map: &FieldMap,
    canonical: &Map<String, Value>,
    raw: &Map<String, Value>,
) -> Mapped {
    let p = props(form_schema);
    let mut out: Map<String, Value> = Map::new();
    let mut dropped = Vec::new();
    for (canon, val) in canonical {
        if val.is_null() {
            continue;
        }
        let (target, value): (Option<&str>, Value) = match canon.as_str() {
            c::IMAGE => match (map.raw_field(c::IMAGE), map.raw_field(c::IMAGES)) {
                (Some(f), _) => (Some(f), val.clone()),
                (None, Some(f)) => (Some(f), Value::Array(vec![val.clone()])),
                _ => (None, Value::Null),
            },
            c::IMAGES => match (map.raw_field(c::IMAGES), map.raw_field(c::IMAGE)) {
                (Some(f), _) => (Some(f), val.clone()),
                (None, Some(f)) => (
                    Some(f),
                    val.as_array()
                        .and_then(|a| a.first())
                        .cloned()
                        .unwrap_or(Value::Null),
                ),
                _ => (None, Value::Null),
            },
            other => (map.raw_field(other), val.clone()),
        };
        match target {
            Some(f) if !value.is_null() => {
                let cv = coerce(p.and_then(|p| p.get(f)), &value);
                out.insert(f.to_string(), cv);
            }
            _ => dropped.push(canon.clone()),
        }
    }
    for (k, v) in raw {
        out.insert(k.clone(), v.clone());
    }
    Mapped {
        raw: Value::Object(out),
        dropped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn grok15() -> Value {
        json!({"type":"object","required":["image_url"],"properties":{
            "prompt":{"type":"string"},
            "image_url":{"type":"string","x-field":"image"},
            "last_image":{"type":"string","x-field":"image"},
            "aspect_ratio":{"type":"string","enum":["16:9","9:16","1:1"]},
            "resolution":{"type":"string","enum":["480p","720p","1080p"]},
            "duration":{"type":"integer","minimum":1,"maximum":15},
            "generate_audio":{"type":"boolean"}}})
    }
    fn grok10() -> Value {
        json!({"type":"object","properties":{"prompt":{"type":"string"},"images_list":{"type":"array","x-field":"images","maxItems":7},"duration":{"type":"integer"}}})
    }

    #[test]
    fn maps_grok15_with_last_frame() {
        let m = build_field_map(&grok15(), &[]);
        assert_eq!(m.raw_field("image"), Some("image_url"));
        assert_eq!(m.raw_field("last_frame"), Some("last_image"));
        assert_eq!(m.raw_field("duration_s"), Some("duration"));
        assert_eq!(m.role_field(CanonicalRole::LastFrame), Some("last_image"));
        let canon = json!({"prompt":"merhaba","image":"https://x/a.png","last_frame":"https://x/b.png","duration_s":7.4,"seed":1});
        let r = to_raw(&grok15(), &m, canon.as_object().unwrap(), &Map::new());
        assert_eq!(r.raw["image_url"], "https://x/a.png");
        assert_eq!(r.raw["last_image"], "https://x/b.png");
        assert_eq!(r.raw["duration"], 7);
        assert_eq!(r.dropped, vec!["seed".to_string()]);
    }

    #[test]
    fn single_image_wraps_into_array_for_images_list_models() {
        let m = build_field_map(&grok10(), &[]);
        assert_eq!(m.raw_field("images"), Some("images_list"));
        let canon = json!({"image":"https://x/a.png"});
        let r = to_raw(&grok10(), &m, canon.as_object().unwrap(), &Map::new());
        assert_eq!(r.raw["images_list"], json!(["https://x/a.png"]));
    }

    #[test]
    fn raw_overrides_canonical_and_enum_is_snapped() {
        let m = build_field_map(&grok15(), &[]);
        let canon = json!({"resolution":"700p","aspect_ratio":"16:9"});
        let raw = json!({"aspect_ratio":"1:1"});
        let r = to_raw(
            &grok15(),
            &m,
            canon.as_object().unwrap(),
            raw.as_object().unwrap(),
        );
        assert_eq!(r.raw["resolution"], "720p"); // en yakın enum
        assert_eq!(r.raw["aspect_ratio"], "1:1"); // açık ham değer kazanır
    }

    #[test]
    fn yaml_override_wins() {
        let ov = ModelOverride {
            patterns: vec!["*".into()],
            canonical: [("audio".to_string(), "voice_sample".to_string())].into(),
            ..Default::default()
        };
        let m = build_field_map(
            &json!({"properties":{"audio_url":{},"voice_sample":{}}}),
            &[&ov],
        );
        assert_eq!(m.raw_field("audio"), Some("voice_sample"));
    }
}

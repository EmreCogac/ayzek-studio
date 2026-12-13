// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! muapi `input_schema` → normalize `FormSchema` (ADR-0003). Canlı şema standart JSON Schema değildir:
//! `"type":"int"`, `minValue/maxValue/step`, `field` ipucu, `input_schema.schemas.input_data` sarmalayıcısı.
use serde_json::{json, Map, Value};

/// Ham `/models/{name}` yanıtından giriş şemasını çıkarır (`schemas.input_data`; yoksa kökün kendisi).
pub fn extract_input_schema(model: &Value) -> Value {
    model
        .pointer("/input_schema/schemas/input_data")
        .or_else(|| model.pointer("/input_schema/input_data"))
        .or_else(|| model.get("input_schema"))
        .cloned()
        .unwrap_or_else(|| json!({}))
}

pub fn extract_output_schema(model: &Value) -> Value {
    model
        .pointer("/output_schema/schemas/output_data")
        .or_else(|| model.get("output_schema"))
        .cloned()
        .unwrap_or_else(|| json!({}))
}

fn norm_type(t: Option<&str>, prop: &Map<String, Value>) -> &'static str {
    match t.map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("int") | Some("integer") | Some("long") => "integer",
        Some("float") | Some("double") | Some("number") | Some("decimal") => "number",
        Some("bool") | Some("boolean") => "boolean",
        Some("array") | Some("list") => "array",
        Some("object") | Some("dict") | Some("json") => "object",
        Some("string") | Some("str") | Some("text") | Some("url") | Some("uri") => "string",
        _ => match prop.get("default") {
            Some(Value::Bool(_)) => "boolean",
            Some(Value::Number(n)) if n.is_i64() => "integer",
            Some(Value::Number(_)) => "number",
            Some(Value::Array(_)) => "array",
            _ => "string",
        },
    }
}

fn norm_field_hint(f: &str) -> &'static str {
    match f.to_ascii_lowercase().as_str() {
        "image" | "image_url" => "image",
        "images" | "images_list" | "image_list" | "image_urls" => "images",
        "video" | "video_url" => "video",
        "audio" | "audio_url" => "audio",
        "videos" | "videos_list" => "videos",
        "audios" | "audios_list" => "audios",
        _ => "other",
    }
}

fn num(v: &Value) -> Option<Value> {
    match v {
        Value::Number(_) => Some(v.clone()),
        Value::String(s) => s.parse::<i64>().map(Value::from).ok().or_else(|| {
            s.parse::<f64>()
                .ok()
                .and_then(serde_json::Number::from_f64)
                .map(Value::Number)
        }),
        _ => None,
    }
}

fn normalize_property(name: &str, p: &Value) -> Value {
    let Some(src) = p.as_object() else {
        return json!({"type":"string"});
    };
    let mut out = Map::new();
    let mut ty = norm_type(src.get("type").and_then(|t| t.as_str()), src);
    // alan adı/ipucundan dosya alanları
    let hint = src
        .get("field")
        .and_then(|f| f.as_str())
        .map(norm_field_hint);
    let by_name = match name {
        "images_list" | "image_urls" | "reference_images" | "input_images" => Some("images"),
        "image_url" | "last_image" | "first_frame_image" | "end_image_url" | "start_image_url" => {
            Some("image")
        }
        "audio_url" => Some("audio"),
        "video_url" => Some("video"),
        _ => None,
    };
    let field = match (hint, by_name) {
        (Some("other"), b) | (None, b) => b,
        (h, _) => h,
    };
    if matches!(field, Some("images" | "videos" | "audios")) && ty != "array" {
        ty = "array";
    }
    out.insert("type".into(), json!(ty));
    for k in [
        "title",
        "description",
        "examples",
        "format",
        "pattern",
        "enum",
        "minLength",
        "maxLength",
        "maxItems",
        "minItems",
        "nullable",
    ] {
        if let Some(v) = src.get(k) {
            out.insert(k.into(), v.clone());
        }
    }
    // aralıklar: minValue/maxValue/min/max/minimum/maximum
    for (from, to) in [
        ("minimum", "minimum"),
        ("minValue", "minimum"),
        ("min", "minimum"),
        ("maximum", "maximum"),
        ("maxValue", "maximum"),
        ("max", "maximum"),
    ] {
        if !out.contains_key(to) {
            if let Some(v) = src.get(from).and_then(num) {
                out.insert(to.into(), v);
            }
        }
    }
    if let Some(step) = src.get("step").and_then(num) {
        out.insert("x-step".into(), step);
    }
    if let Some(d) = src.get("default") {
        let d = match (ty, d) {
            ("integer" | "number", Value::String(_)) => num(d).unwrap_or_else(|| d.clone()),
            _ => d.clone(),
        };
        out.insert("default".into(), d);
    }
    if ty == "array" {
        let item_ty = src
            .get("items")
            .and_then(|i| i.get("type"))
            .and_then(|t| t.as_str())
            .map(|t| norm_type(Some(t), &Map::new()))
            .unwrap_or("string");
        out.insert("items".into(), json!({"type": item_ty}));
    }
    if let Some(f) = field {
        out.insert("x-field".into(), json!(f));
    }
    if let Some(ex) = src.get("examples") {
        // boş örnek listelerini at
        if ex.as_array().map(|a| a.is_empty()).unwrap_or(false) {
            out.remove("examples");
        }
    }
    Value::Object(out)
}

/// Ham giriş şemasını normalize eder. `list_order`: katalog listesindeki alan sırası (x-order yoksa yedek).
pub fn normalize_input_schema(raw: &Value, list_order: &[String]) -> Value {
    let empty = Map::new();
    let props = raw
        .get("properties")
        .and_then(|p| p.as_object())
        .unwrap_or(&empty);
    let mut out_props = Map::new();
    for (k, v) in props {
        out_props.insert(k.clone(), normalize_property(k, v));
    }
    let mut order: Vec<String> = raw
        .get("x-order-properties")
        .and_then(|o| o.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    if order.is_empty() {
        order = list_order
            .iter()
            .filter(|k| out_props.contains_key(*k))
            .cloned()
            .collect();
    }
    for k in out_props.keys() {
        if !order.contains(k) {
            order.push(k.clone());
        }
    }
    order.retain(|k| out_props.contains_key(k));
    let required: Vec<Value> = raw
        .get("required")
        .and_then(|r| r.as_array())
        .map(|a| {
            a.iter()
                .filter(|x| {
                    x.as_str()
                        .map(|s| out_props.contains_key(s))
                        .unwrap_or(false)
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    json!({"type":"object","properties":Value::Object(out_props),"required":required,"x-order":order})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/model_grok15_i2v.json")).unwrap()
    }

    #[test]
    fn normalizes_live_grok15_schema() {
        let m = fixture();
        let raw = extract_input_schema(&m);
        let f = normalize_input_schema(&raw, &[]);
        assert_eq!(
            f["properties"]["duration"]["type"], "integer",
            "\"int\" → integer"
        );
        assert_eq!(f["properties"]["duration"]["minimum"], 1);
        assert_eq!(f["properties"]["duration"]["maximum"], 15);
        assert_eq!(f["properties"]["duration"]["default"], 8);
        assert_eq!(f["properties"]["image_url"]["x-field"], "image");
        assert_eq!(f["properties"]["last_image"]["x-field"], "image");
        assert_eq!(f["properties"]["resolution"]["enum"][2], "1080p");
        assert_eq!(f["required"], json!(["image_url"]));
        assert_eq!(f["x-order"][0], "prompt");
        assert_eq!(f["x-order"][2], "last_image");
        // artık gerçek bir JSON Schema: doğrulayıcı derlenebilir
        assert!(jsonschema::validator_for(&f).is_ok());
    }

    #[test]
    fn images_list_becomes_array_and_numeric_defaults_coerced() {
        let raw = json!({"properties":{"images_list":{"type":"string","field":"images_list","maxItems":7},"duration":{"type":"int","default":"6","minValue":"3","maxValue":"30"}},"required":["images_list","ghost"]});
        let f = normalize_input_schema(&raw, &["duration".into(), "images_list".into()]);
        assert_eq!(f["properties"]["images_list"]["type"], "array");
        assert_eq!(f["properties"]["images_list"]["x-field"], "images");
        assert_eq!(f["properties"]["images_list"]["items"]["type"], "string");
        assert_eq!(f["properties"]["duration"]["default"], 6);
        assert_eq!(f["properties"]["duration"]["maximum"], 30);
        assert_eq!(
            f["required"],
            json!(["images_list"]),
            "olmayan zorunlu alan atılır"
        );
        assert_eq!(f["x-order"], json!(["duration", "images_list"]));
    }

    #[test]
    fn handles_missing_or_odd_schema() {
        let f = normalize_input_schema(&json!({}), &[]);
        assert_eq!(f["properties"], json!({}));
        let f = normalize_input_schema(
            &json!({"properties":{"flag":{"default":true},"x":{"type":"weird"}}}),
            &[],
        );
        assert_eq!(f["properties"]["flag"]["type"], "boolean");
        assert_eq!(f["properties"]["x"]["type"], "string");
    }
}

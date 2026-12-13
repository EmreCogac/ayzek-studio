// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! `config/ui-overrides/*.yml`: popüler modeller için alan gruplama/etiketleme ipuçları (ADR-0010).
use crate::overrides::glob_match;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct UiOverride {
    #[serde(rename = "match")]
    pub patterns: Vec<String>,
    /// grup adı → alanlar
    #[serde(default)]
    pub groups: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub labels: HashMap<String, String>,
    #[serde(default)]
    pub hidden: Vec<String>,
    #[serde(default)]
    pub order: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct UiFile {
    #[serde(default)]
    models: Vec<UiOverride>,
}

#[derive(Debug, Clone, Default)]
pub struct UiOverrides {
    entries: Vec<UiOverride>,
}

impl UiOverrides {
    pub fn from_yaml_str(s: &str) -> Result<Self, String> {
        let f: UiFile = serde_norway::from_str(s).map_err(|e| e.to_string())?;
        Ok(UiOverrides { entries: f.models })
    }

    pub fn load_dir(dir: &Path) -> Result<Self, String> {
        let mut out = UiOverrides::default();
        let Ok(rd) = std::fs::read_dir(dir) else {
            return Ok(out);
        };
        let mut files: Vec<_> = rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("yml" | "yaml")))
            .collect();
        files.sort();
        for f in files {
            let s = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
            out.entries.extend(
                UiOverrides::from_yaml_str(&s)
                    .map_err(|e| format!("{}: {e}", f.display()))?
                    .entries,
            );
        }
        Ok(out)
    }

    /// Form şemasına `x-group`, `x-hidden`, `title` ve `x-order` ipuçlarını işler.
    pub fn apply(&self, model_name: &str, mut schema: Value) -> Value {
        for o in self
            .entries
            .iter()
            .filter(|o| o.patterns.iter().any(|p| glob_match(p, model_name)))
        {
            if let Some(props) = schema.get_mut("properties").and_then(|p| p.as_object_mut()) {
                for (group, fields) in &o.groups {
                    for f in fields {
                        if let Some(p) = props.get_mut(f).and_then(|p| p.as_object_mut()) {
                            p.insert("x-group".into(), json!(group));
                        }
                    }
                }
                for (f, label) in &o.labels {
                    if let Some(p) = props.get_mut(f).and_then(|p| p.as_object_mut()) {
                        p.insert("title".into(), json!(label));
                    }
                }
                for f in &o.hidden {
                    if let Some(p) = props.get_mut(f).and_then(|p| p.as_object_mut()) {
                        p.insert("x-hidden".into(), json!(true));
                    }
                }
            }
            if !o.order.is_empty() {
                let mut order: Vec<Value> = o.order.iter().map(|s| json!(s)).collect();
                if let Some(existing) = schema.get("x-order").and_then(|x| x.as_array()) {
                    for e in existing {
                        if !order.contains(e) {
                            order.push(e.clone());
                        }
                    }
                }
                schema["x-order"] = Value::Array(order);
            }
        }
        schema
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_groups_labels_hidden_order() {
        let u = UiOverrides::from_yaml_str(
            r#"models:
  - match: ["grok-*"]
    groups: { advanced: [resolution] }
    labels: { duration: "Süre (sn)" }
    hidden: [mode]
    order: [prompt]"#,
        )
        .unwrap();
        let s = json!({"properties":{"prompt":{},"resolution":{},"duration":{"title":"Duration"},"mode":{}},"x-order":["duration","prompt"]});
        let r = u.apply("grok-imagine", s);
        assert_eq!(r["properties"]["resolution"]["x-group"], "advanced");
        assert_eq!(r["properties"]["duration"]["title"], "Süre (sn)");
        assert_eq!(r["properties"]["mode"]["x-hidden"], true);
        assert_eq!(r["x-order"], json!(["prompt", "duration"]));
        let untouched = u.apply("flux", json!({"properties":{"mode":{}}}));
        assert!(untouched["properties"]["mode"].get("x-hidden").is_none());
    }
}

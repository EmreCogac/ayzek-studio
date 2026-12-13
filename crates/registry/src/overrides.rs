// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! `config/model-overrides/*.yml`: koda yalnızca kanonik eşleme/capability override'ları girer (SPEC 12.2).
use ayzek_core::capability::{Capability, CapabilityTraits};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TraitsPatch {
    pub last_frame: Option<bool>,
    pub audio_seconds: Option<(f64, f64)>,
    pub max_reference_images: Option<u32>,
    pub streaming: Option<bool>,
}

impl TraitsPatch {
    pub fn apply(&self, t: &mut CapabilityTraits) {
        if let Some(v) = self.last_frame {
            t.last_frame = v;
        }
        if let Some(v) = self.audio_seconds {
            t.audio_seconds = Some(v);
        }
        if let Some(v) = self.max_reference_images {
            t.max_reference_images = Some(v);
        }
        if let Some(v) = self.streaming {
            t.streaming = v;
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ModelOverride {
    /// `*` joker destekli model adı kalıpları.
    #[serde(rename = "match")]
    pub patterns: Vec<String>,
    pub provider: Option<String>,
    /// Verilirse çıkarılan capability'lerin yerine geçer.
    pub capabilities: Option<Vec<Capability>>,
    #[serde(default)]
    pub add_capabilities: Vec<Capability>,
    pub traits: Option<TraitsPatch>,
    pub quality_tier: Option<String>,
    /// kanonik alan → ham alan adı
    #[serde(default)]
    pub canonical: HashMap<String, String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct OverrideFile {
    #[serde(default)]
    models: Vec<ModelOverride>,
}

#[derive(Debug, Clone, Default)]
pub struct Overrides {
    entries: Vec<ModelOverride>,
}

pub fn glob_match(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let mut pos = 0usize;
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if i == 0 {
            if !text.starts_with(part) {
                return false;
            }
            pos = part.len();
        } else if i == parts.len() - 1 {
            return text.len() >= pos + part.len() && text.ends_with(part);
        } else {
            match text[pos..].find(part) {
                Some(p) => pos += p + part.len(),
                None => return false,
            }
        }
    }
    true
}

impl Overrides {
    pub fn from_yaml_str(s: &str) -> Result<Self, String> {
        let f: OverrideFile = serde_norway::from_str(s).map_err(|e| e.to_string())?;
        Ok(Overrides { entries: f.models })
    }

    /// Dizindeki tüm `.yml/.yaml` dosyalarını (ada göre sıralı) yükler. Dizin yoksa boş döner.
    pub fn load_dir(dir: &Path) -> Result<Self, String> {
        let mut out = Overrides::default();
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
            let o = Overrides::from_yaml_str(&s).map_err(|e| format!("{}: {e}", f.display()))?;
            out.entries.extend(o.entries);
        }
        Ok(out)
    }

    /// Modele uyan override'lar (dosya sırasıyla; sonraki kazanır).
    pub fn for_model(&self, provider: &str, name: &str) -> Vec<&ModelOverride> {
        self.entries
            .iter()
            .filter(|o| {
                o.provider.as_deref().map(|p| p == provider).unwrap_or(true)
                    && o.patterns.iter().any(|p| glob_match(p, name))
            })
            .collect()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_basics() {
        assert!(glob_match("heygen-avatar-*", "heygen-avatar-6-turbo"));
        assert!(glob_match("*-lipsync", "sync-lipsync"));
        assert!(glob_match("a*c*e", "abcde"));
        assert!(!glob_match("heygen-*", "omnihuman-2-0"));
        assert!(glob_match("exact", "exact"));
        assert!(!glob_match("exact", "exact2"));
    }

    #[test]
    fn yaml_loads_and_matches() {
        let y = r#"
models:
  - match: ["heygen-avatar-*"]
    capabilities: [talking_avatar]
    traits: { audio_seconds: [2.0, 60.0] }
    canonical: { audio: audio_url }
  - match: ["grok-imagine-video-1-5-image-to-video"]
    provider: muapi
    traits: { last_frame: true }
"#;
        let o = Overrides::from_yaml_str(y).unwrap();
        assert_eq!(o.for_model("muapi", "heygen-avatar-6").len(), 1);
        assert_eq!(
            o.for_model("fal", "grok-imagine-video-1-5-image-to-video")
                .len(),
            0
        );
        assert_eq!(
            o.for_model("muapi", "grok-imagine-video-1-5-image-to-video")
                .len(),
            1
        );
        let m = o.for_model("muapi", "heygen-avatar-6")[0];
        assert_eq!(m.traits.as_ref().unwrap().audio_seconds, Some((2.0, 60.0)));
    }
}

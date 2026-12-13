// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Render girdi modeli + **doğrulama** (kullanıcı değerleri yalnızca whitelist/aralık kontrolüyle ffmpeg'e gider; ADR-0012).
use crate::proc::MediaError;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const TRANSITIONS: &[&str] = &[
    "none",
    "fade",
    "fadeblack",
    "fadewhite",
    "dissolve",
    "wipeleft",
    "wiperight",
    "slideleft",
    "slideright",
    "smoothleft",
    "circleopen",
    "circleclose",
    "zoomin",
    "pixelize",
];
pub const ASPECTS: &[&str] = &["9:16", "1:1", "16:9", "4:5"];
pub const FITS: &[&str] = &["pad-blur", "pad-color", "crop"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneSpec {
    pub path: PathBuf,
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
    /// Bu sahneden SONRAKİ sahneye geçiş (son sahnede yok sayılır).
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
pub struct OutputSpec {
    #[serde(default = "a169")]
    pub aspect: String,
    /// `pad-blur | pad-color | crop`
    #[serde(default = "fit_blur")]
    pub fit: String,
    /// `pad-color` için `RRGGBB`.
    #[serde(default = "black")]
    pub fit_color: String,
    /// Kısa kenar: 720 | 1080 (önizlemede 480).
    #[serde(default = "h720")]
    pub short_side: u32,
    #[serde(default = "fps30")]
    pub fps: u32,
}

fn a169() -> String {
    "16:9".into()
}
fn fit_blur() -> String {
    "pad-blur".into()
}
fn black() -> String {
    "000000".into()
}
fn h720() -> u32 {
    720
}
fn fps30() -> u32 {
    30
}

impl Default for OutputSpec {
    fn default() -> Self {
        OutputSpec {
            aspect: a169(),
            fit: fit_blur(),
            fit_color: black(),
            short_side: 720,
            fps: 30,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MusicSpec {
    pub path: PathBuf,
    #[serde(default = "mvol")]
    pub volume: f64,
    #[serde(default)]
    pub fade_in_ms: i64,
    #[serde(default)]
    pub fade_out_ms: i64,
    /// Konuşma varken müziği kıs (sidechain).
    #[serde(default)]
    pub ducking: bool,
}

fn mvol() -> f64 {
    0.3
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OverlaySpec {
    Text {
        text: String,
        start_ms: i64,
        end_ms: i64,
        /// top | center | bottom
        #[serde(default = "bottom")]
        position: String,
        /// Yükseklik yüzdesi olarak yazı boyu (2–12).
        #[serde(default = "tsize")]
        size_pct: f64,
        #[serde(default = "white")]
        color: String,
    },
    Logo {
        path: PathBuf,
        start_ms: i64,
        end_ms: i64,
        /// tl | tr | bl | br
        #[serde(default = "br")]
        position: String,
        /// Genişlik yüzdesi (3–40).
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
pub struct RenderSpec {
    pub scenes: Vec<SceneSpec>,
    #[serde(default)]
    pub output: OutputSpec,
    #[serde(default)]
    pub music: Option<MusicSpec>,
    #[serde(default)]
    pub overlays: Vec<OverlaySpec>,
    /// Önizleme: 480p, ultrafast.
    #[serde(default)]
    pub preview: bool,
}

fn range(name: &str, v: f64, min: f64, max: f64) -> Result<(), MediaError> {
    crate::proc::check_range(name, v, min, max).map(|_| ())
}

fn is_hex6(s: &str) -> bool {
    s.len() == 6 && s.chars().all(|c| c.is_ascii_hexdigit())
}

impl RenderSpec {
    /// Tüm kullanıcı kaynaklı değerleri doğrular. Geçersizse `MediaError::Invalid`.
    pub fn validate(&self) -> Result<(), MediaError> {
        if self.scenes.is_empty() {
            return Err(MediaError::Invalid("en az bir sahne gerekli".into()));
        }
        if self.scenes.len() > 60 {
            return Err(MediaError::Invalid("en fazla 60 sahne".into()));
        }
        for (i, s) in self.scenes.iter().enumerate() {
            range(&format!("sahne {} hızı", i + 1), s.speed, 0.5, 2.0)?;
            range(&format!("sahne {} ses seviyesi", i + 1), s.volume, 0.0, 2.0)?;
            range(
                &format!("sahne {} kırpma başı", i + 1),
                s.trim_in_ms as f64,
                0.0,
                86_400_000.0,
            )?;
            if let Some(o) = s.trim_out_ms {
                range(
                    &format!("sahne {} kırpma sonu", i + 1),
                    o as f64,
                    1.0,
                    86_400_000.0,
                )?;
                if o <= s.trim_in_ms {
                    return Err(MediaError::Invalid(format!(
                        "sahne {}: kırpma sonu başından büyük olmalı",
                        i + 1
                    )));
                }
            }
            crate::proc::check_whitelist("geçiş", &s.transition, TRANSITIONS)?;
            if s.transition != "none" && i + 1 < self.scenes.len() {
                range("geçiş süresi (ms)", s.transition_ms as f64, 200.0, 1500.0)?;
            }
        }
        crate::proc::check_whitelist("oran", &self.output.aspect, ASPECTS)?;
        crate::proc::check_whitelist("sığdırma", &self.output.fit, FITS)?;
        if !matches!(self.output.short_side, 480 | 720 | 1080) {
            return Err(MediaError::Invalid("çözünürlük 480/720/1080 olmalı".into()));
        }
        if !matches!(self.output.fps, 24 | 25 | 30 | 60) {
            return Err(MediaError::Invalid("fps 24/25/30/60 olmalı".into()));
        }
        if !is_hex6(&self.output.fit_color) {
            return Err(MediaError::Invalid("dolgu rengi RRGGBB olmalı".into()));
        }
        if let Some(m) = &self.music {
            range("müzik ses seviyesi", m.volume, 0.0, 2.0)?;
            range("müzik fade-in (ms)", m.fade_in_ms as f64, 0.0, 30_000.0)?;
            range("müzik fade-out (ms)", m.fade_out_ms as f64, 0.0, 30_000.0)?;
        }
        if self.overlays.len() > 20 {
            return Err(MediaError::Invalid("en fazla 20 katman".into()));
        }
        for o in &self.overlays {
            match o {
                OverlaySpec::Text {
                    text,
                    start_ms,
                    end_ms,
                    position,
                    size_pct,
                    color,
                } => {
                    if text.chars().count() > 300 {
                        return Err(MediaError::Invalid(
                            "metin katmanı en fazla 300 karakter".into(),
                        ));
                    }
                    crate::proc::check_whitelist(
                        "metin konumu",
                        position,
                        &["top", "center", "bottom"],
                    )?;
                    range("yazı boyu (%)", *size_pct, 2.0, 12.0)?;
                    if !is_hex6(color) {
                        return Err(MediaError::Invalid("yazı rengi RRGGBB olmalı".into()));
                    }
                    range("katman başlangıcı", *start_ms as f64, 0.0, 86_400_000.0)?;
                    range("katman bitişi", *end_ms as f64, 1.0, 86_400_000.0)?;
                }
                OverlaySpec::Logo {
                    start_ms,
                    end_ms,
                    position,
                    width_pct,
                    ..
                } => {
                    crate::proc::check_whitelist(
                        "logo konumu",
                        position,
                        &["tl", "tr", "bl", "br"],
                    )?;
                    range("logo genişliği (%)", *width_pct, 3.0, 40.0)?;
                    range("katman başlangıcı", *start_ms as f64, 0.0, 86_400_000.0)?;
                    range("katman bitişi", *end_ms as f64, 1.0, 86_400_000.0)?;
                }
            }
        }
        Ok(())
    }

    /// Çıktı piksel boyutu (çift sayılar).
    pub fn dims(&self) -> (u32, u32) {
        output_dims(
            &self.output.aspect,
            if self.preview {
                480
            } else {
                self.output.short_side
            },
        )
    }
}

/// `short_side` kısa kenar olacak şekilde (genişlik, yükseklik).
pub fn output_dims(aspect: &str, short: u32) -> (u32, u32) {
    let even = |v: f64| ((v / 2.0).round() as u32) * 2;
    match aspect {
        "9:16" => (short, even(short as f64 * 16.0 / 9.0)),
        "4:5" => (short, even(short as f64 * 5.0 / 4.0)),
        "1:1" => (short, short),
        _ => (even(short as f64 * 16.0 / 9.0), short),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene() -> SceneSpec {
        SceneSpec {
            path: "a.mp4".into(),
            trim_in_ms: 0,
            trim_out_ms: None,
            reverse: false,
            speed: 1.0,
            volume: 1.0,
            muted: false,
            transition: "none".into(),
            transition_ms: 0,
        }
    }
    fn spec(scenes: Vec<SceneSpec>) -> RenderSpec {
        RenderSpec {
            scenes,
            output: OutputSpec::default(),
            music: None,
            overlays: vec![],
            preview: false,
        }
    }

    #[test]
    fn dims_are_even_and_match_aspect() {
        assert_eq!(output_dims("16:9", 720), (1280, 720));
        assert_eq!(output_dims("9:16", 720), (720, 1280));
        assert_eq!(output_dims("1:1", 1080), (1080, 1080));
        assert_eq!(output_dims("4:5", 720), (720, 900));
        assert_eq!(output_dims("16:9", 480), (854, 480));
    }

    #[test]
    fn valid_spec_passes_and_empty_fails() {
        assert!(spec(vec![scene()]).validate().is_ok());
        assert!(spec(vec![]).validate().is_err());
    }

    #[test]
    fn rejects_out_of_range_and_non_whitelisted_values() {
        let mut s = scene();
        s.speed = 3.0;
        assert!(spec(vec![s]).validate().is_err());
        let mut s = scene();
        s.transition = "fade;rm".into();
        assert!(spec(vec![s.clone(), scene()]).validate().is_err());
        s.transition = "dissolve".into();
        s.transition_ms = 50;
        assert!(
            spec(vec![s.clone(), scene()]).validate().is_err(),
            "geçiş 200 ms altı"
        );
        s.transition_ms = 500;
        assert!(spec(vec![s, scene()]).validate().is_ok());
        let mut sp = spec(vec![scene()]);
        sp.output.aspect = "7:3".into();
        assert!(sp.validate().is_err());
        let mut sp = spec(vec![scene()]);
        sp.output.fit_color = "red;".into();
        assert!(sp.validate().is_err());
        let mut s = scene();
        s.trim_in_ms = 5000;
        s.trim_out_ms = Some(4000);
        assert!(spec(vec![s]).validate().is_err());
    }

    #[test]
    fn overlay_validation() {
        let mut sp = spec(vec![scene()]);
        sp.overlays = vec![OverlaySpec::Text {
            text: "x".into(),
            start_ms: 0,
            end_ms: 1000,
            position: "middle".into(),
            size_pct: 5.0,
            color: "FFFFFF".into(),
        }];
        assert!(sp.validate().is_err());
        sp.overlays = vec![OverlaySpec::Text {
            text: "merhaba".into(),
            start_ms: 0,
            end_ms: 1000,
            position: "top".into(),
            size_pct: 5.0,
            color: "FFFFFF".into(),
        }];
        assert!(sp.validate().is_ok());
    }
}

// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Kanonik parametre adları (SPEC 2.3). Üst seviye akışlar (avatar, editör) yalnızca bunları kullanır.
use serde::{Deserialize, Serialize};

pub const PROMPT: &str = "prompt";
pub const NEGATIVE_PROMPT: &str = "negative_prompt";
pub const IMAGE: &str = "image";
pub const IMAGES: &str = "images";
pub const LAST_FRAME: &str = "last_frame";
pub const VIDEO: &str = "video";
pub const AUDIO: &str = "audio";
pub const ASPECT_RATIO: &str = "aspect_ratio";
pub const RESOLUTION: &str = "resolution";
pub const DURATION_S: &str = "duration_s";
pub const SEED: &str = "seed";
pub const GENERATE_AUDIO: &str = "generate_audio";
pub const TEXT: &str = "text";
pub const VOICE: &str = "voice";

/// Medya alanlarının kanonik rolleri (formda doğru alanı bulmak için).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CanonicalRole {
    Image,
    Images,
    LastFrame,
    Video,
    Audio,
}

impl CanonicalRole {
    pub fn canonical_name(self) -> &'static str {
        match self {
            CanonicalRole::Image => IMAGE,
            CanonicalRole::Images => IMAGES,
            CanonicalRole::LastFrame => LAST_FRAME,
            CanonicalRole::Video => VIDEO,
            CanonicalRole::Audio => AUDIO,
        }
    }
}

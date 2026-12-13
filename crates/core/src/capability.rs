// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Sağlayıcıdan bağımsız iç yetenek taksonomisi (SPEC 2.3). Düz enum; ek özellikler [`CapabilityTraits`]'tedir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    TextToImage,
    ImageEdit,
    ImageReference,
    Upscale,
    BackgroundRemove,
    FaceSwap,
    TextToVideo,
    ImageToVideo,
    ReferenceToVideo,
    VideoExtend,
    VideoEdit,
    Lipsync,
    TalkingAvatar,
    Tts,
    VoiceClone,
    Music,
    Sfx,
    SpeechToText,
    Dubbing,
    ThreeD,
    Llm,
    LoraTraining,
    Moderation,
    Other,
}

impl Capability {
    pub const ALL: [Capability; 24] = [
        Capability::TextToImage,
        Capability::ImageEdit,
        Capability::ImageReference,
        Capability::Upscale,
        Capability::BackgroundRemove,
        Capability::FaceSwap,
        Capability::TextToVideo,
        Capability::ImageToVideo,
        Capability::ReferenceToVideo,
        Capability::VideoExtend,
        Capability::VideoEdit,
        Capability::Lipsync,
        Capability::TalkingAvatar,
        Capability::Tts,
        Capability::VoiceClone,
        Capability::Music,
        Capability::Sfx,
        Capability::SpeechToText,
        Capability::Dubbing,
        Capability::ThreeD,
        Capability::Llm,
        Capability::LoraTraining,
        Capability::Moderation,
        Capability::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Capability::TextToImage => "text_to_image",
            Capability::ImageEdit => "image_edit",
            Capability::ImageReference => "image_reference",
            Capability::Upscale => "upscale",
            Capability::BackgroundRemove => "background_remove",
            Capability::FaceSwap => "face_swap",
            Capability::TextToVideo => "text_to_video",
            Capability::ImageToVideo => "image_to_video",
            Capability::ReferenceToVideo => "reference_to_video",
            Capability::VideoExtend => "video_extend",
            Capability::VideoEdit => "video_edit",
            Capability::Lipsync => "lipsync",
            Capability::TalkingAvatar => "talking_avatar",
            Capability::Tts => "tts",
            Capability::VoiceClone => "voice_clone",
            Capability::Music => "music",
            Capability::Sfx => "sfx",
            Capability::SpeechToText => "speech_to_text",
            Capability::Dubbing => "dubbing",
            Capability::ThreeD => "three_d",
            Capability::Llm => "llm",
            Capability::LoraTraining => "lora_training",
            Capability::Moderation => "moderation",
            Capability::Other => "other",
        }
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Capability {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Capability::ALL
            .iter()
            .copied()
            .find(|c| c.as_str() == s)
            .ok_or_else(|| format!("bilinmeyen capability: {s}"))
    }
}

/// Capability'ye eşlik eden, şemadan türetilen/YAML ile ezilen özellikler.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CapabilityTraits {
    /// `ImageToVideo`: bitiş karesi (`last_image`) desteği.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub last_frame: bool,
    /// Girdi ses süresi sınırı (saniye) — konuşan avatar/lipsync modelleri.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_seconds: Option<(f64, f64)>,
    /// Referans görsel sayısı üst sınırı.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_reference_images: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub streaming: bool,
}

/// Kalite katmanı (SPEC 1.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityTier {
    Best,
    Balanced,
    Fast,
    Budget,
    Unknown,
}

impl QualityTier {
    pub fn as_str(self) -> &'static str {
        match self {
            QualityTier::Best => "best",
            QualityTier::Balanced => "balanced",
            QualityTier::Fast => "fast",
            QualityTier::Budget => "budget",
            QualityTier::Unknown => "unknown",
        }
    }
    pub fn parse(s: &str) -> QualityTier {
        match s.to_ascii_lowercase().as_str() {
            "best" => QualityTier::Best,
            "balanced" => QualityTier::Balanced,
            "fast" => QualityTier::Fast,
            "budget" => QualityTier::Budget,
            _ => QualityTier::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip_all() {
        for c in Capability::ALL {
            assert_eq!(c.as_str().parse::<Capability>().unwrap(), c);
            assert_eq!(
                serde_json::to_string(&c).unwrap(),
                format!("\"{}\"", c.as_str())
            );
        }
    }
}

// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Kategori + girdi alanları + override'lardan capability, trait ve kalite katmanı çıkarımı (ADR-0003 §3.3–3.4).
use crate::overrides::ModelOverride;
use ayzek_core::capability::{Capability, CapabilityTraits, QualityTier};
use ayzek_core::provider::ModelSummary;

const IMAGE_FIELDS: &[&str] = &[
    "image_url",
    "images_list",
    "image",
    "image_urls",
    "input_image",
    "first_frame_image",
    "start_image_url",
    "reference_images",
    "init_image_url",
];
const LAST_FRAME_FIELDS: &[&str] = &[
    "last_image",
    "last_frame",
    "end_image_url",
    "last_frame_image",
    "tail_image_url",
    "end_image",
];
const AUDIO_FIELDS: &[&str] = &["audio_url", "audio", "voice_url", "audio_file"];
const VIDEO_FIELDS: &[&str] = &["video_url", "video", "input_video", "video_file"];

fn has_any(fields: &[String], set: &[&str]) -> bool {
    fields.iter().any(|f| set.contains(&f.as_str()))
}

fn name_has(name: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| name.contains(n))
}

pub struct Inferred {
    pub capabilities: Vec<Capability>,
    pub traits: CapabilityTraits,
    pub tier: QualityTier,
    pub tier_source: &'static str,
}

/// Çıkarım: kategori → girdi alanları → ad sezgisi. Sonuç boş kalmaz (`Other`).
pub fn infer_capabilities(m: &ModelSummary) -> (Vec<Capability>, CapabilityTraits) {
    use Capability::*;
    let name = m.name.to_ascii_lowercase();
    let cat = m.category.to_ascii_lowercase();
    let f = &m.input_fields;
    let mut caps: Vec<Capability> = Vec::new();
    let mut traits = CapabilityTraits::default();

    if name_has(&name, &["moderate"]) {
        caps.push(Moderation);
    }
    if name_has(
        &name,
        &[
            "whisper",
            "transcri",
            "speech-to-text",
            "-stt",
            "ai-captions",
        ],
    ) {
        caps.push(SpeechToText);
    }
    if name_has(&name, &["lora-train", "trainer", "-train"]) || cat == "training" {
        caps.push(LoraTraining);
    }
    if name_has(&name, &["upscal"]) {
        caps.push(Upscale);
    }
    if name_has(
        &name,
        &["remove-background", "background-remov", "bg-remov", "rembg"],
    ) {
        caps.push(BackgroundRemove);
    }
    if name_has(&name, &["face-swap", "faceswap"]) {
        caps.push(FaceSwap);
    }
    if caps.is_empty() {
        match cat.as_str() {
            "text to image" => caps.push(TextToImage),
            "image to image" => {
                caps.push(ImageEdit);
                if name_has(
                    &name,
                    &["character", "reference", "subject", "soul", "omni"],
                ) {
                    caps.push(ImageReference);
                }
            }
            "lora support" => caps.push(if has_any(f, IMAGE_FIELDS) {
                ImageEdit
            } else {
                TextToImage
            }),
            "text to video" => caps.push(TextToVideo),
            "image to video" => {
                if name_has(
                    &name,
                    &["reference-to-video", "omni-reference", "reference"],
                ) {
                    caps.push(ReferenceToVideo);
                } else if name_has(&name, &["extend"]) {
                    caps.push(VideoExtend);
                } else {
                    caps.push(ImageToVideo);
                }
            }
            "video to video" => {
                if name_has(&name, &["lipsync", "lip-sync"]) {
                    caps.push(Lipsync);
                } else if name_has(&name, &["translate", "dub"]) {
                    caps.push(Dubbing);
                } else if name_has(&name, &["extend"]) {
                    caps.push(VideoExtend);
                } else {
                    caps.push(VideoEdit);
                }
            }
            "audio to video" => {
                if name_has(&name, &["lipsync", "lip-sync"])
                    || (has_any(f, VIDEO_FIELDS) && has_any(f, AUDIO_FIELDS))
                {
                    caps.push(Lipsync);
                } else {
                    caps.push(TalkingAvatar);
                }
            }
            "text to audio" => {
                if name_has(&name, &["voice-clone", "clone"]) {
                    caps.push(VoiceClone);
                } else if name_has(&name, &["music", "suno", "lyria", "song"]) {
                    caps.push(Music);
                } else if name_has(&name, &["sfx", "mmaudio", "sound-effect"]) {
                    caps.push(Sfx);
                } else {
                    caps.push(Tts);
                }
            }
            "audio to audio" | "video to audio" => {
                if name_has(&name, &["dub", "translat"]) {
                    caps.push(Dubbing);
                } else {
                    caps.push(Sfx);
                }
            }
            "text to text" => caps.push(Llm),
            "image to 3d" | "text to 3d" => caps.push(ThreeD),
            _ => caps.push(Other),
        }
    }
    if caps.contains(&ImageToVideo) && has_any(f, LAST_FRAME_FIELDS) {
        traits.last_frame = true;
    }
    if caps.contains(&Llm) {
        traits.streaming = true;
    }
    caps.sort();
    caps.dedup();
    (caps, traits)
}

/// Ad sezgisiyle kalite katmanı (yalnızca ipucu yokken).
pub fn tier_from_name(name: &str) -> QualityTier {
    let n = name.to_ascii_lowercase();
    if name_has(&n, &["-pro", "ultra", "master", "-max", "flagship"]) {
        QualityTier::Best
    } else if name_has(
        &n,
        &["turbo", "fast", "schnell", "klein", "lite", "flash", "mini"],
    ) {
        QualityTier::Fast
    } else if name_has(&n, &["standard", "-dev", "balanced"]) {
        QualityTier::Balanced
    } else if name_has(&n, &["budget", "cheap", "-basic"]) {
        QualityTier::Budget
    } else {
        QualityTier::Unknown
    }
}

/// Tam çıkarım: ipucu → ad sezgisi → override. `overrides` dosya sırasıyla uygulanır.
pub fn infer(m: &ModelSummary, hint: Option<&str>, overrides: &[&ModelOverride]) -> Inferred {
    let (mut capabilities, mut traits) = infer_capabilities(m);
    let (mut tier, mut tier_source) = match hint.map(QualityTier::parse) {
        Some(t) if t != QualityTier::Unknown => (t, "provider"),
        _ => match tier_from_name(&m.name) {
            QualityTier::Unknown => (QualityTier::Unknown, "none"),
            t => (t, "name"),
        },
    };
    for o in overrides {
        if let Some(c) = &o.capabilities {
            capabilities = c.clone();
        }
        for c in &o.add_capabilities {
            if !capabilities.contains(c) {
                capabilities.push(*c);
            }
        }
        if let Some(t) = &o.traits {
            t.apply(&mut traits);
        }
        if let Some(q) = &o.quality_tier {
            tier = QualityTier::parse(q);
            tier_source = "override";
        }
    }
    capabilities.sort();
    capabilities.dedup();
    Inferred {
        capabilities,
        traits,
        tier,
        tier_source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(name: &str, cat: &str, fields: &[&str]) -> ModelSummary {
        ModelSummary {
            name: name.into(),
            category: cat.into(),
            input_fields: fields.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn grok_i2v_has_last_frame() {
        let (c, t) = infer_capabilities(&m(
            "grok-imagine-video-1-5-image-to-video",
            "Image to Video",
            &["prompt", "image_url", "last_image"],
        ));
        assert_eq!(c, vec![Capability::ImageToVideo]);
        assert!(t.last_frame);
        let (_, t) = infer_capabilities(&m(
            "grok-imagine-image-to-video",
            "Image to Video",
            &["prompt", "images_list"],
        ));
        assert!(!t.last_frame);
    }

    #[test]
    fn avatar_lipsync_and_audio_models() {
        assert_eq!(
            infer_capabilities(&m(
                "omnihuman-2-0",
                "Audio to Video",
                &["image_url", "audio_url"]
            ))
            .0,
            vec![Capability::TalkingAvatar]
        );
        assert_eq!(
            infer_capabilities(&m(
                "sync-lipsync",
                "Video to Video",
                &["video_url", "audio_url"]
            ))
            .0,
            vec![Capability::Lipsync]
        );
        assert_eq!(
            infer_capabilities(&m("suno-voice-clone", "Text to Audio", &["audio_url"])).0,
            vec![Capability::VoiceClone]
        );
        assert_eq!(
            infer_capabilities(&m("elevenlabs-v4", "Text to Audio", &["text"])).0,
            vec![Capability::Tts]
        );
        assert_eq!(
            infer_capabilities(&m("moderate-image", "other", &["image_url"])).0,
            vec![Capability::Moderation]
        );
        assert_eq!(
            infer_capabilities(&m("openai-whisper", "Audio to Audio", &["audio_url"])).0,
            vec![Capability::SpeechToText]
        );
        assert_eq!(
            infer_capabilities(&m("gpt-5", "Text to Text", &["prompt"])).0,
            vec![Capability::Llm]
        );
        assert_eq!(
            infer_capabilities(&m("grok-imagine-extend", "Video to Video", &["video_url"])).0,
            vec![Capability::VideoExtend]
        );
        assert_eq!(
            infer_capabilities(&m(
                "kling-o1-reference-to-video",
                "Image to Video",
                &["images_list"]
            ))
            .0,
            vec![Capability::ReferenceToVideo]
        );
        assert_eq!(
            infer_capabilities(&m("flux-dev-lora-trainer", "Training", &[])).0,
            vec![Capability::LoraTraining]
        );
    }

    #[test]
    fn override_wins_over_inference() {
        let ov = ModelOverride {
            patterns: vec!["x".into()],
            capabilities: Some(vec![Capability::TalkingAvatar]),
            quality_tier: Some("best".into()),
            ..Default::default()
        };
        let r = infer(&m("heygen-avatar-6", "Audio to Video", &[]), None, &[&ov]);
        assert_eq!(r.capabilities, vec![Capability::TalkingAvatar]);
        assert_eq!((r.tier, r.tier_source), (QualityTier::Best, "override"));
    }

    #[test]
    fn tier_precedence_hint_then_name() {
        let r = infer(&m("flux-pro", "Text to Image", &[]), Some("balanced"), &[]);
        assert_eq!((r.tier, r.tier_source), (QualityTier::Balanced, "provider"));
        let r = infer(&m("flux-schnell", "Text to Image", &[]), None, &[]);
        assert_eq!((r.tier, r.tier_source), (QualityTier::Fast, "name"));
        let r = infer(&m("something", "Text to Image", &[]), None, &[]);
        assert_eq!(r.tier, QualityTier::Unknown);
    }
}

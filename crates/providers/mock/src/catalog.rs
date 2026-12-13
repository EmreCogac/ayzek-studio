// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Mock sağlayıcının kataloğu: muapi'nin gerçek şema biçimini (normalize edilmiş) taklit eder.
use ayzek_core::provider::{ModelDescriptor, ModelSummary};
use ayzek_core::Usd;
use serde_json::{json, Value};

fn m(
    name: &str,
    category: &str,
    cost: f64,
    dynamic: bool,
    props: Vec<(&str, Value)>,
    required: &[&str],
) -> ModelDescriptor {
    let mut properties = serde_json::Map::new();
    let mut order = Vec::new();
    for (k, v) in props {
        order.push(json!(k));
        properties.insert(k.to_string(), v);
    }
    let fields: Vec<String> = order
        .iter()
        .map(|o| o.as_str().unwrap().to_string())
        .collect();
    let form = json!({"type":"object","properties":properties,"required":required,"x-order":order});
    ModelDescriptor {
        summary: ModelSummary {
            name: name.into(),
            description: format!("Mock model: {name}"),
            category: category.into(),
            family: "mock".into(),
            group_of: "mock".into(),
            list_cost: Some(Usd::from_f64(cost)),
            dynamic_pricing: dynamic,
            estimate_supported: true,
            endpoint: format!("/api/v1/{name}"),
            input_fields: fields,
            required_fields: required.iter().map(|s| s.to_string()).collect(),
            enabled: true,
            coming_soon: false,
            quality_hint: None,
            raw: json!({"name": name, "category": category, "cost": cost}),
        },
        raw_schema: json!({"input_data": {"properties": form["properties"], "required": required}}),
        output_schema: json!({"type":"object"}),
        form_schema: form,
    }
}

fn s(title: &str) -> Value {
    json!({"type":"string","title":title})
}
fn img(title: &str) -> Value {
    json!({"type":"string","title":title,"x-field":"image"})
}

pub fn mock_models() -> Vec<ModelDescriptor> {
    let ratio = json!({"type":"string","title":"Aspect Ratio","enum":["16:9","9:16","1:1"],"default":"16:9"});
    let res = json!({"type":"string","title":"Resolution","enum":["480p","720p","1080p"],"default":"480p"});
    let dur =
        json!({"type":"integer","title":"Duration (seconds)","minimum":1,"maximum":15,"default":5});
    let mut v = vec![
        m(
            "mock-t2i",
            "Text to Image",
            0.01,
            false,
            vec![
                ("prompt", s("Prompt")),
                ("aspect_ratio", ratio.clone()),
                ("seed", json!({"type":"integer","title":"Seed"})),
            ],
            &["prompt"],
        ),
        m(
            "mock-i2v",
            "Image to Video",
            0.1,
            true,
            vec![
                ("prompt", s("Prompt")),
                ("image_url", img("Image URL")),
                ("last_image", img("Last Frame Image URL")),
                ("aspect_ratio", ratio.clone()),
                ("resolution", res.clone()),
                ("duration", dur.clone()),
                (
                    "generate_audio",
                    json!({"type":"boolean","title":"Generate Audio","default":true}),
                ),
            ],
            &["image_url"],
        ),
        m(
            "mock-i2v-legacy",
            "Image to Video",
            0.15,
            true,
            vec![
                ("prompt", s("Prompt")),
                (
                    "images_list",
                    json!({"type":"array","title":"Images","items":{"type":"string"},"maxItems":7,"x-field":"images"}),
                ),
                ("aspect_ratio", ratio.clone()),
                ("duration", dur.clone()),
            ],
            &["prompt", "images_list"],
        ),
        m(
            "mock-reference-to-video",
            "Image to Video",
            0.2,
            true,
            vec![
                ("prompt", s("Prompt")),
                (
                    "images_list",
                    json!({"type":"array","title":"Reference images","items":{"type":"string"},"maxItems":4,"x-field":"images"}),
                ),
                ("duration", dur.clone()),
            ],
            &["prompt", "images_list"],
        ),
        m(
            "mock-extend",
            "Video to Video",
            0.05,
            false,
            vec![
                (
                    "video_url",
                    json!({"type":"string","title":"Video","x-field":"video"}),
                ),
                ("prompt", s("Prompt")),
                ("duration", dur.clone()),
            ],
            &["video_url"],
        ),
        m(
            "mock-tts",
            "Text to Audio",
            0.002,
            true,
            vec![
                ("text", s("Text")),
                ("voice", s("Voice")),
                (
                    "speed",
                    json!({"type":"number","title":"Speed","minimum":0.5,"maximum":2.0,"default":1.0}),
                ),
            ],
            &["text"],
        ),
        m(
            "mock-voice-clone",
            "Text to Audio",
            0.1,
            false,
            vec![
                (
                    "audio_url",
                    json!({"type":"string","title":"Sample","x-field":"audio"}),
                ),
                ("voice_name", s("Name")),
            ],
            &["audio_url"],
        ),
        m(
            "mock-talking-avatar",
            "Audio to Video",
            0.5,
            true,
            vec![
                ("image_url", img("Portrait")),
                (
                    "audio_url",
                    json!({"type":"string","title":"Audio","x-field":"audio"}),
                ),
                ("prompt", s("Prompt")),
                ("resolution", res.clone()),
            ],
            &["image_url", "audio_url"],
        ),
        m(
            "mock-lipsync",
            "Video to Video",
            0.2,
            true,
            vec![
                (
                    "video_url",
                    json!({"type":"string","title":"Video","x-field":"video"}),
                ),
                (
                    "audio_url",
                    json!({"type":"string","title":"Audio","x-field":"audio"}),
                ),
            ],
            &["video_url", "audio_url"],
        ),
        m(
            "mock-video-translate",
            "Video to Video",
            0.2,
            true,
            vec![
                (
                    "video_url",
                    json!({"type":"string","title":"Video","x-field":"video"}),
                ),
                ("target_language", s("Target language")),
            ],
            &["video_url", "target_language"],
        ),
        m(
            "mock-character-reference",
            "Image to Image",
            0.01,
            false,
            vec![
                ("prompt", s("Prompt")),
                (
                    "images_list",
                    json!({"type":"array","title":"Reference images","items":{"type":"string"},"maxItems":4,"x-field":"images"}),
                ),
            ],
            &["prompt", "images_list"],
        ),
        m(
            "mock-lora-train",
            "Training",
            2.0,
            false,
            vec![
                (
                    "images_list",
                    json!({"type":"array","title":"Images","items":{"type":"string"},"maxItems":20,"x-field":"images"}),
                ),
                ("trigger_word", s("Trigger")),
            ],
            &["images_list"],
        ),
        m(
            "mock-whisper",
            "Audio to Audio",
            0.001,
            false,
            vec![(
                "audio_url",
                json!({"type":"string","title":"Audio","x-field":"audio"}),
            )],
            &["audio_url"],
        ),
        m(
            "mock-moderate-image",
            "other",
            0.001,
            false,
            vec![("image_url", img("Image"))],
            &["image_url"],
        ),
        m(
            "mock-moderate-text",
            "other",
            0.001,
            false,
            vec![("text", s("Text"))],
            &["text"],
        ),
        m(
            "mock-llm",
            "Text to Text",
            0.001,
            false,
            vec![("prompt", s("Prompt"))],
            &["prompt"],
        ),
    ];
    // bir "yakında" modeli: listelenir ama gönderilemez
    let mut soon = m(
        "mock-soon",
        "Text to Video",
        1.0,
        false,
        vec![("prompt", s("Prompt"))],
        &["prompt"],
    );
    soon.summary.coming_soon = true;
    v.push(soon);
    v
}

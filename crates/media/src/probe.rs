// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use crate::proc::{ffprobe_bin, os, path_arg, run, MediaError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MediaInfo {
    pub duration_ms: Option<i64>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub fps: Option<f64>,
    pub has_video: bool,
    pub has_audio: bool,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub sample_rate: Option<i32>,
    pub format_name: Option<String>,
    /// Görsel dosyası mı (tek kare, süresi yok)?
    pub is_image: bool,
}

pub async fn probe(path: &Path) -> Result<MediaInfo, MediaError> {
    let args = vec![
        os("-v"),
        os("error"),
        os("-print_format"),
        os("json"),
        os("-show_format"),
        os("-show_streams"),
        path_arg(path),
    ];
    let out = run(&ffprobe_bin(), &args, Duration::from_secs(60)).await?;
    parse_probe(&out.stdout)
}

pub fn parse_probe(json: &[u8]) -> Result<MediaInfo, MediaError> {
    let v: Value = serde_json::from_slice(json).map_err(|e| MediaError::Parse(e.to_string()))?;
    let mut info = MediaInfo::default();
    let streams = v
        .get("streams")
        .and_then(|s| s.as_array())
        .cloned()
        .unwrap_or_default();
    for s in &streams {
        match s.get("codec_type").and_then(|x| x.as_str()) {
            Some("video") if !info.has_video => {
                // Kapak resmi gibi "attached_pic" akışlarını yok say
                if s.pointer("/disposition/attached_pic")
                    .and_then(|x| x.as_i64())
                    == Some(1)
                {
                    continue;
                }
                info.has_video = true;
                info.width = s.get("width").and_then(|x| x.as_i64()).map(|x| x as i32);
                info.height = s.get("height").and_then(|x| x.as_i64()).map(|x| x as i32);
                info.video_codec = s
                    .get("codec_name")
                    .and_then(|x| x.as_str())
                    .map(String::from);
                info.fps = s
                    .get("avg_frame_rate")
                    .and_then(|x| x.as_str())
                    .and_then(parse_rate)
                    .or_else(|| {
                        s.get("r_frame_rate")
                            .and_then(|x| x.as_str())
                            .and_then(parse_rate)
                    });
            }
            Some("audio") if !info.has_audio => {
                info.has_audio = true;
                info.audio_codec = s
                    .get("codec_name")
                    .and_then(|x| x.as_str())
                    .map(String::from);
                info.sample_rate = s
                    .get("sample_rate")
                    .and_then(|x| x.as_str())
                    .and_then(|x| x.parse().ok());
            }
            _ => {}
        }
    }
    info.format_name = v
        .pointer("/format/format_name")
        .and_then(|x| x.as_str())
        .map(String::from);
    let dur = v
        .pointer("/format/duration")
        .and_then(|x| x.as_str())
        .and_then(|x| x.parse::<f64>().ok())
        .or_else(|| {
            streams.iter().find_map(|s| {
                s.get("duration")
                    .and_then(|d| d.as_str())
                    .and_then(|d| d.parse::<f64>().ok())
            })
        });
    info.duration_ms = dur
        .filter(|d| d.is_finite() && *d >= 0.0)
        .map(|d| (d * 1000.0).round() as i64);
    let fmt = info.format_name.clone().unwrap_or_default();
    info.is_image = info.has_video
        && !info.has_audio
        && (fmt.contains("image2")
            || fmt.contains("png_pipe")
            || fmt.contains("jpeg_pipe")
            || fmt.contains("webp_pipe")
            || fmt.contains("gif") && info.duration_ms.unwrap_or(0) == 0);
    if info.is_image {
        info.duration_ms = None;
        info.fps = None;
    }
    Ok(info)
}

fn parse_rate(s: &str) -> Option<f64> {
    let (a, b) = s.split_once('/')?;
    let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
    if b == 0.0 || a == 0.0 {
        None
    } else {
        Some(a / b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_video_with_audio() {
        let j = br#"{"streams":[{"codec_type":"video","codec_name":"h264","width":1280,"height":720,"avg_frame_rate":"30/1"},
        {"codec_type":"audio","codec_name":"aac","sample_rate":"48000"}],"format":{"format_name":"mov,mp4","duration":"5.040000"}}"#;
        let i = parse_probe(j).unwrap();
        assert_eq!(
            (i.width, i.height, i.fps),
            (Some(1280), Some(720), Some(30.0))
        );
        assert!(i.has_audio && i.has_video && !i.is_image);
        assert_eq!(i.duration_ms, Some(5040));
        assert_eq!(i.sample_rate, Some(48000));
    }

    #[test]
    fn detects_png_image() {
        let j = br#"{"streams":[{"codec_type":"video","codec_name":"png","width":64,"height":64,"avg_frame_rate":"0/0"}],"format":{"format_name":"png_pipe","duration":"0.04"}}"#;
        let i = parse_probe(j).unwrap();
        assert!(i.is_image);
        assert_eq!(i.duration_ms, None);
    }
}

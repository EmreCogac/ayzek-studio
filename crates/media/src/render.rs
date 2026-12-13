// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Sahne editörü render hattı (SPEC 7, ADR-0012): normalize → (concat | xfade+acrossfade) → müzik/ducking → katmanlar → kodlama.
use crate::offsets::{plan, scene_duration_ms, secs, Timeline};
use crate::probe::{probe, MediaInfo};
use crate::proc::{ffmpeg, ffmpeg_progress, os, path_arg, MediaError};
use crate::spec::{MusicSpec, OverlaySpec, RenderSpec, SceneSpec};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub struct RenderOutput {
    pub duration_ms: i64,
    pub width: u32,
    pub height: u32,
    /// Plan: sahne süreleri, etkin geçişler.
    pub timeline_total_ms: i64,
}

const ENC_TIMEOUT: Duration = Duration::from_secs(3600);

/// `atempo` yalnızca 0.5–2.0 kabul eder; aralık dışı için zincir (savunma — doğrulama zaten 0.5–2.0 ister).
pub fn atempo_chain(speed: f64) -> String {
    let mut parts = Vec::new();
    let mut s = speed;
    while s > 2.0 + 1e-9 {
        parts.push("atempo=2.0".to_string());
        s /= 2.0;
    }
    while s < 0.5 - 1e-9 {
        parts.push("atempo=0.5".to_string());
        s /= 0.5;
    }
    parts.push(format!("atempo={s:.4}"));
    parts.join(",")
}

fn fit_chain(fit: &str, color: &str, w: u32, h: u32) -> String {
    match fit {
        "crop" => format!("scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}"),
        "pad-color" => format!("scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=0x{color}"),
        _ => format!(
            "split[bga][bgb];[bga]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},boxblur=20:2[bg];[bgb]scale={w}:{h}:force_original_aspect_ratio=decrease[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2"
        ),
    }
}

/// Tek sahneyi ortak biçime normalize eden filtre grafiği (SPEC 7.1 — zorunlu adım).
pub fn normalize_filter(
    s: &SceneSpec,
    info: &MediaInfo,
    fit: &str,
    color: &str,
    w: u32,
    h: u32,
    fps: u32,
    out_ms: i64,
) -> String {
    let mut v = String::from("[0:v]setpts=PTS-STARTPTS");
    if s.reverse {
        v.push_str(",reverse,setpts=PTS-STARTPTS");
    }
    if (s.speed - 1.0).abs() > 1e-9 {
        v.push_str(&format!(",setpts=PTS/{:.6}", s.speed));
    }
    v.push(',');
    v.push_str(&fit_chain(fit, color, w, h));
    v.push_str(&format!(",fps={fps},format=yuv420p,setsar=1[v]"));
    let d = secs(out_ms);
    let a = if info.has_audio && !s.muted {
        let mut a =
            String::from("[0:a]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo");
        if s.reverse {
            a.push_str(",areverse");
        }
        if (s.speed - 1.0).abs() > 1e-9 {
            a.push(',');
            a.push_str(&atempo_chain(s.speed));
        }
        if (s.volume - 1.0).abs() > 1e-9 {
            a.push_str(&format!(",volume={:.3}", s.volume));
        }
        a.push_str(&format!(",asetpts=PTS-STARTPTS,apad=whole_dur={d}[a]"));
        a
    } else {
        // Sessiz klip: xfade/acrossfade için ses akışı şart (anullsrc).
        format!("anullsrc=r=48000:cl=stereo,atrim=duration={d},asetpts=PTS-STARTPTS[a]")
    };
    format!("{v};{a}")
}

fn find_font() -> Option<PathBuf> {
    if let Ok(f) = std::env::var("FONT_FILE") {
        let p = PathBuf::from(f);
        if p.exists() {
            return Some(p);
        }
    }
    [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "C:/Windows/Fonts/arial.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
    ]
    .iter()
    .map(PathBuf::from)
    .find(|p| p.exists())
}

pub struct Combine {
    pub filter: String,
    pub extra_inputs: Vec<OsString>,
    pub files: Vec<(String, Vec<u8>)>,
}

/// Birleştirme grafiği: xfade/acrossfade zinciri + katmanlar + müzik. Saf (dosya sistemine dokunmaz; ek dosyalar `files`'ta döner).
pub fn combine_graph(
    spec: &RenderSpec,
    tl: &Timeline,
    n_scenes: usize,
    w: u32,
    h: u32,
    has_font: bool,
) -> Result<Combine, MediaError> {
    let mut f: Vec<String> = Vec::new();
    // ── video zinciri ──
    let mut cur = "[0:v]".to_string();
    let mut durs_running = 0i64;
    let _ = &mut durs_running;
    for i in 1..n_scenes {
        let t = tl.transitions_ms[i - 1];
        let kind = match spec.scenes[i - 1].transition.as_str() {
            "none" => "fade",
            k => k,
        };
        let out = format!("[vx{i}]");
        f.push(format!(
            "{cur}[{i}:v]xfade=transition={kind}:duration={}:offset={}{out}",
            secs(t),
            secs(tl.offsets_ms[i - 1])
        ));
        cur = out;
    }
    f.push(format!("{cur}null[vbase]"));
    // ── ses zinciri ──
    let mut acur = "[0:a]".to_string();
    for i in 1..n_scenes {
        let t = tl.transitions_ms[i - 1];
        let out = format!("[ax{i}]");
        if t > 0 {
            f.push(format!("{acur}[{i}:a]acrossfade=d={}{out}", secs(t)));
        } else {
            f.push(format!("{acur}[{i}:a]concat=n=2:v=0:a=1{out}"));
        }
        acur = out;
    }
    f.push(format!("{acur}anull[abase]"));

    // ── katmanlar ──
    let mut extra_inputs: Vec<OsString> = Vec::new();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut vcur = "[vbase]".to_string();
    let mut next_input = n_scenes;
    for (k, o) in spec.overlays.iter().enumerate() {
        let out = format!("[vo{k}]");
        match o {
            OverlaySpec::Text {
                text,
                start_ms,
                end_ms,
                position,
                size_pct,
                color,
            } => {
                if !has_font {
                    return Err(MediaError::Invalid(
                        "metin katmanı için yazı tipi bulunamadı (FONT_FILE ayarlayın)".into(),
                    ));
                }
                let name = format!("ovl{k}.txt");
                files.push((name.clone(), text.clone().into_bytes()));
                let y = match position.as_str() {
                    "top" => "h*0.08".to_string(),
                    "center" => "(h-text_h)/2".to_string(),
                    _ => "h-text_h-h*0.08".to_string(),
                };
                let size = ((h as f64) * size_pct / 100.0).round().max(8.0) as u32;
                f.push(format!(
                    "{vcur}drawtext=fontfile=font.ttf:textfile={name}:fontsize={size}:fontcolor=0x{color}:expansion=none:x=(w-text_w)/2:y={y}:box=1:boxcolor=black@0.45:boxborderw=14:enable='between(t,{},{})'{out}",
                    secs(*start_ms),
                    secs(*end_ms)
                ));
            }
            OverlaySpec::Logo {
                path,
                start_ms,
                end_ms,
                position,
                width_pct,
            } => {
                extra_inputs.extend([os("-i"), path_arg(path)]);
                let idx = next_input;
                next_input += 1;
                let lw = ((w as f64) * width_pct / 100.0).round().max(16.0) as u32;
                let (x, y) = match position.as_str() {
                    "tl" => ("20", "20"),
                    "tr" => ("W-w-20", "20"),
                    "bl" => ("20", "H-h-20"),
                    _ => ("W-w-20", "H-h-20"),
                };
                f.push(format!("[{idx}:v]scale={lw}:-1[lg{k}];{vcur}[lg{k}]overlay={x}:{y}:enable='between(t,{},{})'{out}", secs(*start_ms), secs(*end_ms)));
            }
        }
        vcur = out;
    }
    f.push(format!("{vcur}null[vout]"));

    // ── müzik / ducking ──
    match &spec.music {
        None => f.push("[abase]anull[aout]".into()),
        Some(m) => {
            extra_inputs.extend([os("-stream_loop"), os("-1"), os("-i"), path_arg(&m.path)]);
            let idx = next_input;
            f.push(music_chain(m, idx, tl.total_ms));
        }
    }
    Ok(Combine {
        filter: f.join(";"),
        extra_inputs,
        files,
    })
}

fn music_chain(m: &MusicSpec, idx: usize, total_ms: i64) -> String {
    let mut mus = format!(
        "[{idx}:a]aresample=48000,aformat=channel_layouts=stereo,volume={:.3}",
        m.volume
    );
    if m.fade_in_ms > 0 {
        mus.push_str(&format!(",afade=t=in:st=0:d={}", secs(m.fade_in_ms)));
    }
    if m.fade_out_ms > 0 {
        let st = (total_ms - m.fade_out_ms).max(0);
        mus.push_str(&format!(
            ",afade=t=out:st={}:d={}",
            secs(st),
            secs(m.fade_out_ms)
        ));
    }
    mus.push_str(&format!(",atrim=duration={}[mus]", secs(total_ms)));
    if m.ducking {
        // Konuşma (voice) varken müzik kısılır; sidechain tetikleyicisi için sesin bir kopyası.
        format!("{mus};[abase]asplit=2[vmix][vside];[mus][vside]sidechaincompress=threshold=0.04:ratio=8:attack=20:release=400[duck];[vmix][duck]amix=inputs=2:duration=first:dropout_transition=0,volume=2[aout]")
    } else {
        format!(
            "{mus};[abase][mus]amix=inputs=2:duration=first:dropout_transition=0,volume=2[aout]"
        )
    }
}

fn encode_args(preview: bool, fps: u32) -> Vec<OsString> {
    let (preset, crf) = if preview {
        ("ultrafast", "30")
    } else {
        ("veryfast", "20")
    };
    [
        "-c:v",
        "libx264",
        "-preset",
        preset,
        "-crf",
        crf,
        "-pix_fmt",
        "yuv420p",
        "-r",
        &fps.to_string(),
        "-c:a",
        "aac",
        "-b:a",
        "192k",
        "-ar",
        "48000",
        "-ac",
        "2",
        "-movflags",
        "+faststart",
    ]
    .iter()
    .map(|s| os(*s))
    .collect()
}

/// Render: `work` geçici dizin (çağıran temizler), `out` çıktı dosyası. `on_progress(0..1)`.
pub async fn render(
    spec: &RenderSpec,
    work: &Path,
    out: &Path,
    on_progress: &(dyn Fn(f64) + Send + Sync),
) -> Result<RenderOutput, MediaError> {
    spec.validate()?;
    let (w, h) = spec.dims();
    let fps = spec.output.fps;
    let n = spec.scenes.len();

    // 1) kaynakları probe et, süreleri planla
    let mut infos = Vec::with_capacity(n);
    let mut durs = Vec::with_capacity(n);
    for (i, s) in spec.scenes.iter().enumerate() {
        let info = probe(&s.path).await?;
        if !info.has_video || info.is_image {
            return Err(MediaError::Invalid(format!("sahne {}: video değil", i + 1)));
        }
        let src = info
            .duration_ms
            .ok_or_else(|| MediaError::Invalid(format!("sahne {}: süre okunamadı", i + 1)))?;
        let d = scene_duration_ms(src, s.trim_in_ms, s.trim_out_ms, s.speed);
        if d < 200 {
            return Err(MediaError::Invalid(format!(
                "sahne {}: kırpma sonrası süre çok kısa ({d} ms)",
                i + 1
            )));
        }
        durs.push(d);
        infos.push(info);
    }
    let req: Vec<i64> = (0..n.saturating_sub(1))
        .map(|i| {
            if spec.scenes[i].transition == "none" {
                0
            } else {
                spec.scenes[i].transition_ms
            }
        })
        .collect();
    let tl = plan(&durs, &req);

    // 2) normalize (ilerlemenin %70'i)
    let mut normalized: Vec<PathBuf> = Vec::with_capacity(n);
    for (i, s) in spec.scenes.iter().enumerate() {
        let dst = work.join(format!("n{i}.mp4"));
        let src_ms = infos[i].duration_ms.unwrap_or(0);
        let end = s.trim_out_ms.unwrap_or(src_ms).min(src_ms);
        let len = (end - s.trim_in_ms).max(1);
        let graph = normalize_filter(
            s,
            &infos[i],
            &spec.output.fit,
            &spec.output.fit_color,
            w,
            h,
            fps,
            durs[i],
        );
        let mut args: Vec<OsString> = vec![
            os("-ss"),
            os(secs(s.trim_in_ms)),
            os("-t"),
            os(secs(len)),
            os("-i"),
            path_arg(&s.path),
            os("-filter_complex"),
            os(graph),
            os("-map"),
            os("[v]"),
            os("-map"),
            os("[a]"),
            os("-t"),
            os(secs(durs[i])),
        ];
        args.extend(
            [
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-crf",
                "17",
                "-pix_fmt",
                "yuv420p",
                "-r",
                &fps.to_string(),
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-ar",
                "48000",
                "-ac",
                "2",
            ]
            .iter()
            .map(|s| os(*s)),
        );
        args.push(path_arg(&dst));
        ffmpeg(args, ENC_TIMEOUT).await?;
        normalized.push(dst);
        on_progress(0.7 * (i + 1) as f64 / n as f64);
    }

    // 3) birleştirme
    let all_cuts = req.iter().all(|t| *t == 0);
    let plain = all_cuts && spec.music.is_none() && spec.overlays.is_empty();
    let total = tl.total_ms;
    if plain {
        // Tüm geçişler `none` → concat demuxer + `-c copy` (SPEC 7.2)
        let list = normalized
            .iter()
            .map(|p| {
                format!(
                    "file '{}'\n",
                    p.to_string_lossy()
                        .replace('\'', "'\\''")
                        .replace('\\', "/")
                )
            })
            .collect::<String>();
        let list_path = work.join("list.txt");
        tokio::fs::write(&list_path, list).await?;
        let args = vec![
            os("-f"),
            os("concat"),
            os("-safe"),
            os("0"),
            os("-i"),
            path_arg(&list_path),
            os("-c"),
            os("copy"),
            os("-movflags"),
            os("+faststart"),
            path_arg(out),
        ];
        ffmpeg(args, ENC_TIMEOUT).await?;
        on_progress(1.0);
    } else {
        let font = if spec
            .overlays
            .iter()
            .any(|o| matches!(o, OverlaySpec::Text { .. }))
        {
            find_font()
        } else {
            None
        };
        let c = combine_graph(spec, &tl, n, w, h, font.is_some())?;
        if let Some(f) = &font {
            tokio::fs::copy(f, work.join("font.ttf")).await?;
        }
        for (name, bytes) in &c.files {
            tokio::fs::write(work.join(name), bytes).await?;
        }
        let mut args: Vec<OsString> = Vec::new();
        for p in &normalized {
            args.extend([os("-i"), path_arg(p)]);
        }
        args.extend(c.extra_inputs.clone());
        args.extend([
            os("-filter_complex"),
            os(&c.filter),
            os("-map"),
            os("[vout]"),
            os("-map"),
            os("[aout]"),
            os("-t"),
            os(secs(total)),
        ]);
        args.extend(encode_args(spec.preview, fps));
        args.push(path_arg(out));
        let base = 0.7;
        let cb = move |p: f64| on_progress(base + 0.3 * p);
        ffmpeg_progress(args, Some(work), total, &cb, ENC_TIMEOUT).await?;
    }
    let info = probe(out).await?;
    Ok(RenderOutput {
        duration_ms: info.duration_ms.unwrap_or(total),
        width: info.width.unwrap_or(w as i32) as u32,
        height: info.height.unwrap_or(h as i32) as u32,
        timeline_total_ms: total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{OutputSpec, SceneSpec};

    fn sc(t: &str, ms: i64) -> SceneSpec {
        SceneSpec {
            path: "x.mp4".into(),
            trim_in_ms: 0,
            trim_out_ms: None,
            reverse: false,
            speed: 1.0,
            volume: 1.0,
            muted: false,
            transition: t.into(),
            transition_ms: ms,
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
    fn atempo_chain_splits_out_of_range() {
        assert_eq!(atempo_chain(1.5), "atempo=1.5000");
        assert_eq!(atempo_chain(4.0), "atempo=2.0,atempo=2.0000");
        assert_eq!(atempo_chain(0.25), "atempo=0.5,atempo=0.5000");
    }

    #[test]
    fn normalize_graph_has_required_steps_and_silent_fallback() {
        let info = MediaInfo {
            has_video: true,
            has_audio: false,
            duration_ms: Some(3000),
            ..Default::default()
        };
        let mut s = sc("none", 0);
        s.speed = 2.0;
        s.reverse = true;
        let g = normalize_filter(&s, &info, "crop", "000000", 1280, 720, 30, 1500);
        for needle in [
            "reverse",
            "setpts=PTS/2.000000",
            "scale=1280:720:force_original_aspect_ratio=increase",
            "fps=30",
            "format=yuv420p",
            "setsar=1",
            "anullsrc=r=48000:cl=stereo",
        ] {
            assert!(g.contains(needle), "{needle} yok: {g}");
        }
        let info2 = MediaInfo {
            has_audio: true,
            ..info
        };
        let g2 = normalize_filter(&s, &info2, "pad-blur", "000000", 1280, 720, 30, 1500);
        assert!(
            g2.contains("aresample=48000")
                && g2.contains("areverse")
                && g2.contains("atempo=2.0000")
                && g2.contains("boxblur"),
            "{g2}"
        );
    }

    #[test]
    fn combine_graph_uses_xfade_and_acrossfade_with_planned_offsets() {
        let s = spec(vec![
            sc("dissolve", 500),
            sc("slideleft", 1000),
            sc("none", 0),
        ]);
        let tl = plan(&[4000, 3000, 5000], &[500, 1000]);
        let c = combine_graph(&s, &tl, 3, 1280, 720, false).unwrap();
        assert!(
            c.filter
                .contains("xfade=transition=dissolve:duration=0.500:offset=3.500"),
            "{}",
            c.filter
        );
        assert!(
            c.filter
                .contains("xfade=transition=slideleft:duration=1.000:offset=5.500"),
            "{}",
            c.filter
        );
        assert!(c.filter.contains("acrossfade=d=0.500") && c.filter.contains("acrossfade=d=1.000"));
        assert!(c.filter.ends_with("[abase]anull[aout]"));
    }

    #[test]
    fn hard_cut_uses_zero_duration_xfade_and_audio_concat() {
        let s = spec(vec![sc("none", 0), sc("none", 0)]);
        let tl = plan(&[2000, 2000], &[0]);
        let c = combine_graph(&s, &tl, 2, 640, 360, false).unwrap();
        assert!(
            c.filter
                .contains("xfade=transition=fade:duration=0.000:offset=2.000")
                && c.filter.contains("concat=n=2:v=0:a=1")
        );
    }

    #[test]
    fn music_ducking_and_text_without_font_is_error() {
        let mut s = spec(vec![sc("none", 0)]);
        s.music = Some(crate::spec::MusicSpec {
            path: "m.mp3".into(),
            volume: 0.3,
            fade_in_ms: 500,
            fade_out_ms: 1000,
            ducking: true,
        });
        let tl = plan(&[5000], &[]);
        let c = combine_graph(&s, &tl, 1, 640, 360, false).unwrap();
        for n in [
            "sidechaincompress",
            "afade=t=in",
            "afade=t=out:st=4.000:d=1.000",
            "-stream_loop",
        ] {
            assert!(
                c.filter.contains(n) || c.extra_inputs.iter().any(|a| a.to_string_lossy() == n),
                "{n}: {}",
                c.filter
            );
        }
        s.overlays = vec![OverlaySpec::Text {
            text: "x".into(),
            start_ms: 0,
            end_ms: 1000,
            position: "top".into(),
            size_pct: 5.0,
            color: "FFFFFF".into(),
        }];
        assert!(combine_graph(&s, &tl, 1, 640, 360, false).is_err());
        let c = combine_graph(&s, &tl, 1, 640, 360, true).unwrap();
        assert!(c.filter.contains("textfile=ovl0.txt") && c.files[0].1 == b"x");
    }
}

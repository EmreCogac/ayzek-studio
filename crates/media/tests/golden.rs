// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Golden render testleri: klipler `lavfi` ile testte üretilir (repoda binary yok); sonuçlar ffprobe ile doğrulanır.
use ayzek_media::probe::probe;
use ayzek_media::render::render;
use ayzek_media::spec::{MusicSpec, OutputSpec, OverlaySpec, RenderSpec, SceneSpec};
use ayzek_media::testgen::{gen_audio, gen_video};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn scene(path: &Path, t: &str, ms: i64) -> SceneSpec {
    SceneSpec {
        path: path.to_path_buf(),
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

async fn clip(dir: &Path, name: &str, secs: f64, w: u32, h: u32, audio: bool) -> PathBuf {
    let p = dir.join(name);
    gen_video(&p, secs, w, h, 30, audio).await.unwrap();
    p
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

async fn run(
    spec: &RenderSpec,
) -> (
    ayzek_media::probe::MediaInfo,
    ayzek_media::render::RenderOutput,
    tempfile::TempDir,
) {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("w");
    std::fs::create_dir_all(&work).unwrap();
    let out = dir.path().join("out.mp4");
    let r = render(spec, &work, &out, &|_| {}).await.expect("render");
    (probe(&out).await.unwrap(), r, dir)
}

fn close(actual_ms: Option<i64>, expected_ms: i64, tol_ms: i64) {
    let a = actual_ms.expect("süre yok");
    assert!(
        (a - expected_ms).abs() <= tol_ms,
        "süre {a} ms, beklenen {expected_ms} ± {tol_ms}"
    );
}

/// SPEC Faz 2 kabulü: farklı oranlarda 3 klip (biri sessiz), dissolve + slideleft; süre = toplam − geçişler (±0.1 sn).
#[tokio::test]
async fn three_mixed_aspect_clips_one_silent_with_dissolve_and_slideleft() {
    let src = tempfile::tempdir().unwrap();
    let a = clip(src.path(), "a.mp4", 4.0, 640, 360, true).await; // 16:9
    let b = clip(src.path(), "b.mp4", 3.0, 360, 640, false).await; // 9:16, SESSİZ
    let c = clip(src.path(), "c.mp4", 5.0, 480, 480, true).await; // 1:1
    let s = spec(vec![
        scene(&a, "dissolve", 500),
        scene(&b, "slideleft", 1000),
        scene(&c, "none", 0),
    ]);
    let progress = Arc::new(Mutex::new(Vec::<f64>::new()));
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("w");
    std::fs::create_dir_all(&work).unwrap();
    let out = dir.path().join("out.mp4");
    let p2 = progress.clone();
    let r = render(&s, &work, &out, &move |p| p2.lock().unwrap().push(p))
        .await
        .unwrap();
    let info = probe(&out).await.unwrap();
    // 4 + 3 + 5 − 0.5 − 1.0 = 10.5 s
    close(info.duration_ms, 10_500, 100);
    close(Some(r.timeline_total_ms), 10_500, 0);
    assert_eq!((info.width, info.height), (Some(1280), Some(720)));
    assert!(
        info.has_audio && info.has_video,
        "sessiz klip anullsrc ile sese tamamlanmalı"
    );
    assert!((info.fps.unwrap() - 30.0).abs() < 0.5);
    let p = progress.lock().unwrap();
    assert!(
        p.windows(2).all(|w| w[0] <= w[1] + 1e-9),
        "ilerleme azalmamalı: {p:?}"
    );
    assert!((p.last().copied().unwrap_or(0.0) - 1.0).abs() < 1e-9);
}

#[tokio::test]
async fn all_hard_cuts_use_concat_copy_and_sum_durations() {
    let src = tempfile::tempdir().unwrap();
    let a = clip(src.path(), "a.mp4", 2.0, 320, 180, true).await;
    let b = clip(src.path(), "b.mp4", 3.0, 320, 180, false).await;
    let (info, r, _d) = run(&spec(vec![scene(&a, "none", 0), scene(&b, "none", 0)])).await;
    close(info.duration_ms, 5_000, 150);
    assert_eq!(r.timeline_total_ms, 5_000);
    assert!(info.has_audio);
}

#[tokio::test]
async fn trim_speed_and_reverse_change_duration() {
    let src = tempfile::tempdir().unwrap();
    let a = clip(src.path(), "a.mp4", 4.0, 320, 180, true).await;
    let mut s = scene(&a, "none", 0);
    s.trim_in_ms = 1000;
    s.trim_out_ms = Some(3000); // 2 sn
    s.speed = 2.0; // → 1 sn
    s.reverse = true;
    let (info, _, _d) = run(&spec(vec![s])).await;
    close(info.duration_ms, 1_000, 120);
    // yarım hız: 2 sn → 4 sn
    let mut s2 = scene(&a, "none", 0);
    s2.trim_out_ms = Some(2000);
    s2.speed = 0.5;
    let (info2, _, _d2) = run(&spec(vec![s2])).await;
    close(info2.duration_ms, 4_000, 150);
}

#[tokio::test]
async fn fit_modes_and_aspects_produce_exact_dimensions() {
    let src = tempfile::tempdir().unwrap();
    let a = clip(src.path(), "a.mp4", 1.0, 640, 360, true).await;
    for (aspect, fit, want) in [
        ("9:16", "pad-blur", (720, 1280)),
        ("1:1", "crop", (720, 720)),
        ("4:5", "pad-color", (720, 900)),
        ("16:9", "pad-blur", (1280, 720)),
    ] {
        let mut s = spec(vec![scene(&a, "none", 0)]);
        s.output.aspect = aspect.into();
        s.output.fit = fit.into();
        s.output.fit_color = "112233".into();
        let (info, r, _d) = run(&s).await;
        assert_eq!(
            (info.width, info.height),
            (Some(want.0), Some(want.1)),
            "{aspect}/{fit}"
        );
        assert_eq!((r.width as i32, r.height as i32), want);
    }
    let mut p = spec(vec![scene(&a, "none", 0)]);
    p.preview = true;
    let (info, _, _d) = run(&p).await;
    assert_eq!(info.height, Some(480), "önizleme 480p");
}

#[tokio::test]
async fn music_with_fades_and_ducking_mixes_into_one_audio_stream() {
    let src = tempfile::tempdir().unwrap();
    let a = clip(src.path(), "a.mp4", 3.0, 320, 180, true).await;
    let b = clip(src.path(), "b.mp4", 3.0, 320, 180, true).await;
    let m = src.path().join("music.wav");
    gen_audio(&m, 2.0).await.unwrap(); // klipten kısa: döngüye alınmalı
    for ducking in [false, true] {
        let mut s = spec(vec![scene(&a, "fade", 500), scene(&b, "none", 0)]);
        s.music = Some(MusicSpec {
            path: m.clone(),
            volume: 0.4,
            fade_in_ms: 300,
            fade_out_ms: 500,
            ducking,
        });
        let (info, _, _d) = run(&s).await;
        close(info.duration_ms, 5_500, 150);
        assert!(info.has_audio, "ducking={ducking}");
    }
}

#[tokio::test]
async fn text_overlay_renders_when_a_font_is_available() {
    let src = tempfile::tempdir().unwrap();
    let a = clip(src.path(), "a.mp4", 2.0, 320, 180, true).await;
    let mut s = spec(vec![scene(&a, "none", 0)]);
    s.overlays = vec![OverlaySpec::Text {
        text: "Merhaba: dünya, 100%".into(),
        start_ms: 0,
        end_ms: 1500,
        position: "bottom".into(),
        size_pct: 6.0,
        color: "FFFFFF".into(),
    }];
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("w");
    std::fs::create_dir_all(&work).unwrap();
    match render(&s, &work, &dir.path().join("o.mp4"), &|_| {}).await {
        Ok(r) => close(Some(r.duration_ms), 2_000, 150),
        Err(ayzek_media::MediaError::Invalid(m)) if m.contains("yazı tipi") => {
            eprintln!("font yok — metin katmanı testi atlandı")
        }
        Err(e) => panic!("{e}"),
    }
}

#[tokio::test]
async fn invalid_inputs_are_rejected_before_running_ffmpeg() {
    let src = tempfile::tempdir().unwrap();
    let a = clip(src.path(), "a.mp4", 1.0, 320, 180, true).await;
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("o.mp4");
    let mut bad = scene(&a, "none", 0);
    bad.speed = 9.0;
    assert!(render(&spec(vec![bad]), dir.path(), &out, &|_| {})
        .await
        .is_err());
    assert!(render(
        &spec(vec![scene(&src.path().join("yok.mp4"), "none", 0)]),
        dir.path(),
        &out,
        &|_| {}
    )
    .await
    .is_err());
    // görsel sahne olarak eklenemez
    let img = src.path().join("i.png");
    ayzek_media::testgen::gen_image(&img, 64, 64).await.unwrap();
    assert!(render(
        &spec(vec![scene(&img, "none", 0)]),
        dir.path(),
        &out,
        &|_| {}
    )
    .await
    .is_err());
    assert!(!out.exists());
}

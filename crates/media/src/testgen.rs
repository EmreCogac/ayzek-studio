// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Test/mock için `lavfi` ile örnek medya üretimi (repoya binary eklenmez; ADR-0012).
use crate::proc::{check_range, ffmpeg, os, path_arg, MediaError};
use std::path::Path;
use std::time::Duration;

pub async fn gen_video(
    path: &Path,
    secs: f64,
    w: u32,
    h: u32,
    fps: u32,
    with_audio: bool,
) -> Result<(), MediaError> {
    check_range("süre", secs, 0.1, 600.0)?;
    check_range("genişlik", w as f64, 16.0, 4096.0)?;
    check_range("yükseklik", h as f64, 16.0, 4096.0)?;
    let mut args = vec![
        os("-f"),
        os("lavfi"),
        os("-i"),
        os(format!("testsrc2=size={w}x{h}:rate={fps}:duration={secs}")),
    ];
    if with_audio {
        args.extend([
            os("-f"),
            os("lavfi"),
            os("-i"),
            os(format!(
                "sine=frequency=440:sample_rate=48000:duration={secs}"
            )),
        ]);
    }
    args.extend([
        os("-c:v"),
        os("libx264"),
        os("-preset"),
        os("ultrafast"),
        os("-pix_fmt"),
        os("yuv420p"),
    ]);
    if with_audio {
        args.extend([os("-c:a"), os("aac"), os("-shortest")]);
    }
    args.push(path_arg(path));
    ffmpeg(args, Duration::from_secs(120)).await?;
    Ok(())
}

pub async fn gen_image(path: &Path, w: u32, h: u32) -> Result<(), MediaError> {
    let args = vec![
        os("-f"),
        os("lavfi"),
        os("-i"),
        os(format!("testsrc2=size={w}x{h}:rate=1")),
        os("-frames:v"),
        os("1"),
        path_arg(path),
    ];
    ffmpeg(args, Duration::from_secs(60)).await?;
    Ok(())
}

pub async fn gen_audio(path: &Path, secs: f64) -> Result<(), MediaError> {
    check_range("süre", secs, 0.1, 600.0)?;
    let args = vec![
        os("-f"),
        os("lavfi"),
        os("-i"),
        os(format!(
            "sine=frequency=440:sample_rate=44100:duration={secs}"
        )),
        path_arg(path),
    ];
    ffmpeg(args, Duration::from_secs(60)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::probe;

    #[tokio::test]
    async fn generated_video_probes_correctly() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.mp4");
        gen_video(&p, 2.0, 320, 180, 30, true).await.unwrap();
        let i = probe(&p).await.unwrap();
        assert_eq!((i.width, i.height), (Some(320), Some(180)));
        assert!(i.has_audio && i.has_video);
        let d = i.duration_ms.unwrap();
        assert!((1900..=2200).contains(&d), "süre {d}");
    }

    #[tokio::test]
    async fn thumbnail_and_last_frame_work() {
        let dir = tempfile::tempdir().unwrap();
        let v = dir.path().join("v.mp4");
        gen_video(&v, 2.0, 320, 180, 25, false).await.unwrap();
        let t = dir.path().join("t.jpg");
        crate::thumbnail::thumbnail(&v, &t, 1.0, 160, true)
            .await
            .unwrap();
        let ti = probe(&t).await.unwrap();
        assert_eq!(ti.width, Some(160));
        let l = dir.path().join("l.png");
        crate::frames::last_frame(&v, &l).await.unwrap();
        assert!(probe(&l).await.unwrap().is_image);
        let img = dir.path().join("i.png");
        gen_image(&img, 64, 64).await.unwrap();
        assert!(probe(&img).await.unwrap().is_image);
    }
}

// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use crate::proc::{ffmpeg, os, path_arg, MediaError};
use std::path::Path;
use std::time::Duration;

/// Videonun son karesini PNG olarak çıkarır (`-sseof -0.1 -frames:v 1`; SPEC 7). Çok kısa videolarda
/// ilk deneme boş dönerse `-sseof -1` ile tekrar dener.
pub async fn last_frame(input: &Path, output: &Path) -> Result<(), MediaError> {
    for back in ["-0.1", "-0.5", "-2"] {
        let args = vec![
            os("-sseof"),
            os(back),
            os("-i"),
            path_arg(input),
            os("-update"),
            os("1"),
            os("-frames:v"),
            os("1"),
            path_arg(output),
        ];
        if ffmpeg(args, Duration::from_secs(60)).await.is_ok()
            && output.exists()
            && std::fs::metadata(output)
                .map(|m| m.len() > 0)
                .unwrap_or(false)
        {
            return Ok(());
        }
    }
    // Son çare: baştan sona çöz, son kareyi al.
    let args = vec![
        os("-i"),
        path_arg(input),
        os("-update"),
        os("1"),
        path_arg(output),
    ];
    ffmpeg(args, Duration::from_secs(120)).await?;
    Ok(())
}

/// Belirli bir saniyedeki kareyi PNG olarak çıkarır.
pub async fn frame_at(input: &Path, output: &Path, at_s: f64) -> Result<(), MediaError> {
    crate::proc::check_range("kare zamanı", at_s, 0.0, 86_400.0)?;
    let args = vec![
        os("-ss"),
        os(format!("{at_s:.3}")),
        os("-i"),
        path_arg(input),
        os("-frames:v"),
        os("1"),
        path_arg(output),
    ];
    ffmpeg(args, Duration::from_secs(60)).await?;
    Ok(())
}

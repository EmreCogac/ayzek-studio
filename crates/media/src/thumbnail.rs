// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use crate::proc::{check_range, ffmpeg, os, path_arg, MediaError};
use std::path::Path;
use std::time::Duration;

/// Görsel/videodan JPEG küçük resim üretir (`max_width` px, oran korunur). Videoda `at_s` saniyesinden kare alınır.
pub async fn thumbnail(
    input: &Path,
    output: &Path,
    at_s: f64,
    max_width: u32,
    is_video: bool,
) -> Result<(), MediaError> {
    check_range("thumbnail zamanı", at_s, 0.0, 86_400.0)?;
    check_range("thumbnail genişliği", max_width as f64, 16.0, 4096.0)?;
    let mut args = Vec::new();
    if is_video && at_s > 0.0 {
        args.extend([os("-ss"), os(format!("{at_s:.3}"))]);
    }
    args.extend([
        os("-i"),
        path_arg(input),
        os("-frames:v"),
        os("1"),
        os("-vf"),
        os(format!("scale='min({max_width},iw)':-2")),
        os("-q:v"),
        os("4"),
        path_arg(output),
    ]);
    ffmpeg(args, Duration::from_secs(60)).await?;
    Ok(())
}

/// Görseli hedef boyutun altına indirir (sağlayıcı yükleme sınırı; SPEC 4). JPEG yazar; başarıyla sığdıysa `true`.
pub async fn shrink_image(input: &Path, output: &Path, max_bytes: u64) -> Result<bool, MediaError> {
    for scale in [1.0f64, 0.75, 0.5, 0.35, 0.25] {
        for q in [4, 8, 14, 22] {
            let args = vec![
                os("-i"),
                path_arg(input),
                os("-frames:v"),
                os("1"),
                os("-vf"),
                os(format!("scale=trunc(iw*{scale}/2)*2:-2")),
                os("-q:v"),
                os(q.to_string()),
                path_arg(output),
            ];
            ffmpeg(args, Duration::from_secs(60)).await?;
            if std::fs::metadata(output)
                .map(|m| m.len())
                .unwrap_or(u64::MAX)
                <= max_bytes
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

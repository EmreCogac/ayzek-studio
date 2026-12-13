// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use crate::repo::AssetKind;

/// Magic bytes ile gerçek dosya türünü belirler; istemcinin söylediği MIME'a güvenilmez.
/// Yalnızca izinli görsel/video/ses türleri kabul edilir.
pub fn detect(data: &[u8]) -> Option<(AssetKind, &'static str, &'static str)> {
    let t = infer::get(data)?;
    let mime = t.mime_type();
    let ext = t.extension();
    let kind = if mime.starts_with("image/") {
        if !matches!(
            mime,
            "image/png" | "image/jpeg" | "image/webp" | "image/gif"
        ) {
            return None;
        }
        AssetKind::Image
    } else if mime.starts_with("video/") {
        if !matches!(
            mime,
            "video/mp4"
                | "video/quicktime"
                | "video/webm"
                | "video/x-matroska"
                | "video/x-msvideo"
                | "video/mpeg"
        ) {
            return None;
        }
        AssetKind::Video
    } else if mime.starts_with("audio/") {
        if !matches!(
            mime,
            "audio/mpeg"
                | "audio/x-wav"
                | "audio/ogg"
                | "audio/x-flac"
                | "audio/m4a"
                | "audio/aac"
                | "audio/x-m4a"
                | "audio/amr"
        ) {
            return None;
        }
        AssetKind::Audio
    } else {
        return None;
    };
    Some((kind, mime, ext))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_png_and_rejects_text() {
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];
        assert_eq!(detect(&png).map(|x| x.0), Some(AssetKind::Image));
        assert!(detect(b"<?php echo 1; ?>").is_none());
        assert!(detect(b"#!/bin/sh\nrm -rf /").is_none());
        assert!(detect(&[]).is_none());
    }

    #[test]
    fn rejects_exe_and_pdf() {
        assert!(detect(b"MZ\x90\x00\x03\x00\x00\x00").is_none());
        assert!(detect(b"%PDF-1.7\n").is_none());
    }
}

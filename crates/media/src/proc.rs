// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("ffmpeg/ffprobe çalıştırılamadı: {0}")]
    Spawn(String),
    #[error("ffmpeg hata verdi (kod {code:?}): {stderr}")]
    Failed { code: Option<i32>, stderr: String },
    #[error("ffmpeg zaman aşımı ({0:?})")]
    Timeout(Duration),
    #[error("ffprobe çıktısı ayrıştırılamadı: {0}")]
    Parse(String),
    #[error("geçersiz parametre: {0}")]
    Invalid(String),
    #[error("g/ç hatası: {0}")]
    Io(#[from] std::io::Error),
}

pub fn ffmpeg_bin() -> String {
    std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".into())
}
pub fn ffprobe_bin() -> String {
    std::env::var("FFPROBE_BIN").unwrap_or_else(|_| "ffprobe".into())
}

/// Çıktı sınırı: stderr/stdout için en fazla bu kadar bayt tutulur.
const MAX_CAPTURE: usize = 256 * 1024;

pub struct Output {
    pub stdout: Vec<u8>,
    pub stderr: String,
}

/// Güvenli süreç çalıştırıcı: argüman listesi, zaman aşımı, kill-on-drop.
pub async fn run(bin: &str, args: &[OsString], timeout: Duration) -> Result<Output, MediaError> {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|e| MediaError::Spawn(format!("{bin}: {e}")))?;
    let mut so = child.stdout.take().expect("stdout");
    let mut se = child.stderr.take().expect("stderr");
    let work = async {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let r1 = async {
            let mut buf = [0u8; 8192];
            loop {
                let n = so.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                if out.len() < MAX_CAPTURE * 16 {
                    out.extend_from_slice(&buf[..n]);
                }
            }
            Ok::<_, std::io::Error>(())
        };
        let r2 = async {
            let mut buf = [0u8; 8192];
            loop {
                let n = se.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                if err.len() < MAX_CAPTURE {
                    err.extend_from_slice(&buf[..n]);
                }
            }
            Ok::<_, std::io::Error>(())
        };
        let (a, b) = tokio::join!(r1, r2);
        a?;
        b?;
        let status = child.wait().await?;
        Ok::<_, std::io::Error>((status, out, err))
    };
    match tokio::time::timeout(timeout, work).await {
        Err(_) => Err(MediaError::Timeout(timeout)),
        Ok(Err(e)) => Err(e.into()),
        Ok(Ok((status, out, err))) => {
            let stderr = String::from_utf8_lossy(&err).to_string();
            if status.success() {
                Ok(Output {
                    stdout: out,
                    stderr,
                })
            } else {
                let tail: String = stderr
                    .lines()
                    .rev()
                    .take(8)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("\n");
                Err(MediaError::Failed {
                    code: status.code(),
                    stderr: tail,
                })
            }
        }
    }
}

pub fn os(s: impl Into<OsString>) -> OsString {
    s.into()
}

pub fn path_arg(p: &Path) -> OsString {
    p.as_os_str().to_owned()
}

/// ffmpeg'i `-hide_banner -y` ile çalıştırır.
pub async fn ffmpeg(args: Vec<OsString>, timeout: Duration) -> Result<Output, MediaError> {
    let mut full: Vec<OsString> = vec!["-hide_banner".into(), "-nostdin".into(), "-y".into()];
    full.extend(args);
    run(&ffmpeg_bin(), &full, timeout).await
}

/// Kullanıcıdan gelen sayısal değeri aralık kontrolüyle doğrular (ffmpeg'e giden değerler için).
pub fn check_range(name: &str, v: f64, min: f64, max: f64) -> Result<f64, MediaError> {
    if v.is_finite() && v >= min && v <= max {
        Ok(v)
    } else {
        Err(MediaError::Invalid(format!(
            "{name} {min}–{max} aralığında olmalı (verilen: {v})"
        )))
    }
}

/// Yalnızca izinli değerler (whitelist).
pub fn check_whitelist<'a>(
    name: &str,
    v: &str,
    allowed: &[&'a str],
) -> Result<&'a str, MediaError> {
    allowed
        .iter()
        .copied()
        .find(|a| *a == v)
        .ok_or_else(|| MediaError::Invalid(format!("{name}: '{v}' izinli değil")))
}

/// İlerleme bildirimli ffmpeg çalıştırıcı (`-progress pipe:1`). `total_ms` çıktının beklenen süresi; `cb(oran 0..1)`.
pub async fn ffmpeg_progress(
    args: Vec<OsString>,
    cwd: Option<&Path>,
    total_ms: i64,
    cb: &(dyn Fn(f64) + Send + Sync),
    timeout: Duration,
) -> Result<(), MediaError> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let mut full: Vec<OsString> = vec![
        "-hide_banner".into(),
        "-nostdin".into(),
        "-y".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-nostats".into(),
    ];
    full.extend(args);
    let mut cmd = Command::new(ffmpeg_bin());
    cmd.args(&full)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(d) = cwd {
        cmd.current_dir(d);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| MediaError::Spawn(format!("ffmpeg: {e}")))?;
    let stdout = child.stdout.take().expect("stdout");
    let mut stderr = child.stderr.take().expect("stderr");
    let work = async {
        let err_task = tokio::spawn(async move {
            let mut buf = Vec::new();
            let _ = stderr.read_to_end(&mut buf).await;
            buf.truncate(MAX_CAPTURE);
            String::from_utf8_lossy(&buf).to_string()
        });
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(v) = line
                .strip_prefix("out_time_us=")
                .or_else(|| line.strip_prefix("out_time_ms="))
            {
                if let Ok(us) = v.trim().parse::<i64>() {
                    if total_ms > 0 {
                        cb(((us as f64 / 1000.0) / total_ms as f64).clamp(0.0, 1.0));
                    }
                }
            }
        }
        let status = child.wait().await?;
        let err = err_task.await.unwrap_or_default();
        Ok::<_, std::io::Error>((status, err))
    };
    match tokio::time::timeout(timeout, work).await {
        Err(_) => Err(MediaError::Timeout(timeout)),
        Ok(Err(e)) => Err(e.into()),
        Ok(Ok((status, err))) => {
            if status.success() {
                cb(1.0);
                Ok(())
            } else {
                let tail: Vec<&str> = err.lines().rev().take(8).collect();
                Err(MediaError::Failed {
                    code: status.code(),
                    stderr: tail.into_iter().rev().collect::<Vec<_>>().join("\n"),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn range_and_whitelist() {
        assert!(check_range("hız", 1.0, 0.5, 2.0).is_ok());
        assert!(check_range("hız", 3.0, 0.5, 2.0).is_err());
        assert!(check_range("hız", f64::NAN, 0.5, 2.0).is_err());
        assert!(check_whitelist("geçiş", "fade", &["fade", "none"]).is_ok());
        assert!(check_whitelist("geçiş", "fade;rm -rf", &["fade", "none"]).is_err());
    }
}

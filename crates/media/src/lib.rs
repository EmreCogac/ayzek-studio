// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! ffmpeg/ffprobe sarmalayıcıları (ADR-0012). Hiçbir yerde shell kullanılmaz; yalnızca argüman listesi.
pub mod frames;
pub mod offsets;
pub mod probe;
pub mod proc;
pub mod render;
pub mod spec;
pub mod testgen;
pub mod thumbnail;

pub use probe::{probe, MediaInfo};
pub use proc::MediaError;

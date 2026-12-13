// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Depolama: content-addressed blob'lar, asset kayıtları, SSRF korumalı aynalama (ADR-0006).
pub mod blob;
pub mod ingest;
pub mod magic;
pub mod repo;
pub mod ssrf;

pub use blob::{BlobStore, StorageConfig};
pub use ingest::{
    ingest_bytes, mirror_url, IngestOptions, ModerationGate, ModerationOutcome, NoopGate,
    StorageCtx,
};
pub use repo::{Asset, AssetKind};

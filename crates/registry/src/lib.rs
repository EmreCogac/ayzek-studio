// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Model registry: katalog senkronizasyonu, şema versiyonlama, capability/kalite çıkarımı, kanonik eşleme (ADR-0003).
pub mod canonical;
pub mod jsonutil;
pub mod normalize;
pub mod overrides;
pub mod query;
pub mod sync;
pub mod ui;
pub mod validate;

pub use overrides::{ModelOverride, Overrides};
pub use query::{ModelFilter, ModelRow};
pub use sync::{sync_provider, SyncOptions, SyncReport};

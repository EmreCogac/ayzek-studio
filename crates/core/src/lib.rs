// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Çekirdek domain tipleri, Provider trait'i ve hata tipleri. Başka domain crate'ine bağımlı değildir.
pub mod canonical;
pub mod capability;
pub mod crypto;
pub mod error;
pub mod job;
pub mod money;
pub mod provider;
#[cfg(feature = "testkit")]
pub mod testkit;

pub use error::{AppError, AppResult, ProviderError};
pub use money::Usd;

/// Zamana göre sıralı yeni kimlik (uuid v7).
pub fn new_id() -> uuid::Uuid {
    uuid::Uuid::now_v7()
}

/// Bayt dizisinin SHA-256 özeti (hex).
pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(data))
}

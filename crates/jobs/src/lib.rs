// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Job yaşam döngüsü: kuyruk, worker, poller, webhook, mirror, onay/iptal (ADR-0004/0005/0007).
pub mod actions;
pub mod config;
pub mod create;
pub mod editor;
pub mod handlers;
pub mod queue;
pub mod repo;
pub mod state;
pub mod webhook;
pub mod worker;

pub use config::{JobsConfig, JobsCtx};
pub use create::{create_generation, CreateJob, CreatedJob};

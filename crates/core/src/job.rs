// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Job türü: sağlayıcı çağrısı / yerel render / orkestratör / yerel iş.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Generation,
    Render,
    Flow,
    Local,
}

impl JobKind {
    pub fn as_str(self) -> &'static str {
        match self {
            JobKind::Generation => "generation",
            JobKind::Render => "render",
            JobKind::Flow => "flow",
            JobKind::Local => "local",
        }
    }
}

impl FromStr for JobKind {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        Ok(match s {
            "generation" => JobKind::Generation,
            "render" => JobKind::Render,
            "flow" => JobKind::Flow,
            "local" => JobKind::Local,
            o => return Err(format!("bilinmeyen job türü: {o}")),
        })
    }
}

/// Job durum makinesi (ADR-0005 + onay durumu ADR-0007).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    AwaitingApproval,
    Preparing,
    Submitting,
    Submitted,
    Running,
    Mirroring,
    Completed,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub const ALL: [JobStatus; 10] = [
        JobStatus::Queued,
        JobStatus::AwaitingApproval,
        JobStatus::Preparing,
        JobStatus::Submitting,
        JobStatus::Submitted,
        JobStatus::Running,
        JobStatus::Mirroring,
        JobStatus::Completed,
        JobStatus::Failed,
        JobStatus::Cancelled,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            JobStatus::Queued => "queued",
            JobStatus::AwaitingApproval => "awaiting_approval",
            JobStatus::Preparing => "preparing",
            JobStatus::Submitting => "submitting",
            JobStatus::Submitted => "submitted",
            JobStatus::Running => "running",
            JobStatus::Mirroring => "mirroring",
            JobStatus::Completed => "completed",
            JobStatus::Failed => "failed",
            JobStatus::Cancelled => "cancelled",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            JobStatus::Completed | JobStatus::Failed | JobStatus::Cancelled
        )
    }

    /// Geçerli durum geçişi mi? Tek doğruluk kaynağı; `jobs::state` bunu zorunlu kılar.
    pub fn can_transition(self, to: JobStatus) -> bool {
        use JobStatus::*;
        if self.is_terminal() {
            return false;
        }
        if matches!(to, Failed | Cancelled) {
            return true;
        }
        match (self, to) {
            (AwaitingApproval, Queued) => true,
            (Queued, Preparing) | (Queued, Submitting) => true,
            (Preparing, Submitting) => true,
            (Submitting, Submitted) | (Submitting, Running) => true,
            (Submitted, Running) | (Submitted, Mirroring) => true,
            (Running, Mirroring) => true,
            (Mirroring, Completed) => true,
            // yerel/render/flow job'ları sağlayıcı fazlarını atlayabilir
            (Queued, Running) | (Preparing, Running) => true,
            (Running, Completed) | (Queued, Completed) => true,
            _ => false,
        }
    }
}

impl fmt::Display for JobStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for JobStatus {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        JobStatus::ALL
            .iter()
            .copied()
            .find(|x| x.as_str() == s)
            .ok_or_else(|| format!("bilinmeyen durum: {s}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn happy_path_is_valid() {
        use JobStatus::*;
        let path = [
            Queued, Preparing, Submitting, Submitted, Running, Mirroring, Completed,
        ];
        for w in path.windows(2) {
            assert!(w[0].can_transition(w[1]), "{} -> {}", w[0], w[1]);
        }
    }

    #[test]
    fn terminal_states_are_final() {
        for t in [
            JobStatus::Completed,
            JobStatus::Failed,
            JobStatus::Cancelled,
        ] {
            for to in JobStatus::ALL {
                assert!(!t.can_transition(to));
            }
        }
    }

    #[test]
    fn every_active_state_can_fail_or_cancel() {
        for s in JobStatus::ALL.into_iter().filter(|s| !s.is_terminal()) {
            assert!(s.can_transition(JobStatus::Failed) && s.can_transition(JobStatus::Cancelled));
        }
    }

    #[test]
    fn cannot_skip_mirroring_to_completed_from_submitted() {
        assert!(!JobStatus::Submitted.can_transition(JobStatus::Completed));
        assert!(!JobStatus::Mirroring.can_transition(JobStatus::Running));
    }
}

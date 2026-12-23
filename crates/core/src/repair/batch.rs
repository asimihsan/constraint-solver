// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Repair candidate batches.

#[path = "batch/candidate.rs"]
mod candidate;

use serde::{Deserialize, Serialize};

use crate::{RepairCandidateId, RepairEvidence, ViolationKey};

use super::{
    RepairBackend, RepairCapabilities, RepairPoolReport, RepairPoolStatus, RepairResult,
    RepairSubproblem,
};

pub use candidate::{RepairCandidate, RepairCandidates, RepairFingerprintStatus, RepairSource};

/// Status for a repair batch.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum RepairBatchStatus {
    /// One or more candidate assignments were produced.
    Repaired,
    /// The bounded subproblem is infeasible.
    Infeasible,
    /// The backend cannot support the requested problem.
    Unsupported,
    /// The backend stopped without a candidate.
    Timeout,
    /// Candidate-rank construction exceeded the portable identity range.
    Invalid {
        /// Exact typed construction failure.
        error: RepairBatchValidationError,
    },
}

/// Stable validation failure detected at trusted repair-batch consumption.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RepairBatchValidationError {
    /// A domain or sampled child requested more candidates than finalized selector authority permits.
    #[error("requested repair pool {requested} exceeds finalized maximum {finalized_maximum}")]
    RequestedPoolExceedsFinalizedMaximum {
        /// Requested candidate maximum.
        requested: u64,
        /// Finalized selector-owned maximum.
        finalized_maximum: u64,
    },
    /// A backend returned more distinct candidates than the request permits.
    #[error("backend returned {returned} candidates for requested maximum {requested}")]
    CandidateCountExceedsRequestedMaximum {
        /// Requested inclusive candidate maximum.
        requested: u64,
        /// Actual distinct candidate count returned.
        returned: u64,
    },
    /// One-based repair-pool rank could not be represented as a portable `u64`.
    #[error("repair-pool rank operands {operands:?} exceed the portable range")]
    CandidateRankOutOfRange {
        /// Exact source offset, rank increment, and maximum in fixed-width form.
        operands: crate::PortableRankOverflowOperands,
    },
}

/// Batch of repair candidates returned for one subproblem.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepairBatch {
    outcome: RepairBatchOutcome,
    /// Evidence about the batch invocation, including terminal outcomes that
    /// do not carry a repair candidate.
    evidence: Vec<RepairEvidence>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum RepairBatchOutcome {
    /// One or more candidate assignments were produced.
    Repaired {
        /// Non-empty candidate set.
        candidates: Box<RepairCandidates>,
        /// Pool-level deterministic evidence.
        pool: RepairPoolReport,
    },
    /// The bounded subproblem is infeasible.
    Infeasible {
        /// Optional unsat core keys.
        core: Vec<ViolationKey>,
    },
    /// The backend cannot support the requested problem.
    Unsupported {
        /// Explanation suitable for diagnostics.
        reason: String,
    },
    /// The backend stopped without a candidate.
    Timeout,
    /// A typed construction failure prevented publishing a portable candidate pool.
    Invalid {
        /// Exact typed construction failure.
        error: RepairBatchValidationError,
    },
}

impl RepairBatch {
    /// Validates the backend batch against the trusted request before any
    /// candidate can reach domain apply/evaluate.
    pub fn validate_requested_candidate_limit(
        &self,
        requested: super::RepairPoolOptions,
    ) -> Result<(), RepairBatchValidationError> {
        let Some(candidates) = self.candidates() else {
            return Ok(());
        };
        let requested_count = requested.max_candidate_count();
        let returned_count = candidates.len();
        if returned_count <= requested_count {
            return Ok(());
        }
        Err(
            RepairBatchValidationError::CandidateCountExceedsRequestedMaximum {
                requested: u64::try_from(requested_count).unwrap_or(u64::MAX),
                returned: u64::try_from(returned_count).unwrap_or(u64::MAX),
            },
        )
    }

    /// Creates a repaired batch and scopes all candidate assignments to the subproblem.
    #[must_use]
    pub fn repaired(subproblem: &RepairSubproblem, candidates: RepairCandidates) -> Self {
        let requested_count = subproblem.repair_pool.max_candidate_count();
        let pool = if candidates.len() == 1 {
            RepairPoolReport::single_candidate(subproblem.repair_pool)
        } else if candidates.len() < requested_count {
            RepairPoolReport::new(
                RepairPoolStatus::Exhausted,
                requested_count,
                candidates.len(),
                0,
            )
        } else {
            RepairPoolReport::new(
                RepairPoolStatus::Truncated,
                requested_count,
                candidates.len(),
                0,
            )
        };
        Self::repaired_with_pool_report(subproblem, candidates, pool)
    }

    /// Creates a repaired batch with explicit pool-level report evidence.
    #[must_use]
    pub fn repaired_with_pool_report(
        subproblem: &RepairSubproblem,
        candidates: RepairCandidates,
        pool: RepairPoolReport,
    ) -> Self {
        let scoped = match candidates.scoped_to_subproblem(subproblem) {
            Ok(scoped) => scoped,
            Err(error) => {
                return Self {
                    outcome: RepairBatchOutcome::Invalid { error },
                    evidence: Vec::new(),
                };
            }
        };
        let updated_pool = RepairPoolReport::new(
            pool.status,
            pool.requested_candidate_count,
            scoped.candidate_count(),
            pool.deduplicated_candidate_count
                .saturating_add(scoped.deduplicated_count()),
        );
        let scoped_candidates = scoped.into_candidates();
        Self {
            outcome: RepairBatchOutcome::Repaired {
                candidates: Box::new(scoped_candidates),
                pool: updated_pool,
            },
            evidence: Vec::new(),
        }
    }

    /// Creates an infeasible repair batch.
    #[must_use]
    pub const fn infeasible(core: Vec<ViolationKey>) -> Self {
        Self {
            outcome: RepairBatchOutcome::Infeasible { core },
            evidence: Vec::new(),
        }
    }

    /// Creates an unsupported repair batch.
    #[must_use]
    pub fn unsupported(reason: impl Into<String>) -> Self {
        Self {
            outcome: RepairBatchOutcome::Unsupported {
                reason: reason.into(),
            },
            evidence: Vec::new(),
        }
    }

    /// Creates a timeout repair batch.
    #[must_use]
    pub const fn timeout() -> Self {
        Self {
            outcome: RepairBatchOutcome::Timeout,
            evidence: Vec::new(),
        }
    }

    /// Attaches typed evidence about this batch invocation.
    #[must_use]
    pub fn with_evidence(mut self, evidence: impl IntoIterator<Item = RepairEvidence>) -> Self {
        self.evidence.extend(evidence);
        self
    }

    /// Returns typed evidence about this batch invocation.
    #[must_use]
    pub fn evidence(&self) -> &[RepairEvidence] {
        &self.evidence
    }

    /// Removes and returns typed evidence while retaining the terminal outcome.
    pub fn take_evidence(&mut self) -> Vec<RepairEvidence> {
        std::mem::take(&mut self.evidence)
    }

    /// Builds a batch from the existing single-repair result.
    #[must_use]
    pub fn from_repair_result(
        backend_name: &'static str,
        subproblem: &RepairSubproblem,
        result: RepairResult,
    ) -> Self {
        match result {
            RepairResult::Repaired {
                evidence,
                assignment,
                score_estimate,
            } => {
                let candidate = RepairCandidate::new(
                    RepairCandidateId::new(format!("{backend_name}:candidate:0")),
                    RepairSource::new(backend_name),
                    assignment,
                )
                .with_score_estimate(score_estimate)
                .with_evidence(evidence);
                Self::repaired(subproblem, RepairCandidates::one(candidate))
            }
            RepairResult::Infeasible { core } => Self::infeasible(core),
            RepairResult::Unsupported { reason } => Self::unsupported(reason),
            RepairResult::Timeout => Self::timeout(),
        }
    }

    /// Returns the batch status label.
    #[must_use]
    pub fn status(&self) -> RepairBatchStatus {
        match &self.outcome {
            RepairBatchOutcome::Repaired { .. } => RepairBatchStatus::Repaired,
            RepairBatchOutcome::Infeasible { .. } => RepairBatchStatus::Infeasible,
            RepairBatchOutcome::Unsupported { .. } => RepairBatchStatus::Unsupported,
            RepairBatchOutcome::Timeout => RepairBatchStatus::Timeout,
            RepairBatchOutcome::Invalid { error } => RepairBatchStatus::Invalid {
                error: error.clone(),
            },
        }
    }

    /// Returns repaired candidates, when available.
    #[must_use]
    pub fn candidates(&self) -> Option<&RepairCandidates> {
        match &self.outcome {
            RepairBatchOutcome::Repaired { candidates, .. } => Some(candidates.as_ref()),
            RepairBatchOutcome::Infeasible { .. }
            | RepairBatchOutcome::Unsupported { .. }
            | RepairBatchOutcome::Timeout
            | RepairBatchOutcome::Invalid { .. } => None,
        }
    }

    /// Consumes the batch and returns repaired candidates, when available.
    #[must_use]
    pub fn into_candidates(self) -> Option<RepairCandidates> {
        match self.outcome {
            RepairBatchOutcome::Repaired { candidates, .. } => Some(*candidates),
            RepairBatchOutcome::Infeasible { .. }
            | RepairBatchOutcome::Unsupported { .. }
            | RepairBatchOutcome::Timeout
            | RepairBatchOutcome::Invalid { .. } => None,
        }
    }

    /// Returns infeasibility core evidence, when the batch is infeasible.
    #[must_use]
    pub const fn infeasible_core(&self) -> Option<&[ViolationKey]> {
        match &self.outcome {
            RepairBatchOutcome::Infeasible { core } => Some(core.as_slice()),
            RepairBatchOutcome::Repaired { .. }
            | RepairBatchOutcome::Unsupported { .. }
            | RepairBatchOutcome::Timeout
            | RepairBatchOutcome::Invalid { .. } => None,
        }
    }

    /// Returns pool-level evidence for a repaired batch.
    #[must_use]
    pub const fn pool_report(&self) -> Option<&RepairPoolReport> {
        match &self.outcome {
            RepairBatchOutcome::Repaired { pool, .. } => Some(pool),
            RepairBatchOutcome::Infeasible { .. }
            | RepairBatchOutcome::Unsupported { .. }
            | RepairBatchOutcome::Timeout
            | RepairBatchOutcome::Invalid { .. } => None,
        }
    }

    /// Returns the unsupported reason, when the backend cannot support the subproblem.
    #[must_use]
    pub const fn unsupported_reason(&self) -> Option<&str> {
        match &self.outcome {
            RepairBatchOutcome::Unsupported { reason } => Some(reason.as_str()),
            RepairBatchOutcome::Repaired { .. }
            | RepairBatchOutcome::Infeasible { .. }
            | RepairBatchOutcome::Timeout
            | RepairBatchOutcome::Invalid { .. } => None,
        }
    }
}

/// Backend that can return one or more repair candidates.
pub trait RepairBatchBackend {
    /// Stable human-readable backend name used in evidence reports.
    fn batch_backend_name(&self) -> &'static str;

    /// Static capability report for this batch backend.
    fn batch_capabilities(&self) -> RepairCapabilities {
        RepairCapabilities::default()
    }

    /// Attempts to repair the bounded subproblem as a candidate batch.
    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch;
}

/// Adapter that exposes any single-repair backend as a one-candidate batch backend.
#[derive(Clone, Copy, Debug)]
pub struct RepairBackendBatchAdapter<'backend, B: RepairBackend + ?Sized> {
    backend: &'backend B,
}

impl<'backend, B: RepairBackend + ?Sized> RepairBackendBatchAdapter<'backend, B> {
    /// Creates a batch adapter around a single-repair backend.
    #[must_use]
    pub const fn new(backend: &'backend B) -> Self {
        Self { backend }
    }
}

impl<B: RepairBackend + ?Sized> RepairBatchBackend for RepairBackendBatchAdapter<'_, B> {
    fn batch_backend_name(&self) -> &'static str {
        self.backend.backend_name()
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        self.backend.capabilities()
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        single_repair_batch(self.backend, subproblem)
    }
}

fn single_repair_batch<B: RepairBackend + ?Sized>(
    backend: &B,
    subproblem: &RepairSubproblem,
) -> RepairBatch {
    RepairBatch::from_repair_result(
        backend.backend_name(),
        subproblem,
        backend.repair(subproblem),
    )
}

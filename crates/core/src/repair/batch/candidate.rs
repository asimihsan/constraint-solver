// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Repair candidate and source metadata.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{
    MultiLevelScore, RepairAssignmentFingerprint, RepairCandidateId, SourceLabel, StateFingerprint,
    repair::{RepairAssignment, RepairEvidence, RepairSubproblem, ScopedRepairAssignment},
};

/// Source identity for a repair candidate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepairSource {
    /// Backend, worker, or domain source that produced the candidate.
    pub label: SourceLabel,
    /// Optional domain-owned state fingerprint used to reject stale candidates.
    #[serde(default)]
    pub fingerprint: Option<StateFingerprint>,
}

impl RepairSource {
    /// Creates candidate source metadata.
    #[must_use]
    pub fn new(label: impl Into<SourceLabel>) -> Self {
        Self {
            label: label.into(),
            fingerprint: None,
        }
    }

    /// Attaches a source-state fingerprint.
    #[must_use]
    pub fn with_fingerprint(mut self, fingerprint: impl Into<StateFingerprint>) -> Self {
        self.fingerprint = Some(fingerprint.into());
        self
    }

    /// Compares the candidate source fingerprint with the current state.
    #[must_use]
    pub fn fingerprint_status(
        &self,
        current_fingerprint: Option<&StateFingerprint>,
    ) -> RepairFingerprintStatus {
        match (&self.fingerprint, current_fingerprint) {
            (Some(candidate), Some(current)) if candidate == current => {
                RepairFingerprintStatus::Matching {
                    fingerprint: candidate.clone(),
                }
            }
            (Some(candidate), Some(current)) => RepairFingerprintStatus::Stale {
                candidate: candidate.clone(),
                current: current.clone(),
            },
            _ => RepairFingerprintStatus::Missing {
                candidate_present: self.fingerprint.is_some(),
                current_present: current_fingerprint.is_some(),
            },
        }
    }
}

/// Candidate-source fingerprint comparison for later LNS evaluation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum RepairFingerprintStatus {
    /// One or both sides lacked a fingerprint.
    Missing {
        /// Whether the candidate carried a source fingerprint.
        candidate_present: bool,
        /// Whether the current state had a fingerprint to compare.
        current_present: bool,
    },
    /// Candidate and current fingerprints matched.
    Matching {
        /// Matched fingerprint.
        fingerprint: StateFingerprint,
    },
    /// Candidate was produced from a stale or mismatched source state.
    Stale {
        /// Candidate source fingerprint.
        candidate: StateFingerprint,
        /// Current-state fingerprint.
        current: StateFingerprint,
    },
}

/// One repair candidate assignment and its diagnostic metadata.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepairCandidate {
    /// Stable candidate ID within the batch.
    pub id: RepairCandidateId,
    /// Source or worker that produced the candidate.
    pub source: RepairSource,
    /// Backend-neutral assignment scoped to the repair subproblem.
    pub assignment: RepairAssignment,
    /// Stable fingerprint of the scoped assignment.
    pub assignment_fingerprint: RepairAssignmentFingerprint,
    /// Zero-based backend rank inside the repair pool.
    pub repair_pool_rank: u64,
    /// Non-authoritative backend estimate.
    #[serde(default)]
    pub score_estimate: Option<MultiLevelScore>,
    /// Candidate-level backend and assembly evidence.
    #[serde(default)]
    pub evidence: Vec<RepairEvidence>,
    /// Assignments removed because they were outside the backend assignment scope.
    #[serde(default)]
    pub ignored_assignment_count: usize,
}

impl RepairCandidate {
    /// Creates a repair candidate.
    #[must_use]
    pub fn new(
        id: impl Into<RepairCandidateId>,
        source: RepairSource,
        assignment: RepairAssignment,
    ) -> Self {
        Self {
            id: id.into(),
            source,
            assignment_fingerprint: assignment.fingerprint(),
            assignment,
            repair_pool_rank: 0,
            score_estimate: None,
            evidence: Vec::new(),
            ignored_assignment_count: 0,
        }
    }

    /// Sets the backend score estimate.
    #[must_use]
    pub fn with_score_estimate(mut self, score_estimate: Option<MultiLevelScore>) -> Self {
        self.score_estimate = score_estimate;
        self
    }

    /// Sets the backend rank inside the repair pool.
    #[must_use]
    pub const fn with_repair_pool_rank(mut self, repair_pool_rank: u64) -> Self {
        self.repair_pool_rank = repair_pool_rank;
        self
    }

    /// Replaces candidate-level evidence.
    #[must_use]
    pub fn with_evidence(mut self, evidence: Vec<RepairEvidence>) -> Self {
        self.evidence = evidence;
        self
    }

    /// Scopes the assignment to the repair subproblem's backend decision entities.
    #[must_use]
    pub(super) fn scoped_to_subproblem(mut self, subproblem: &RepairSubproblem) -> Self {
        let ScopedRepairAssignment {
            assignment,
            ignored_assignment_count,
        } = self
            .assignment
            .scoped_to_entities(subproblem.assignment_scope_entities());
        self.assignment = assignment;
        self.ignored_assignment_count = ignored_assignment_count;
        self.assignment_fingerprint = self.assignment.fingerprint();
        self.evidence.retain(|evidence| {
            !matches!(
                evidence,
                RepairEvidence::RepairAssignmentScoped { .. }
                    | RepairEvidence::RepairPoolCandidateRank { .. }
                    | RepairEvidence::RepairPoolAssignmentFingerprint { .. }
            )
        });
        self.evidence.push(RepairEvidence::RepairPoolCandidateRank {
            candidate: self.id.clone(),
            rank: self.repair_pool_rank,
        });
        self.evidence
            .push(RepairEvidence::RepairPoolAssignmentFingerprint {
                candidate: self.id.clone(),
                fingerprint: self.assignment_fingerprint.clone(),
            });
        if self.ignored_assignment_count > 0 {
            self.evidence.push(RepairEvidence::RepairAssignmentScoped {
                ignored_count: crate::repair::evidence_count(self.ignored_assignment_count),
            });
        }
        self
    }

    /// Compares the candidate source fingerprint with the current state.
    #[must_use]
    pub fn fingerprint_status(
        &self,
        current_fingerprint: Option<&StateFingerprint>,
    ) -> RepairFingerprintStatus {
        self.source.fingerprint_status(current_fingerprint)
    }
}

/// Non-empty repair candidate set.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepairCandidates {
    /// First candidate in deterministic batch order.
    pub first: RepairCandidate,
    /// Remaining candidates in deterministic batch order.
    #[serde(default)]
    pub rest: Vec<RepairCandidate>,
}

#[derive(Debug, Eq, PartialEq)]
struct RepairCandidatesParts {
    first: RepairCandidate,
    rest: Vec<RepairCandidate>,
}

impl RepairCandidates {
    /// Creates a candidate set with exactly one candidate.
    #[must_use]
    pub const fn one(first: RepairCandidate) -> Self {
        Self {
            first,
            rest: Vec::new(),
        }
    }

    /// Creates a candidate set from the first candidate and remaining candidates.
    #[must_use]
    pub const fn new(first: RepairCandidate, rest: Vec<RepairCandidate>) -> Self {
        Self { first, rest }
    }

    /// Creates a candidate set from a non-empty vector.
    #[must_use]
    pub fn from_vec(candidates: Vec<RepairCandidate>) -> Option<Self> {
        let mut candidate_iter = candidates.into_iter();
        let first = candidate_iter.next()?;
        Some(Self::new(first, candidate_iter.collect()))
    }

    /// Returns the number of candidates.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.rest.len() + 1
    }

    /// Returns whether this candidate set is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        false
    }

    /// Returns candidates in deterministic batch order.
    pub fn iter(&self) -> <&Self as IntoIterator>::IntoIter {
        self.into_iter()
    }

    fn into_parts(self) -> RepairCandidatesParts {
        RepairCandidatesParts {
            first: self.first,
            rest: self.rest,
        }
    }

    pub(super) fn scoped_to_subproblem(
        self,
        subproblem: &RepairSubproblem,
    ) -> Result<ScopedRepairCandidates, super::RepairBatchValidationError> {
        let mut seen = BTreeSet::new();
        let mut deduplicated_count = 0;
        let parts = self.into_parts();
        let first = parts
            .first
            .with_repair_pool_rank(0)
            .scoped_to_subproblem(subproblem);
        let mut retained_rest = Vec::with_capacity(parts.rest.len());
        seen.insert(first.assignment_fingerprint.clone());
        for (rank, candidate) in parts.rest.into_iter().enumerate() {
            let portable_rank = one_based_pool_rank(rank)?;
            let scoped = candidate
                .with_repair_pool_rank(portable_rank)
                .scoped_to_subproblem(subproblem);
            if seen.insert(scoped.assignment_fingerprint.clone()) {
                retained_rest.push(scoped);
            } else {
                deduplicated_count += 1;
            }
        }
        Ok(ScopedRepairCandidates {
            candidates: Self::new(first, retained_rest),
            deduplicated_count,
        })
    }
}

fn one_based_pool_rank(source_index: usize) -> Result<u64, super::RepairBatchValidationError> {
    u64::try_from(source_index)
        .ok()
        .and_then(|rank| rank.checked_add(1))
        .ok_or_else(
            || super::RepairBatchValidationError::CandidateRankOutOfRange {
                operands: crate::PortableRankOverflowOperands::from_source_index(
                    source_index,
                    1,
                    u64::MAX,
                ),
            },
        )
}

pub(super) struct ScopedRepairCandidates {
    candidates: RepairCandidates,
    deduplicated_count: usize,
}

impl ScopedRepairCandidates {
    pub(super) const fn candidate_count(&self) -> usize {
        self.candidates.len()
    }

    pub(super) const fn deduplicated_count(&self) -> usize {
        self.deduplicated_count
    }

    pub(super) fn into_candidates(self) -> RepairCandidates {
        self.candidates
    }
}

impl<'candidate> IntoIterator for &'candidate RepairCandidates {
    type IntoIter = std::iter::Chain<
        std::iter::Once<&'candidate RepairCandidate>,
        std::slice::Iter<'candidate, RepairCandidate>,
    >;
    type Item = &'candidate RepairCandidate;

    fn into_iter(self) -> Self::IntoIter {
        std::iter::once(&self.first).chain(self.rest.iter())
    }
}

impl IntoIterator for RepairCandidates {
    type IntoIter =
        std::iter::Chain<std::iter::Once<RepairCandidate>, std::vec::IntoIter<RepairCandidate>>;
    type Item = RepairCandidate;

    fn into_iter(self) -> Self::IntoIter {
        std::iter::once(self.first).chain(self.rest)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::RepairBatchValidationError, one_based_pool_rank};

    #[test]
    #[expect(
        clippy::little_endian_bytes,
        reason = "portable source-index operands are intentionally decoded from little-endian bytes"
    )]
    fn one_based_rank_overflow_retains_source_operands() {
        match one_based_pool_rank(usize::MAX) {
            Ok(rank) => {
                let source_rank = u64::try_from(usize::MAX).expect("source rank fits");
                assert_eq!(rank, source_rank.checked_add(1).expect("rank fits"));
            }
            Err(RepairBatchValidationError::CandidateRankOutOfRange { operands }) => {
                assert!(u128::try_from(usize::MAX).is_ok_and(|source_index| {
                    u128::from_le_bytes(operands.source_index_le_bytes) == source_index
                }));
                assert_eq!(operands.increment, 1);
                assert_eq!(operands.maximum_rank, u64::MAX);
                let encoded = serde_json::to_vec(&operands).expect("encode typed cause operands");
                let decoded: crate::PortableRankOverflowOperands =
                    serde_json::from_slice(&encoded).expect("decode typed cause operands");
                assert_eq!(decoded, operands);
            }
            Err(error) => panic!("unexpected rank construction error: {error}"),
        }
    }
}

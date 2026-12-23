// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Caller-defined proposal refinement after backend scoping and before evaluation.
#![expect(
    clippy::expect_used,
    reason = "closed serde identity is an infallible internal invariant"
)]

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use thiserror::Error;

use crate::{
    DeterministicRng, DomainEvidenceRef, DraftAttemptMeter, DraftAttemptMeterError, LnsOperatorId,
    OperatorVisitId, PreRefinementCandidateOccurrence, RepairAssignment, ReproducibleRng as _,
    SourceLabel,
};

#[derive(Serialize)]
struct RefinementWorkIdentity<'identity> {
    run_id: &'identity str,
    operator_id: &'identity LnsOperatorId,
    source_candidate_id: &'identity crate::RepairCandidateId,
    source_pool_rank: u64,
    source_assignment_fingerprint: &'identity crate::RepairAssignmentFingerprint,
    refinement_path: Vec<StableRefinementPathStep>,
}

#[derive(Serialize)]
struct StableRefinementPathStep {
    visit_ordinal: u64,
    child_ordinal: u64,
}

pub(in crate::lns) fn refinement_work_identity(
    run_id: &str,
    operator_id: &LnsOperatorId,
    occurrence: &PreRefinementCandidateOccurrence,
) -> (crate::RngStreamId, String) {
    let canonical = serde_json::to_vec(&RefinementWorkIdentity {
        run_id,
        operator_id,
        source_candidate_id: &occurrence.source_candidate_id,
        source_pool_rank: occurrence.source_pool_rank,
        source_assignment_fingerprint: &occurrence.source_assignment_fingerprint,
        refinement_path: occurrence
            .refinement_path
            .iter()
            .map(|step| StableRefinementPathStep {
                visit_ordinal: step.visit_ordinal,
                child_ordinal: step.child_ordinal,
            })
            .collect(),
    })
    .expect("closed refinement work identity is infallibly serializable");
    let digest = blake3::hash(&canonical).to_hex().to_string();
    (
        crate::RngStreamId::from(format!("proposal-refinement:{digest}")),
        format!("proposal-refinement:{digest}"),
    )
}

use super::super::{
    ProposalBoundArithmeticOperation, ProposalRealizationBound, ProposalRefinementScheduleConfig,
};

#[path = "refinement/execution.rs"]
mod execution;

pub use execution::{
    ConvergentRefinementAlias, ProposalRefinementExecutionError,
    ProposalRefinementInvocationFailure, ProposalRefinementVisit, RefinedProposalCandidate,
    RefinedProposalCandidates, RefinementCandidatePath,
};

/// Untrusted low-policy output from a [`ProposalRefiner`].
///
/// Core re-scopes and fingerprints the assignment and creates all candidate,
/// rank, lineage, score, and proposal-origin identities.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperatorCandidateDraft {
    /// Proposed backend-neutral assignment.
    pub assignment: RepairAssignment,
    /// Caller-owned provenance label.
    pub source_label: SourceLabel,
    /// Payload-free references to caller-owned typed evidence.
    pub domain_evidence: Vec<DomainEvidenceRef>,
}

/// Solver-owned authority available during one exact refinement invocation.
pub struct OperatorWorkContext {
    visit_id: OperatorVisitId,
    visit_parent: Option<crate::OperatorVisitParent>,
    rng: DeterministicRng,
    draft_attempts: DraftAttemptMeter,
}

/// Final solver-owned deterministic work evidence for one invocation.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OperatorWorkEvidence {
    /// Exact deterministic child stream identity.
    pub rng: crate::RngEvidence,
    /// Exact number of 64-bit RNG words consumed or skipped (modulo 2^128),
    /// serialized as a decimal string for JavaScript-safe parity.
    #[serde(with = "crate::rng::decimal_serde::u128_decimal")]
    pub rng_draws: u128,
    /// Final checked draft-attempt accounting.
    pub draft_attempts: crate::DraftAttemptMeterEvidence,
}

impl OperatorWorkEvidence {
    pub(in crate::lns) const fn is_consistent(&self) -> bool {
        let meter = &self.draft_attempts;
        meter.requested >= meter.reserved
            && meter.reserved <= meter.maximum
            && meter.returned <= meter.reserved
            && meter.discarded == meter.reserved - meter.returned
            && meter.remaining == meter.maximum - meter.reserved
            && meter.exhausted == (meter.reserved == meter.maximum)
    }
}

impl OperatorWorkContext {
    pub(in crate::lns) fn from_parent(
        parent: crate::OperatorVisitParent,
        rng: DeterministicRng,
        draft_attempts: DraftAttemptMeter,
    ) -> Self {
        let visit_id = OperatorVisitId {
            run_id: parent.source_visit().run_id.clone(),
            parent: parent.parent_id(),
            parent_visit_ordinal: 0,
        };
        Self {
            visit_id,
            visit_parent: Some(parent),
            rng,
            draft_attempts,
        }
    }

    /// Returns the exact run-qualified operator visit identity.
    #[must_use]
    pub const fn visit_id(&self) -> &OperatorVisitId {
        &self.visit_id
    }

    pub(in crate::lns) const fn visit_parent(&self) -> Option<&crate::OperatorVisitParent> {
        self.visit_parent.as_ref()
    }

    pub(in crate::lns) fn finish(self) -> OperatorWorkEvidence {
        OperatorWorkEvidence {
            rng: self.rng.evidence(),
            rng_draws: self.rng.draws(),
            draft_attempts: self.draft_attempts.finish(),
        }
    }

    /// Returns the dedicated deterministic child stream for this invocation.
    pub const fn rng(&mut self) -> &mut DeterministicRng {
        &mut self.rng
    }

    /// Reserves exact draft attempts before caller work is performed.
    pub fn reserve_draft_attempts(
        &mut self,
        requested: u64,
    ) -> Result<u64, DraftAttemptMeterError> {
        self.draft_attempts.reserve(requested)
    }

    pub(crate) fn record_returned_drafts(
        &mut self,
        returned: u64,
    ) -> Result<(), DraftAttemptMeterError> {
        self.draft_attempts.record_returned(returned)
    }
}

/// Closed caller-facing failure from one proposal-refinement invocation.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum ProposalRefinerError {
    /// This implementation does not support the exact input occurrence.
    #[error("proposal refiner does not support this input: {code}")]
    Unsupported {
        /// Stable caller-defined diagnostic code.
        code: String,
    },
    /// The implementation failed without producing authoritative output.
    #[error("proposal refiner failed: {code}")]
    Failed {
        /// Stable caller-defined diagnostic code.
        code: String,
    },
    /// Checked draft-attempt accounting rejected the requested work.
    #[error(transparent)]
    Work(#[from] DraftAttemptMeterError),
}

/// Role-specific caller implementation that refines one scoped repair candidate.
pub trait ProposalRefiner<P> {
    /// Stable runtime identity joined to serialized schedule entries.
    fn operator_id(&self) -> &LnsOperatorId;

    /// Immutable maximum output multiplicity supported per input.
    fn max_outputs_per_input(&self) -> u64;

    /// Produces untrusted drafts without mutable domain authority.
    fn refine(
        &mut self,
        problem: &P,
        occurrence: &PreRefinementCandidateOccurrence,
        context: &mut OperatorWorkContext,
    ) -> Result<Vec<OperatorCandidateDraft>, ProposalRefinerError>;
}

struct RegisteredRefiner<P> {
    operator_id: LnsOperatorId,
    implementation: Box<dyn ProposalRefiner<P>>,
}

/// Heterogeneous runtime implementations keyed by stable operator identity.
pub struct ProposalRefinerRegistry<P> {
    entries: Vec<RegisteredRefiner<P>>,
}

impl<P> ProposalRefinerRegistry<P> {
    /// Validates and registers caller implementations in supplied order.
    pub fn new(
        implementations: Vec<Box<dyn ProposalRefiner<P>>>,
    ) -> Result<Self, ProposalRefinementPreflightError> {
        let mut identities = BTreeSet::new();
        let mut entries = Vec::with_capacity(implementations.len());
        for implementation in implementations {
            let operator_id = implementation.operator_id().clone();
            if operator_id.as_str().is_empty() {
                return Err(ProposalRefinementPreflightError::EmptyRuntimeId);
            }
            if !identities.insert(operator_id.clone()) {
                return Err(ProposalRefinementPreflightError::DuplicateRuntimeId { operator_id });
            }
            entries.push(RegisteredRefiner {
                operator_id,
                implementation,
            });
        }
        Ok(Self { entries })
    }

    /// Joins enabled schedule layers to exact runtime implementations.
    ///
    /// Disabled entries do not require a registered implementation. Unused
    /// registered implementations are permitted.
    pub fn preflight(
        &self,
        schedule: &ProposalRefinementScheduleConfig,
    ) -> Result<ProposalRefinementBinding, ProposalRefinementPreflightError> {
        schedule.validate()?;
        let runtime_indices: BTreeMap<_, _> = self
            .entries
            .iter()
            .enumerate()
            .map(|(index, entry)| (entry.operator_id.clone(), index))
            .collect();
        let mut layers = Vec::new();
        let mut multiplicity = 1_u64;
        let mut visits_per_backend_candidate = 0_u64;
        for (schedule_slot, configured) in (0_u64..).zip(&schedule.entries) {
            if !configured.enabled {
                continue;
            }
            let Some(&registry_index) = runtime_indices.get(&configured.operator_id) else {
                return Err(ProposalRefinementPreflightError::MissingEnabledRuntime {
                    operator_id: configured.operator_id.clone(),
                    schedule_slot,
                });
            };
            let declared = self.entries[registry_index]
                .implementation
                .max_outputs_per_input();
            if declared != configured.max_outputs_per_input {
                return Err(ProposalRefinementPreflightError::MultiplicityMismatch {
                    operator_id: configured.operator_id.clone(),
                    configured: configured.max_outputs_per_input,
                    runtime: declared,
                });
            }
            if declared == 0 {
                return Err(ProposalRefinementPreflightError::ZeroMultiplicity {
                    operator_id: configured.operator_id.clone(),
                });
            }
            visits_per_backend_candidate =
                visits_per_backend_candidate
                    .checked_add(multiplicity)
                    .ok_or(ProposalRefinementPreflightError::ArithmeticOverflow {
                        operation: ProposalBoundArithmeticOperation::Add,
                        left: visits_per_backend_candidate,
                        right: multiplicity,
                    })?;
            multiplicity = multiplicity.checked_mul(declared).ok_or(
                ProposalRefinementPreflightError::ArithmeticOverflow {
                    operation: ProposalBoundArithmeticOperation::Multiply,
                    left: multiplicity,
                    right: declared,
                },
            )?;
            layers.push(ProposalRefinementLayerBinding {
                schedule_slot,
                registry_index,
                operator_id: configured.operator_id.clone(),
                config: configured.clone(),
            });
        }
        Ok(ProposalRefinementBinding {
            layers,
            multiplicity,
            visits_per_backend_candidate,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ProposalRefinementLayerBinding {
    schedule_slot: u64,
    registry_index: usize,
    operator_id: LnsOperatorId,
    config: super::super::ProposalRefinementScheduleEntry,
}

/// Opaque registry/config authority validated before refinement or mutation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProposalRefinementBinding {
    layers: Vec<ProposalRefinementLayerBinding>,
    multiplicity: u64,
    visits_per_backend_candidate: u64,
}

/// Solver-private pairing of a validated binding and its exact runtime registry.
pub(in crate::lns) struct ProposalRefinementRuntime<'runtime, P> {
    registry: &'runtime mut ProposalRefinerRegistry<P>,
    binding: ProposalRefinementBinding,
    seed: u64,
    evidence_policy: crate::LnsEvidencePolicyConfig,
}

impl<'runtime, P> ProposalRefinementRuntime<'runtime, P> {
    pub(crate) const fn new(
        registry: &'runtime mut ProposalRefinerRegistry<P>,
        binding: ProposalRefinementBinding,
        seed: u64,
        evidence_policy: crate::LnsEvidencePolicyConfig,
    ) -> Self {
        Self {
            registry,
            binding,
            seed,
            evidence_policy,
        }
    }

    pub(in crate::lns) const fn parts(
        &mut self,
    ) -> (
        &mut ProposalRefinerRegistry<P>,
        &ProposalRefinementBinding,
        u64,
        &crate::LnsEvidencePolicyConfig,
    ) {
        (
            self.registry,
            &self.binding,
            self.seed,
            &self.evidence_policy,
        )
    }
}

impl ProposalRefinementBinding {
    pub(in crate::lns) const fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    pub(crate) fn max_draft_attempts(&self, schedule_slot: u64) -> Option<u64> {
        self.layers
            .iter()
            .find(|layer| layer.schedule_slot == schedule_slot)
            .map(|layer| layer.config.max_draft_attempts_per_invocation)
    }

    /// Returns enabled layer identities in canonical schedule order.
    pub fn operator_ids(&self) -> impl ExactSizeIterator<Item = &LnsOperatorId> {
        self.layers.iter().map(|layer| &layer.operator_id)
    }

    /// Applies the checked configured expansion to the base proposal bound.
    pub fn compose_bound(
        &self,
        base: ProposalRealizationBound,
    ) -> Result<ProposalRealizationBound, ProposalRefinementPreflightError> {
        let max_realized_proposals = base
            .max_realized_proposals
            .checked_mul(self.multiplicity)
            .ok_or(ProposalRefinementPreflightError::ArithmeticOverflow {
                operation: ProposalBoundArithmeticOperation::Multiply,
                left: base.max_realized_proposals,
                right: self.multiplicity,
            })?;
        let refinement_visits = base
            .max_realized_proposals
            .checked_mul(self.visits_per_backend_candidate)
            .ok_or(ProposalRefinementPreflightError::ArithmeticOverflow {
                operation: ProposalBoundArithmeticOperation::Multiply,
                left: base.max_realized_proposals,
                right: self.visits_per_backend_candidate,
            })?;
        let max_operator_visits = base
            .max_operator_visits
            .checked_add(refinement_visits)
            .ok_or(ProposalRefinementPreflightError::ArithmeticOverflow {
                operation: ProposalBoundArithmeticOperation::Add,
                left: base.max_operator_visits,
                right: refinement_visits,
            })?;
        Ok(ProposalRealizationBound {
            max_realized_proposals,
            max_operator_visits,
        })
    }
}

/// Invalid runtime registry, schedule binding, or expansion bound.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum ProposalRefinementPreflightError {
    /// Serialized search schedule invariants were invalid.
    #[error(transparent)]
    SearchConfig(#[from] super::super::LnsSearchConfigError),
    /// A runtime implementation has no stable identity.
    #[error("proposal-refiner runtime identity is empty")]
    EmptyRuntimeId,
    /// A runtime identity occurs more than once.
    #[error("duplicate proposal-refiner runtime identity {operator_id}")]
    DuplicateRuntimeId {
        /// Repeated stable runtime identity.
        operator_id: LnsOperatorId,
    },
    /// An enabled schedule entry has no runtime implementation.
    #[error("enabled proposal refiner {operator_id} at slot {schedule_slot} is not registered")]
    MissingEnabledRuntime {
        /// Missing stable runtime identity.
        operator_id: LnsOperatorId,
        /// Zero-based configured layer slot.
        schedule_slot: u64,
    },
    /// Runtime and serialized output capabilities disagree.
    #[error(
        "proposal refiner {operator_id} declares runtime multiplicity {runtime}, configured {configured}"
    )]
    MultiplicityMismatch {
        /// Stable runtime/config identity.
        operator_id: LnsOperatorId,
        /// Serialized per-input maximum.
        configured: u64,
        /// Runtime implementation's immutable maximum.
        runtime: u64,
    },
    /// Enabled output multiplicity must be nonzero.
    #[error("proposal refiner {operator_id} declares zero output multiplicity")]
    ZeroMultiplicity {
        /// Stable runtime/config identity.
        operator_id: LnsOperatorId,
    },
    /// Checked canonical bound arithmetic overflowed.
    #[error("proposal-refinement bound {operation:?} overflow for {left} and {right}")]
    ArithmeticOverflow {
        /// Checked operation that overflowed.
        operation: ProposalBoundArithmeticOperation,
        /// Left canonical operand.
        left: u64,
        /// Right canonical operand.
        right: u64,
    },
}

#[cfg(test)]
#[path = "refinement/behavior_tests.rs"]
mod behavior_tests;
#[cfg(test)]
#[path = "refinement/tests.rs"]
mod tests;

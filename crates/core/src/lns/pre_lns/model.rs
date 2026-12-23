// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    DomainEvidenceRef, EntityId, LnsOperatorId, OperatorCandidateDraft, OperatorVisitId,
    RepairAssignmentFingerprint, SearchStateVisitIdentity,
};

/// Selection record schema implemented by this build.
pub const PRE_LNS_SELECTION_SCHEMA_VERSION: u32 = 2;

/// Caller-defined lifecycle family requiring a registry bundle.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperatorLifecycleKind {
    /// Pre-LNS seed improvement.
    PreLns,
    /// Post-repair proposal refinement.
    Refinement,
}

/// Validated, canonical assignment scope for one pre-LNS visit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PreLnsAssignmentScope {
    entities: Vec<EntityId>,
}

impl PreLnsAssignmentScope {
    /// Validates a nonempty, duplicate-free list and canonicalizes it by entity ID.
    pub fn new(mut entities: Vec<EntityId>) -> Result<Self, PreLnsScopeError> {
        if entities.is_empty() {
            return Err(PreLnsScopeError::Empty);
        }
        if entities.iter().any(|entity| entity.as_str().is_empty()) {
            return Err(PreLnsScopeError::EmptyEntityId);
        }
        entities.sort();
        let original_len = entities.len();
        entities.dedup();
        if entities.len() != original_len {
            return Err(PreLnsScopeError::DuplicateEntity);
        }
        Ok(Self { entities })
    }

    /// Canonical decision entities.
    #[must_use]
    pub fn entities(&self) -> &[EntityId] {
        &self.entities
    }
}

/// Invalid pre-LNS assignment scope.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq, Serialize, Deserialize)]
pub enum PreLnsScopeError {
    /// No decision entity was supplied.
    #[error("pre-LNS assignment scope is empty")]
    Empty,
    /// One entity has no stable identity.
    #[error("pre-LNS assignment scope contains an empty entity ID")]
    EmptyEntityId,
    /// One stable entity occurs more than once.
    #[error("pre-LNS assignment scope contains a duplicate entity")]
    DuplicateEntity,
}

/// Domain response when core requests pre-LNS assignment authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PreLnsScopeOutcome {
    /// Valid scope for the current coherent state.
    Eligible(PreLnsAssignmentScope),
    /// Domain-specific preconditions are currently false.
    Ineligible,
    /// This domain does not implement pre-LNS heuristics.
    Unsupported,
    /// Domain failed while deriving the scope.
    Failed {
        /// Stable domain diagnostic code.
        code: String,
    },
}

/// Failure declared by one caller heuristic invocation.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum PreLnsHeuristicError {
    /// Heuristic does not support the exact scope/state.
    #[error("pre-LNS heuristic unsupported: {code}")]
    Unsupported {
        /// Stable caller diagnostic code.
        code: String,
    },
    /// Heuristic failed without authoritative output.
    #[error("pre-LNS heuristic failed: {code}")]
    Failed {
        /// Stable caller diagnostic code.
        code: String,
    },
    /// Checked deterministic work accounting failed.
    #[error(transparent)]
    Work(#[from] crate::DraftAttemptMeterError),
}

/// Caller-defined deterministic seed-improvement heuristic.
pub trait PreLnsHeuristic<P> {
    /// Stable runtime identity joined to serialized schedule entries.
    fn operator_id(&self) -> &LnsOperatorId;
    /// Immutable maximum output multiplicity for one visit.
    fn max_drafts_per_visit(&self) -> u64;
    /// Produces untrusted scoped drafts without mutable domain access.
    fn propose(
        &mut self,
        problem: &P,
        scope: &PreLnsAssignmentScope,
        context: &mut crate::OperatorWorkContext,
    ) -> Result<Vec<OperatorCandidateDraft>, PreLnsHeuristicError>;
}

/// Solver-owned identity of one normalized pre-LNS candidate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PreLnsCandidateOrigin {
    /// Caller-owned run identity.
    pub run_id: String,
    /// Configured schedule slot, retained as evidence only.
    pub schedule_slot: usize,
    /// Exact producing visit.
    pub producing_operator_visit: OperatorVisitId,
    /// Dense canonical candidate rank.
    pub candidate_rank: u64,
    /// Stable candidate identity.
    pub candidate_id: String,
    /// Scoped assignment fingerprint.
    pub assignment_fingerprint: RepairAssignmentFingerprint,
    /// Caller-owned evidence references.
    pub domain_evidence: Vec<DomainEvidenceRef>,
}

/// Exhaustive normalized outcome of one draft returned by a pre-LNS visit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PreLnsCandidateLedgerOutcome {
    /// The scoped assignment was empty and therefore was not trial-applied.
    Identity,
    /// The trial was applied and rolled back, but explicitly not measured.
    Refused {
        /// Complete original domain diagnostic; never a score substitute.
        refusal: crate::TrialRefusalEvidence,
    },
    /// The candidate was trial-applied and authoritatively scored.
    Trial {
        /// Authoritative score observed during the reversible trial.
        score: crate::EvaluatedScore,
        /// Whether this trial strictly improved the source score.
        strict_improvement: bool,
        /// Whether this exact normalized occurrence was subsequently selected.
        selected: bool,
    },
}

/// One dense normalized draft occurrence in returned order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PreLnsCandidateLedgerEntry {
    /// Dense zero-based returned rank.
    pub candidate_rank: u64,
    /// Solver-owned occurrence identity.
    pub candidate_id: String,
    /// Fingerprint of the scoped assignment, including identity assignments.
    pub assignment_fingerprint: RepairAssignmentFingerprint,
    /// Caller-owned source label retained without interpretation.
    pub source_label: crate::SourceLabel,
    /// Caller-owned payload-free evidence references.
    pub domain_evidence: Vec<DomainEvidenceRef>,
    /// Complete normalized disposition.
    pub outcome: PreLnsCandidateLedgerOutcome,
}

/// Complete candidate ledger for one configured visit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PreLnsCandidateLedger {
    /// Exact number of normalized returned drafts.
    pub normalized_draft_count: u64,
    /// Exact number of nonidentity reversible trial applications.
    pub trial_apply_count: u64,
    /// Every normalized occurrence in dense returned order.
    pub entries: Vec<PreLnsCandidateLedgerEntry>,
}

impl PreLnsCandidateLedger {
    pub(super) const fn empty() -> Self {
        Self {
            normalized_draft_count: 0,
            trial_apply_count: 0,
            entries: Vec::new(),
        }
    }
}

/// Closed normal reason why a visit committed no candidate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PreLnsNoSelectionReason {
    /// Heuristic returned no draft.
    EmptyBatch,
    /// Every draft was an identity assignment.
    IdentityOnly,
    /// Valid candidates did not strictly improve the current score.
    NoStrictImprovement,
    /// Every nonidentity trial was explicitly refused before measurement.
    AllTrialsRefused,
    /// Scope was ineligible.
    Ineligible,
    /// A policy-continuable invocation outcome occurred.
    Incomplete,
}

/// Versioned canonical result of one configured pre-LNS visit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum PreLnsSelectionRecord {
    /// Exactly one strict improvement was committed.
    Selected {
        /// Embedded schema version.
        schema_version: u32,
        /// Searchable source state.
        source_visit: SearchStateVisitIdentity,
        /// Exact normalized candidate/application origin.
        origin: Box<PreLnsCandidateOrigin>,
        /// Authoritative selected score.
        score: crate::EvaluatedScore,
        /// Exhaustive normalized candidates considered by this visit.
        ledger: PreLnsCandidateLedger,
    },
    /// No candidate was committed.
    NoSelection {
        /// Embedded schema version.
        schema_version: u32,
        /// Searchable source state.
        source_visit: SearchStateVisitIdentity,
        /// Exact run-root operator visit that produced no selection.
        producing_operator_visit: crate::OperatorVisitId,
        /// Closed normal reason.
        reason: PreLnsNoSelectionReason,
        /// Exhaustive normalized candidates considered by this visit.
        ledger: PreLnsCandidateLedger,
    },
}

/// Schema version for [`PreLnsSelectionTransition`].
pub const PRE_LNS_SELECTION_TRANSITION_SCHEMA_VERSION: u32 = 1;

/// Canonical stream event joining one pre-LNS visit to its selection outcome.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PreLnsSelectionTransition {
    /// Gap-free canonical decision-stream ordinal.
    pub record_ordinal: crate::DecisionRecordOrdinal,
    /// Exact transition schema implemented by this build.
    pub schema_version: u32,
    /// Solver-owned selection record for the completed visit.
    pub selection: PreLnsSelectionRecord,
    /// Newly minted coherent state after a selected commit; absent for no selection.
    pub resulting_visit: Option<SearchStateVisitIdentity>,
    /// Authoritative coherent score after this visit.
    pub resulting_score: crate::EvaluatedScore,
    /// Resulting coherent-state fingerprint when supported.
    pub resulting_fingerprint: Option<crate::StateFingerprint>,
}

/// Transactional pre-LNS orchestration failure.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum PreLnsExecutionError {
    /// Scope derivation or validation failed closed.
    #[error("pre-LNS scope failed: {code}")]
    ScopeFailed {
        /// Stable domain diagnostic code.
        code: String,
    },
    /// A draft escaped the validated scope.
    #[error("pre-LNS draft escaped its assignment scope")]
    ScopeViolation,
    /// Candidate cardinality exceeded its admitted bound.
    #[error("pre-LNS heuristic returned {actual} drafts; maximum is {maximum}")]
    DraftBoundExceeded {
        /// Actual returned draft count.
        actual: u64,
        /// Configured admitted maximum.
        maximum: u64,
    },
    /// Canonical identity arithmetic overflowed.
    #[error("pre-LNS canonical identity arithmetic overflowed")]
    IdentityOverflow,
    /// Authoritative score validation failed.
    #[error(transparent)]
    Score(#[from] crate::lns::score_state::LnsScoreStateError),
    /// Score comparison failed.
    #[error(transparent)]
    ScoreComparison(#[from] crate::ScoreComparisonError),
    /// Trial rollback did not reproduce the prior fingerprint.
    #[error("pre-LNS trial rollback did not reproduce the prior state fingerprint")]
    RollbackFingerprintMismatch,
    /// Selected reapplication did not reproduce its trial score or fingerprint.
    #[error("pre-LNS selected reapplication did not reproduce its trial result")]
    SelectedMismatch,
    /// Invocation outcome terminated the run under configured policy.
    #[error("pre-LNS heuristic {operator_id} terminated after {outcome}")]
    Terminated {
        /// Stable operator identity.
        operator_id: LnsOperatorId,
        /// Closed failure outcome detail.
        outcome: String,
    },
    /// Registry/binding changed after preflight.
    #[error("pre-LNS registry binding mismatch at schedule slot {schedule_slot}")]
    RegistryBindingMismatch {
        /// Configured schedule slot whose runtime no longer matched.
        schedule_slot: usize,
    },
    /// Objective capture or compensation failed.
    #[error(transparent)]
    ObjectiveTransaction(Box<PreLnsObjectiveTransactionError>),
    /// Internal canonical serialization failed.
    #[error("pre-LNS canonical serialization failed: {reason}")]
    CanonicalSerialization {
        /// Serializer diagnostic.
        reason: String,
    },
    /// Observed deterministic work exceeded its preregistered maximum.
    #[error("pre-LNS observed {field}={observed} exceeds admitted maximum {maximum}")]
    ResourceLimitExceeded {
        /// Named resource counter.
        field: &'static str,
        /// Observed value.
        observed: u64,
        /// Admitted maximum.
        maximum: u64,
    },
}

/// Primary pre-LNS objective failure, preserved independently of compensation.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum PreLnsObjectivePrimaryError {
    /// Trial evaluation failed after application.
    #[error("trial objective capture failed: {source}")]
    TrialCapture {
        /// Exact authoritative capture failure.
        source: Box<crate::LnsRunError>,
    },
    /// Selected reapplication failed its atomic capture contract.
    #[error("selected objective capture failed: {source}")]
    SelectedCapture {
        /// Exact selected-capture failure.
        source: crate::SelectedCommitCaptureError,
    },
    /// Selected reapplication produced a different state fingerprint.
    #[error("selected reapplication fingerprint differs from its trial")]
    SelectedFingerprintMismatch,
    /// A successful trial could not be verified after rollback.
    #[error("trial rollback objective verification failed: {source}")]
    TrialRestoreVerification {
        /// Exact restore verification failure.
        source: crate::ObjectiveRestoreCaptureError,
    },
}

/// Primary objective failure with optional rollback-verification failure.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
#[error(
    "pre-LNS objective transaction failed: {primary}; restore verification: {restore_verification:?}"
)]
pub struct PreLnsObjectiveTransactionError {
    /// First lifecycle failure.
    pub primary: PreLnsObjectivePrimaryError,
    /// Compensation verification failure, when compensation could not be proven.
    pub restore_verification: Option<crate::ObjectiveRestoreCaptureError>,
}

impl From<PreLnsObjectiveTransactionError> for PreLnsExecutionError {
    fn from(error: PreLnsObjectiveTransactionError) -> Self {
        Self::ObjectiveTransaction(Box::new(error))
    }
}

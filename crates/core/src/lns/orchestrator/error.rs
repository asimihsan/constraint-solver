// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Typed LNS orchestration failures.

use thiserror::Error;

/// Failure before or during authoritative LNS state validation.
///
/// Serialization preserves the complete failure and every nested cause for
/// downstream diagnostic capture. Decoded evidence cannot reconstruct this
/// runtime error or any producer-only refusal it contains.
///
/// ```compile_fail
/// let _: constraint_solver_core::LnsRunError =
///     serde_json::from_str("\"IdentityIntegerOverflow\"").unwrap();
/// ```
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum LnsRunError {
    /// Enabled lifecycle has no matching public registry bundle.
    #[error("enabled {lifecycle:?} lifecycle requires an operator registry bundle")]
    OperatorRegistryRequired {
        /// Missing lifecycle family.
        lifecycle: crate::OperatorLifecycleKind,
    },
    /// A platform-sized occurrence cannot be represented canonically.
    #[error("LNS occurrence ordinal exceeds canonical u64 identity")]
    IdentityIntegerOverflow,
    /// An accepted or restored state lost the proposal occurrence that owns it.
    #[error("{transition:?} state transition is missing its exact proposal origin")]
    MissingStateOrigin {
        /// Transition family that must have supplied an origin.
        transition: LnsStateOriginTransition,
    },
    /// An exploration restore failure left the outer root unverified.
    #[error("exploration at iteration {iteration} did not recover its live root")]
    ExplorationRootUnverified {
        /// Iteration which owns the failed exploration.
        iteration: u64,
        /// Score of the root before exploration.
        expected_score: Box<crate::EvaluatedScore>,
        /// Score of the mutable state after recovery.
        observed_score: Box<crate::EvaluatedScore>,
        /// Fingerprint supplied for the root before exploration.
        expected_fingerprint: Option<crate::StateFingerprint>,
        /// Fingerprint observed after recovery, if available.
        observed_fingerprint: Option<crate::StateFingerprint>,
    },
    /// An authoritative score violated LNS invariants.
    #[error(transparent)]
    Score(#[from] crate::lns::score_state::LnsScoreStateError),
    /// Acceptance state rejected initialization or synchronization.
    #[error(transparent)]
    Acceptance(#[from] crate::MultiLevelAcceptanceFailure),
    /// Caller-owned decision context was invalid.
    #[error(transparent)]
    DecisionContext(#[from] crate::LnsDecisionEvidenceContextError),
    /// Final decision records did not form a canonical stream.
    #[error(transparent)]
    DecisionStream(#[from] crate::LnsDecisionStreamError),
    /// Canonical search configuration was invalid.
    #[error(transparent)]
    SearchConfig(#[from] crate::LnsSearchConfigError),
    /// Whole-run evidence capacity could not be bounded.
    #[error(transparent)]
    DecisionEvidenceCapacity(#[from] crate::LnsDecisionEvidenceCapacityError),
    /// Objective evaluator failed to capture authoritative state.
    #[error(transparent)]
    ObjectiveCapture(#[from] crate::ObjectiveObservationCaptureError),
    /// A declared refusal could not be recovered because rollback verification failed.
    #[error("trial refusal {refusal}; rollback verification failed: {source}")]
    TrialRefusalRollback {
        /// Original producer declaration, preserved whole.
        refusal: crate::DeclaredTrialRefusal,
        /// Exact compensation verification failure.
        source: crate::ObjectiveRestoreCaptureError,
    },
    /// Objective snapshot violated its contract.
    #[error(transparent)]
    ObjectiveObservation(#[from] crate::ObjectiveObservationValidationError),
    /// Proposal objective attribution was inconsistent.
    #[error(transparent)]
    ObjectiveAttribution(#[from] crate::ObjectiveAttributionError),
    /// Enabled objective evidence lost an atomic pair.
    #[error("enabled objective evidence requires an installed current and best pair")]
    ObjectiveRuntimePairMissing,
    /// Selected reapplication did not reproduce its trial pair.
    #[error(transparent)]
    SelectedCommitCapture(#[from] crate::SelectedCommitCaptureError),
    /// Exploration restore did not reproduce its objective pair.
    #[error(transparent)]
    ExplorationObjectiveRestore(#[from] crate::ExplorationObjectiveRestoreError),
    /// Archive restore did not reproduce its objective pair.
    #[error(transparent)]
    ArchiveObjectiveRestore(#[from] crate::ArchiveObjectiveRestoreError),
    /// Terminal restore did not reproduce its objective pair.
    #[error(transparent)]
    TerminalObjectiveRestore(#[from] crate::TerminalObjectiveRestoreError),
    /// Objective capture was enabled without an evaluator.
    #[error("enabled objective observation capture requires an objective-state evaluator")]
    ObjectiveEvaluatorRequired,
    /// Objective-aware execution lacked an enabled contract.
    #[error("objective-aware LNS requires an enabled objective observation contract")]
    ObjectiveContractRequired,
    /// Exact selector invocation evidence was unavailable or invalid.
    #[error(transparent)]
    OperatorSelectionTranscript(#[from] crate::OperatorSelectionTranscriptError),
    /// Caller-defined roles lacked decision context.
    #[error("enabled caller-defined operator roles require decision-evidence context")]
    DecisionContextRequired,
    /// Enabled refinement lacked a runtime registry.
    #[error("enabled proposal refinement requires a runtime refiner registry")]
    ProposalRefinerRegistryRequired,
    /// Registry and schedule failed pre-LNS preflight.
    #[error(transparent)]
    PreLnsPreflight(#[from] crate::PreLnsPreflightError),
    /// Pre-LNS execution failed transactionally.
    #[error(transparent)]
    PreLnsExecution(#[from] crate::PreLnsExecutionError),
    /// Decision context named another validated configuration.
    #[error("decision context config {context_id} does not match validated config {validated_id}")]
    DecisionContextConfigMismatch {
        /// Context-declared configuration identity.
        context_id: String,
        /// Canonical validated configuration SHA-256.
        validated_id: String,
    },
    /// A predecision provider request or response failed closed.
    #[error(transparent)]
    PredecisionProvider(#[from] crate::PredecisionProviderRequestError),
    /// Run-start configuration authority failed validation or selection.
    #[error(transparent)]
    PredecisionRunStart(#[from] crate::PredecisionRunStartValidationError),
    /// The selected runtime selector cannot expose its exact pre-RNG actions.
    #[error("predecision capture requires an exact selector action projection")]
    PredecisionOperatorProjectionUnavailable,
    /// Opt-in phase-root observation could not be preflighted.
    #[error(transparent)]
    PhaseRootObservation(#[from] crate::PhaseRootObservationError),
    /// Ordinary predecision capture does not silently omit exploration branches.
    #[error("ordinary predecision capture does not support enabled exploration")]
    PredecisionExplorationUnsupported,
    #[error(transparent)]
    /// Registry and schedule failed refinement preflight.
    ProposalRefinementPreflight(#[from] crate::ProposalRefinementPreflightError),
    #[error(transparent)]
    /// Buffered refinement failed closed.
    ProposalRefinementExecution(#[from] crate::ProposalRefinementExecutionError),
}

/// Transition families that must establish a proposal-owned state origin.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub enum LnsStateOriginTransition {
    /// Accepted ordinary proposal application.
    AcceptedProposal,
    /// Committed exploration trajectory.
    ExplorationCommit,
    /// Successful archive restoration.
    ArchiveRestore,
}

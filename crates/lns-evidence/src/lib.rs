// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Readable, structurally validated LNS v2 run evidence.
//!
//! The engine owns lifecycle transitions and calls [`EventRecorder::record`]
//! once for each owned run-start, transaction, and terminal event. This crate
//! owns only the readable wire model, strict decoding, typed run analysis, and a
//! recorder that retains that event stream until the caller asks for a
//! validated [`RunEvidenceV2`]. It does not assign an opaque semantic key to a
//! run or configuration.

mod acceptance;
mod analysis;
mod error;
mod kernel_adapter;
mod model;
mod proposal_model;
mod recorder;
mod validate;
mod value;
mod work_model;
mod work_validation;

pub use acceptance::{
    AcceptancePolicyEvidence, EvidenceHistoryLength, InvalidEvidenceHistoryLength,
};
pub use analysis::{
    AccountingRejectionAnalysis, ActionAnalysis, ActionCoverage, AnalysisCounts,
    CountedRemainingSnapshots, CountedRunWork, OperatorAnalysis, PhaseAnalysis,
    PhaseAnalysisCounts, PhaseOutcomeClass, PortfolioAnalysis, PortfolioCoverage,
    RemainingSnapshots, RunAnalysis, StructurallyPresent, WorkIntegrity, WorkReplayed,
    WorkSnapshots, analyze_counted_run_with_work, analyze_run, analyze_run_with_work,
};
pub use error::{EvidenceError, RecorderError, ValidationError};
/// Exact readable phase-work projection for one kernel problem.
pub use kernel_adapter::{
    DefaultKernelEvidenceProjection, KernelEvidenceProblem, KernelEvidenceProjection,
    KernelLifecycleWork, ProjectedWorkSpec,
};
#[doc(hidden)]
pub use kernel_adapter::{ProjectedPhase, ProjectedProblem};
pub use model::{
    ActionEvidence, AttemptedCandidateEvidence, CandidateEvidence, CandidateValidationError,
    DecisionOutcome, ExhaustionCause, FinalValidationFailureEvidence, PassCause, ProtocolRejection,
    RunEvidenceV2, RunStartEvidence, StateEvidence, TerminalCause, TerminalEvidence,
    TransactionEvidence, TransactionOutcome, UnavailableActionEvidence, UnavailableCause,
};
pub use model::{
    ActionOrdinal, CandidateOrdinal, IterationOrdinal, RunOrdinal, StateOrdinal, TransactionOrdinal,
};
pub use proposal_model::{
    AccountingRejectionEvidence, ActionFactsEvidence, CandidateAttemptFactsEvidence,
    CandidateRelationsEvidence, ChangedValueEvidence, CompletionErrorEvidence,
    DistinctPrivateBindingEvidence, ExactProposalTerminalEvidence, OperatorSelectionErrorEvidence,
    OperatorSelectionRejectionEvidence, PhaseAccountingErrorEvidence, PrefixErrorEvidence,
    ProposalEvidenceValidation, ProposalEvidenceValidationError, ProposalProgressEvidence,
    RelationEdgeEvidence, RelationEdgesErrorEvidence, RelationPrefixEvidence,
    SelectedOperatorEvidence, SelectionCompositionEvidence, WorkAccountingErrorEvidence,
};
pub use recorder::{EngineEvent, EventRecorder, TerminalEventEvidence};
pub use value::{
    CountedWorkErrorEvidence, EvaluationEvidence, EvidenceValue, PhaseAllowanceExceededEvidence,
    PhaseFailureCodeEvidence, PhaseFailureEvidence,
};
pub use work_model::{
    ExecutionDisposition, LifecyclePhaseEvidence, PhaseKind, PhaseUnavailableCause,
    PhaseWorkEvidence, PhaseWorkOutcome, PhaseWorkRemainingEvidence, PhaseWorkVectorEvidence,
    RunWorkEvidence, TerminalWorkEvidence, TransactionWorkEvidence,
};
pub use work_validation::{
    CountedAccountingError, CountedAccountingErrorView, CountedAccountingRejectionView,
    CountedPhaseAccountingErrorView, CountedPhaseOutcome, CountedPhaseReport, CountedReceiptView,
    CountedRemaining, CountedTerminalView, CountedUnavailableCause, CountedWorkCursor,
    CountedWorkValidationError, CountedWorkValidationPolicy, WorkValidationError,
    WorkValidationPolicy,
};

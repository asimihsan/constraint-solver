// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Problem vocabulary and model layer for the constraint solver.
//!
//! This crate holds the serde-heavy, mostly-pure-data lower layer of
//! `constraint-solver-core`: identifiers, scores, budgets, capabilities, the
//! CP/candidate-selection model IR with its lowering reports, search origins,
//! assignment checking, and the solve front door. `constraint-solver-core` re-exports
//! items at their historical paths. Evidence consumers can depend on this
//! layer directly.

pub mod backend_evidence;
pub mod budget;
pub mod candidate_selection;
mod candidate_selection_search_work;
pub mod capabilities;
pub mod checking;
pub mod dense_components;
pub mod evidence_fragment;
pub mod exact;
pub mod exploration_phase_validation;
mod exploration_probe;
pub mod ids;
pub mod model;
mod operator_selection;
pub mod policy;
pub mod problem;
mod repair_evidence;
mod repair_report_operands;
pub mod result;
pub mod score;
pub mod search_origin;
pub mod solve;
pub mod telemetry;

pub use backend_evidence::{
    BackendDiagnosticCause, BackendDiagnosticPhase, BackendEncodingKind, BackendEncodingMetric,
    BackendEvidence, BackendSlot, CandidateSelectionBackendFailurePhase,
    CandidateSelectionCanonicalizationState, CandidateSelectionObjectiveEncodingCause,
    CandidateSelectionOutcomeProjectionCause, CandidateSelectionPreparationCause,
    CandidateSelectionRestorationCause, CandidateSelectionRestorationObservation,
    CandidateSelectionSearchCause, CandidateSelectionSearchInvariant,
    CandidateSelectionTerminalCause, PortableRankOverflowOperands,
};
pub use budget::{
    CpSolveBudget, CpSolveBudgetLegacyV1, CpSolveBudgetProjection, CpSolveBudgetValue,
    SEARCH_BUDGET_SCHEMA_VERSION, SearchBudget, SearchCycleKind, SearchCycleLimits,
    SolveBudgetScope,
};
#[cfg(feature = "retention-study")]
pub use candidate_selection::AssignmentCoverageStudyMechanism;
pub use candidate_selection::{
    AssignmentPoolEntry, AssignmentPoolMetadata, BoundedCandidatePool, CandidateConflict,
    CandidateCost, CandidateCostSource, CandidateRef, CandidateSelectionAssignment,
    CandidateSelectionAssignmentsDisposition, CandidateSelectionBackend,
    CandidateSelectionCandidate, CandidateSelectionCommonEvidence, CandidateSelectionContradiction,
    CandidateSelectionContradictionAbsence, CandidateSelectionContradictionReplayError,
    CandidateSelectionContradictionRetention, CandidateSelectionItem,
    CandidateSelectionLogicalTransition, CandidateSelectionNonEmptySolutions,
    CandidateSelectionOutcome, CandidateSelectionPoolPhaseMetrics, CandidateSelectionPoolPolicy,
    CandidateSelectionPoolReport, CandidateSelectionPoolRequest, CandidateSelectionPoolStatus,
    CandidateSelectionPoolWorkMetrics, CandidateSelectionProblem, CandidateSelectionProblemShape,
    CandidateSelectionReferenceUse, CandidateSelectionReport, CandidateSelectionResidualEvidence,
    CandidateSelectionRetainedContradiction, CandidateSelectionSearchTermination,
    CandidateSelectionSearchWorkDisposition, CandidateSelectionSolution,
    CandidateSelectionSolutionRetention, CandidateSelectionSolveRequest, CandidateSelectionStatus,
    CandidateSelectionStructuralMismatch, CandidateSelectionTerminationDisposition,
    CandidateSelectionValidationCause, CandidateSelectionValidationError, CandidateTupleCost,
    DeterministicCandidateSelectionPoolReport, ExhaustedSearchCycleLimit, LazyAssignmentPoolEntry,
    PoolRetentionError, PoolRetentionStats, RetainedChain, SmallCandidateSelectionBackend,
    ValidatedCandidateModel,
};
pub use candidate_selection_search_work::{
    CandidateSelectionSearchWork, CandidateSelectionSearchWorkCounter,
    CandidateSelectionSearchWorkError,
};
pub use capabilities::{
    AdapterLimitation, BackendCapabilities, BackendTarget, BudgetKind,
    CandidateSelectionDomainWidth, CapabilityFeature, CapabilityIssue, CapabilityIssueKind,
    ModelSupportReport, StatusFamily,
};
pub use checking::{
    AssignmentCheckReport, AssignmentId, CheckFailure, CheckFailureKind, CheckInvariant,
    CheckTarget, check_candidate_selection_assignment, check_cp_assignment,
};
pub use dense_components::{
    DenseComponentBuffer, DenseComponentError, DenseComponents, DenseJoin, DensePartition,
};
#[cfg(feature = "diagnostics")]
pub use evidence_fragment::DiagnosticsEnabled;
pub use evidence_fragment::{
    EvidenceContributor, EvidenceError, EvidenceFragment, EvidenceFragments, EvidenceNamespace,
};
pub use exact::{
    ConstraintBackend, ConstraintProblem, CpAssignment, CpConstraint, CpModel,
    CpModelValidationError, CpObjectiveTerm, CpSolveReport, CpSolveStatus, CpVariable,
    SmallFiniteDomainBackend,
};
pub use exploration_phase_validation::{
    LnsExplorationPhaseDecision, LnsExplorationPhaseValidationError,
};
pub use exploration_probe::{
    LnsExplorationProbeOutcome, LnsExplorationSequenceKey, LnsExplorationSequenceStepKey,
};
pub use ids::{
    CheckerContractId, ControllerActionSetFingerprint, ControllerObservationId, EntityId,
    FeatureKey, LnsAblationBudgetId, LnsArchiveDiversityKey, LnsOperatorId, MoveKey,
    NeighborhoodGraphId, NeighborhoodSampleId, NumericUnit, OperatorRewardEventId, RegionKey,
    RepairAssignmentFingerprint, RepairCandidateId, RepairConfigId, RepairOperatorId, SelectorId,
    SourceLabel, StateFingerprint, ViolationKey,
};
pub use model::{
    CandidateSelectionLowering, CandidateSelectionLoweringReport, ChoiceCandidateDecl,
    ChoiceItemDecl, ConstraintDecl, CpLowering, CpLoweringReport, LoweringDiagnostic,
    LoweringDiagnosticKind, LoweringEvidence, LoweringTarget, ModelBuilder, ModelDiagnostic,
    ModelDiagnosticKind, ModelEntityRef, ModelIr, ModelSourceId, ModelValidationError,
    NumericEncoding, NumericEncodingConfigError, NumericEncodingError, NumericEncodingErrorKind,
    NumericEncodingEvidence, NumericRoundingMode, NumericScale, NumericSignPolicy,
    NumericTolerance, ObjectiveDecl, OutputMap, OutputMapEntry, SourceMap, SourceMapEntry,
    UnsupportedLowering, VariableDecl,
};
pub use operator_selection::{OperatorIneligibilityReason, OperatorSelectionPolicyKind};
pub use policy::{
    AcceptanceObservationError, AcceptanceOutcome, AcceptancePolicyName,
    AcceptancePolicyParameters, AcceptanceReason, AcceptanceScoreRole,
    MULTI_LEVEL_ACCEPTANCE_REPORT_SCHEMA_VERSION, MultiLevelAcceptanceFailure,
    MultiLevelAcceptancePolicyConfig, MultiLevelAcceptancePolicyState, MultiLevelAcceptanceReport,
    MultiLevelAcceptanceReportField, MultiLevelAcceptanceReportValidationError,
    MultiLevelAcceptanceThresholds, ThresholdConfigError,
};
pub use problem::{DirtyScope, ReversibleProblem, ViolationSummary};
pub use repair_evidence::RepairEvidence;
pub use repair_report_operands::{
    RepairBackendDispatchReason, RepairMode, RepairModelKind, RepairPoolStatus,
};
pub use result::{
    SEARCH_REPORT_SCHEMA_VERSION, SearchOutcome, SearchReport, StopReason, TerminalDisposition,
};
pub use score::{
    EvaluatedScore, EvaluationStatus, EvaluationStatusError, MultiLevelScore, MultiLevelScoreTerm,
    SCORE_DELTA_SCHEMA_VERSION, ScoreArithmeticError, ScoreComparisonError, ScoreDelta,
    ScoreDeltaValidationError, ScoreLevelId, ScoreSchema, ScoreSchemaIdentity,
    ScoreValidationError,
};
pub use score::{
    FEASIBILITY_LEVEL, FeasibilityFirstProjectionError, FeasibilityFirstScore, QualityLevelError,
    QualityValue, ViolationCount, ViolationCountError,
};
pub use search_origin::{
    DOMAIN_EVIDENCE_REF_SCHEMA_VERSION, DomainEvidenceDigest, DomainEvidenceDigestAlgorithm,
    DomainEvidenceDigestEncoding, DomainEvidenceRef, DomainEvidenceRefValidationError,
    LnsDecisionExecutionContext, LnsDecisionRunId, LnsEvidenceKind, LnsEvidencePolicyConfig,
    LnsExplorationPhaseKind, LnsProposalOccurrenceIdentity, LnsProposalOriginToken,
    LnsReturnedStateOrigin, LnsStepDecisionIdentity, OperatorSelectionVisitKind,
    OperatorSelectionVisitOccurrence, OperatorVisitId, OperatorVisitParentId,
    PreRefinementCandidateOccurrence, RefinementPathStep, SearchStateVisitId,
    SearchStateVisitIdentity, ValidatedDomainEvidenceRef,
};
pub use solve::{
    SolveAssignment, SolveBackendReport, SolveEvidence, SolveEvidenceLevel, SolveLoweringReport,
    SolveReport, SolveRequest, SolveTarget,
};
pub use telemetry::{TraceEvent, TraceEventKind};

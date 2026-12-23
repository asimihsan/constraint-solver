// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generic optimization contracts for reversible local search and repair.
//!
//! The crate provides domain-independent traits and data structures. Domains implement the traits here and provide their own state, moves,
//! score terms, and evidence identifiers.
//!
//! # Candidate-Option Repair
//!
#![cfg_attr(doc, doc = include_str!("docs/candidate_option_repair.md"))]

pub mod clone_adapter;
pub mod domain_enumeration;
pub mod lns;
pub mod objective_attribution;
pub mod objective_observation;
pub mod observability;
pub mod repair;
pub mod rng;
pub mod search;
mod sha256;
pub mod tabu;

// The vocabulary and model layer lives in `constraint-solver-model`; these
// module re-exports keep the current `constraint_solver_core::...` surface
// coherent, so consumers never name the model crate directly.
pub use constraint_solver_model::{
    backend_evidence, budget, candidate_selection, capabilities, checking, dense_components, exact,
    ids, model, policy, problem, result, score, solve, telemetry,
};

pub use backend_evidence::{
    BackendDiagnosticCause, BackendDiagnosticPhase, BackendEncodingKind, BackendEncodingMetric,
    BackendEvidence, BackendSlot, CandidateSelectionBackendFailurePhase,
    CandidateSelectionCanonicalizationState, CandidateSelectionObjectiveEncodingCause,
    CandidateSelectionSearchWork, CandidateSelectionSearchWorkCounter,
    CandidateSelectionSearchWorkError, CandidateSelectionTerminalCause,
    PortableRankOverflowOperands,
};
pub use budget::{
    CpSolveBudget, CpSolveBudgetProjection, CpSolveBudgetValue, SEARCH_BUDGET_SCHEMA_VERSION,
    SearchBudget, SearchCycleKind, SearchCycleLimits, SolveBudgetScope,
};
pub use candidate_selection::{
    CandidateConflict, CandidateCost, CandidateCostSource, CandidateRef,
    CandidateSelectionAssignment, CandidateSelectionAssignmentsDisposition,
    CandidateSelectionBackend, CandidateSelectionCandidate, CandidateSelectionCommonEvidence,
    CandidateSelectionContradiction, CandidateSelectionContradictionAbsence,
    CandidateSelectionContradictionRetention, CandidateSelectionItem,
    CandidateSelectionLogicalTransition, CandidateSelectionNonEmptySolutions,
    CandidateSelectionOutcome, CandidateSelectionPoolPhaseMetrics, CandidateSelectionPoolPolicy,
    CandidateSelectionPoolReport, CandidateSelectionPoolRequest, CandidateSelectionPoolStatus,
    CandidateSelectionPoolWorkMetrics, CandidateSelectionProblem, CandidateSelectionProblemShape,
    CandidateSelectionReport, CandidateSelectionResidualEvidence,
    CandidateSelectionRetainedContradiction, CandidateSelectionSearchTermination,
    CandidateSelectionSearchWorkDisposition, CandidateSelectionSolution,
    CandidateSelectionSolutionRetention, CandidateSelectionSolveRequest, CandidateSelectionStatus,
    CandidateSelectionStructuralMismatch, CandidateSelectionTerminationDisposition,
    CandidateSelectionValidationCause, CandidateSelectionValidationError, CandidateTupleCost,
    DeterministicCandidateSelectionPoolReport, ExhaustedSearchCycleLimit, RetainedChain,
    SmallCandidateSelectionBackend, ValidatedCandidateModel,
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
pub use domain_enumeration::{
    AggregateCompletionCertificate, AggregateConstituentCertificate, AggregateConstituentKind,
    AggregateCoverage, AggregateDomainComposition, BoundaryFace, CanonicalIdentityDigest,
    CanonicalPortPosition, CanonicalProjectionDigest, CanonicalTreeShardPlan, CertificateDigest,
    CertificateValidationError, CertifiedActionDomain, CheckedSymbolicCompletion,
    CheckpointAuthority, CheckpointValidationError, CompleteFiniteCertificate,
    CompletionCertificate, CompletionCertificationError, CompletionDisposition, CompletionOracle,
    DeterministicTreeExpansionReport, DeterministicTreeNodeProjection, DeterministicTreeRunReport,
    DomainClassification, DomainDimensionManifest, DomainScope,
    EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION, EnumerationCheckpoint, EnumerationRunIdentity,
    ExactRational, ExhaustiveSymbolicProofChecker, ExhaustivenessManifest,
    ExhaustivenessManifestValidationError, FacePortCounts, FacePortError,
    FiniteEnumeratedDimension, FiniteEnumerationCheckpoint, FiniteEnumerationFailure,
    FiniteEnumerationOutcome, FiniteOccurrenceDecision, FiniteRunDisposition,
    FiniteSymbolicDimension, FiniteTreeDepth, HybridCoverageCertificate, ManifestClassification,
    OperatorExhaustivenessManifest, OperatorRegistry, OracleContextDigest, OracleContextError,
    OracleFailure, OracleFailureKind, OracleValidationContext, PausedCheckpoint,
    ProjectedDomainClaim, RawSymbolicAssignment, RawSymbolicProofEvidence, RawSymbolicProofStatus,
    RawSymbolicProofStreamEvidence, ResumeError, SampledCoverageCertificate,
    SampledEnumerationOutcome, SamplingStratum, ShardError, ShardMerger, ShardOutput, ShardRange,
    StratificationPolicy, Stratum, StreamingProofStats, StreamingSymbolicDomainProofBackend,
    SymbolicAllLegalAssignmentsCertificate, SymbolicAssignmentRejection, SymbolicBackendResult,
    SymbolicBlockingPolicy, SymbolicCpRequest, SymbolicDomainProofBackend,
    SymbolicInfeasibilityCertificate, SymbolicObjectivePolicy, SymbolicOrderedProjection,
    SymbolicProjectedValue, SymbolicProjectionAccounting, SymbolicProjectionDecision,
    SymbolicProjectionEvaluator, SymbolicProofBackendError, SymbolicProofCheckError,
    SymbolicProofCheckpoint, SymbolicProofRunDisposition, SymbolicProofStreamDigest,
    SymbolicProofStreamRunDisposition, SymbolicReplayPolicy, SymbolicRequestRole,
    SymbolicRequestValidationError, SymbolicTiePolicy, SymbolicValidationError,
    SymbolicValueBinding, SymbolicValueCertificate, SymbolicVariableDomain, TreeDomainRun,
    TreeExpansionAdapter, TreeExpansionError, TreeExpansionReport, TreeIdentityError,
    TreeNodeCertificate, TreeNodeIdentity, TreeNodeIdentityDigest, TreePath, TreePrefixShard,
    TreeProofCursor, TreeReplayCheckpoint, TreeRunDisposition, TreeRunIdentity, TreeShardError,
    TreeShardMerger, TreeShardOutput, ValidatedAggregateCompletion, ValidatedCompletionCertificate,
    ValidatedSymbolicCpRequest, canonical_port_position, canonical_port_positions,
    canonical_port_positions_all_faces, canonical_port_positions_by_face, enumerate_finite,
    enumerate_stratified, execute_tree_shard, expand_tree, plan_tree_shards, resume_finite,
    resume_tree_until, run_finite_until, run_tree_until, validate_symbolic_result,
};
pub use exact::{
    ConstraintBackend, ConstraintProblem, CpAssignment, CpConstraint, CpModel,
    CpModelValidationError, CpObjectiveTerm, CpSolveReport, CpSolveStatus, CpVariable,
    SmallFiniteDomainBackend,
};
pub use ids::{
    CheckerContractId, ControllerActionSetFingerprint, ControllerObservationId, EntityId,
    FeatureKey, LnsAblationBudgetId, LnsArchiveDiversityKey, LnsOperatorId, MoveKey,
    NeighborhoodGraphId, NeighborhoodSampleId, NumericUnit, OperatorRewardEventId, RegionKey,
    RepairAssignmentFingerprint, RepairCandidateId, RepairConfigId, RepairOperatorId, SelectorId,
    SourceLabel, StateFingerprint, ViolationKey,
};
pub use lns::{
    AllocatedRepairBudget, ArchiveObjectiveRestoreError, CONTROLLER_FEATURE_SCHEMA_VERSION,
    CONVERGENT_REFINEMENT_ALIAS_SCHEMA_VERSION, CertifiedPredecisionCoverage,
    CompoundNeighborhoodSelector, ConflictCore, ControllerActionRecord, ControllerDecisionEvidence,
    ControllerEffort, ControllerObservation, ControllerObservationError,
    ControllerObservationInput, ControllerPolicyIdentity, ControllerPolicyKind,
    ControllerReplayMetadata, ConvergentRefinementAlias, CoreCompleteness, CoreConstraint,
    CoreEntity, CoreMinimality, CoreSourceLabel, DEFAULT_ARCHIVE_CAPACITY,
    DEFAULT_ARCHIVE_RESTART_AFTER_NON_IMPROVING_ITERATIONS,
    DEFAULT_DIRICHLET_TS_COLD_START_MIN_PULLS, DEFAULT_UCB_COEFFICIENT_PPM,
    DEFAULT_UCB_COLD_START_MIN_PULLS, DIRICHLET_TS_CLASS_COUNT, DIRICHLET_TS_CLASSES,
    DIRICHLET_TS_SCHEME_LABEL_V1, DOMAIN_EVIDENCE_REF_SCHEMA_VERSION,
    DecisionEvidenceBoundedSelector, DecisionRecordOrdinal, DeclaredTrialRefusal,
    DestroyOperatorKind, DestroySeverity, DestroySeverityPolicy, DeterministicNeighborhoodRanker,
    DifficultyAdjustmentPriority, DifficultyAdjustmentReason, DifficultyDirection,
    DirichletClassPriors, DirichletDecayContext, DirichletPriorError, DirichletPriorTable,
    DirichletSampler, DirichletSamplerError, DirichletTsConfig, DisabledLnsDecisionEventSink,
    DiscountedDirichletArmState, DiscountedUcbArmEvidence, DiscountedUcbArmState,
    DomainEvidenceDigest, DomainEvidenceDigestAlgorithm, DomainEvidenceDigestEncoding,
    DomainEvidenceRef, DomainEvidenceRefValidationError, DraftAttemptMeter, DraftAttemptMeterError,
    DraftAttemptMeterEvidence, EvaluatedObjectiveState, ExplorationObjectiveRestoreError,
    FailureExplanation, FailureExplanationSource, ForcedUnfreezeHint,
    LNS_ARCHIVE_REPORT_SCHEMA_VERSION, LNS_CONFIG_COMMON_USIZE_MAX,
    LNS_CONFIG_DISCOVERY_SCHEMA_VERSION, LNS_DECISION_EVIDENCE_CONTEXT_SCHEMA_VERSION,
    LNS_DECISION_STREAM_SCHEMA_VERSION, LNS_ITERATION_REPORT_SCHEMA_VERSION,
    LNS_REPORT_SCHEMA_VERSION, LNS_SEARCH_CONFIG_SCHEMA_VERSION, LifecycleReplay,
    LnsAppliedStepDisposition, LnsAppliedStepEvent, LnsArchiveDecisionEvent, LnsArchiveEntryReport,
    LnsArchiveEvent, LnsArchiveEventKind, LnsArchiveFeedback, LnsArchiveInsertionPolicy,
    LnsArchiveOptions, LnsArchiveReport, LnsArchiveRestartKind, LnsArchiveRestoreOutcome,
    LnsArchiveRetentionMode, LnsArchiveSelectionPolicy, LnsArchiveSelectionReason,
    LnsArchiveStatus, LnsBestPromotionEvent, LnsBuiltRepairStatus, LnsCheckpointConfig,
    LnsConfigActivationCondition, LnsConfigApplicability, LnsConfigComparator,
    LnsConfigComparisonReference, LnsConfigConstraintDescriptor, LnsConfigConstraintId,
    LnsConfigConstraintKind, LnsConfigConstraintOperand, LnsConfigConstraintOperandRole,
    LnsConfigConstraintOperandScope, LnsConfigCountedEvent, LnsConfigDiscoveryError,
    LnsConfigFieldSchema, LnsConfigFieldSemantics, LnsConfigPath, LnsConfigPathSegment,
    LnsConfigResetScope, LnsConfigRuntimeContext, LnsConfigRuntimeResolution, LnsConfigSchema,
    LnsConfigSchemaKind, LnsConfigScoreLevelValue, LnsConfigStructuredTypeId, LnsConfigUnit,
    LnsConfigValue, LnsConfigWarning, LnsConfigZeroSemantics, LnsDecisionEvent,
    LnsDecisionEvidenceCapacity, LnsDecisionEvidenceCapacityError, LnsDecisionEvidenceContext,
    LnsDecisionEvidenceContextError, LnsDecisionExecutionContext, LnsDecisionRunId,
    LnsDecisionStream, LnsDecisionStreamError, LnsEnvelopeDecodeError, LnsEvidenceKind,
    LnsEvidencePolicyConfig, LnsExplorationConfig, LnsExplorationPhaseDecision,
    LnsExplorationPhaseKind, LnsExplorationPhaseReport, LnsExplorationPhaseValidationError,
    LnsExplorationProbeOutcome, LnsExplorationProbeReport, LnsExplorationProbeStepReport,
    LnsExplorationRestoreIdentity, LnsExplorationSequenceKey, LnsExplorationSequenceStepKey,
    LnsFinalStateOutcome, LnsFinalStatePolicy, LnsFinalStateReport, LnsIterationReport,
    LnsLifecycleEvent, LnsLifecycleIdentity, LnsLifecycleObserver, LnsLifecycleRestoreOutcome,
    LnsLifecycleRestoreSource, LnsMeasuredProposalEvaluation, LnsMemoryOptions, LnsMemoryReport,
    LnsMemoryReportField, LnsMemoryReportValidationError, LnsMemoryScoreRole,
    LnsMemoryValidationContext, LnsNeighborhoodPolicyConfig, LnsOperatorAction,
    LnsOperatorActionValidationError, LnsOperatorSelector, LnsOptions, LnsPhaseRootActionDomain,
    LnsPhaseRootActionEntry, LnsPhaseRootContext, LnsPhaseRootObserver, LnsPredecisionEvent,
    LnsProblem, LnsProposalDecisionEvent, LnsProposalDecisionEvidenceField,
    LnsProposalDecisionIdentity, LnsProposalDecisionIdentityField, LnsProposalDecisionScoreRole,
    LnsProposalDecisionValidationError, LnsProposalDisposition,
    LnsProposalObjectiveValidationError, LnsProposalOccurrenceIdentity, LnsProposalOriginToken,
    LnsRepairBuildFailure, LnsRepairBuildFailureEvidence, LnsRepairBuildFailureKind,
    LnsRepairStatus, LnsReport, LnsRestartArchiveConfig, LnsRestoreScore, LnsReturnedStateOrigin,
    LnsRunError, LnsRunLimit, LnsSchemaVersionError, LnsScoreRole, LnsScoreStateError,
    LnsSearchConfig, LnsSearchConfigError, LnsSearchObservation, LnsStateOriginTransition,
    LnsStateRestoreError, LnsStateSnapshotStatus, LnsStepDecisionEvent, LnsStepDecisionIdentity,
    LnsStepDecisionOutcome, LnsStepSelectionReason, LnsTerminationConfig, LnsTrajectoryCommitEvent,
    LnsTrajectoryConfig, MAX_PRIOR_MILLI_COUNTS, MeasuredRepairCandidateEvaluation,
    MeasuredRepairCandidateEvidence, MeasuredRepairCandidateOutcome, MeasurementAvailability,
    Neighborhood, NeighborhoodAnalysis, NeighborhoodCandidate, NeighborhoodCandidateFeatures,
    NeighborhoodDifficultyController, NeighborhoodDifficultyDecision, NeighborhoodEdge,
    NeighborhoodEdgeKind, NeighborhoodEdgeKindCount, NeighborhoodEdgeSource,
    NeighborhoodEdgeWeight, NeighborhoodExpansion, NeighborhoodExpansionReason,
    NeighborhoodFeatureBatch, NeighborhoodFeedback, NeighborhoodGraph, NeighborhoodNode,
    NeighborhoodOutcomeKind, NeighborhoodRanker, NeighborhoodRankingReason,
    NeighborhoodRankingRecord, NeighborhoodRelationship, NeighborhoodRelationshipReport,
    NeighborhoodSampler, NeighborhoodSamplingDecision, NeighborhoodSamplingRecord,
    NeighborhoodSamplingRejectionReason, NeighborhoodSamplingSummary, NeighborhoodSelectionAttempt,
    NeighborhoodSelectionAttemptOutcome, NeighborhoodSelector, NeighborhoodSizeBucket,
    NeighborhoodSizeEvidence, NeighborhoodSizePolicy, NoLnsStateSnapshot,
    OPERATOR_REWARD_EVENT_SCHEMA_VERSION, OPERATOR_VISIT_EVENT_SCHEMA_VERSION,
    ObjectiveEvaluationFailure, ObjectiveObservationCapture, ObjectiveObservationCaptureError,
    ObjectiveRestoreCaptureError, ObjectiveStateEvaluator, OperatorCandidateDraft,
    OperatorControlState, OperatorCreditAssignment, OperatorEligibility,
    OperatorIneligibilityReason, OperatorLifecycleBindings, OperatorLifecycleKind,
    OperatorLifecycleRegistries, OperatorReward, OperatorRewardConfig, OperatorRewardEvent,
    OperatorRewardEventValidationError, OperatorRewardJoinKeys, OperatorRewardLedger,
    OperatorRewardObservation, OperatorRewardProjectionError, OperatorRewardReaction,
    OperatorRewardSummary, OperatorRewardSummaryObservation, OperatorRewardTable,
    OperatorRewardUpdateSource, OperatorSegmentEvidence, OperatorSelectionAttemptOutcomeDraft,
    OperatorSelectionAttemptRecord, OperatorSelectionAttemptResult, OperatorSelectionConfigError,
    OperatorSelectionDebugMode, OperatorSelectionEvidence, OperatorSelectionExplorationConfig,
    OperatorSelectionPolicy, OperatorSelectionPolicyConfig, OperatorSelectionPolicyError,
    OperatorSelectionPolicyKind, OperatorSelectionRecord, OperatorSelectionSlot,
    OperatorSelectionSweepResult, OperatorSelectionTranscript, OperatorSelectionTranscriptError,
    OperatorSelectionVisitKind, OperatorSelectionVisitOccurrence, OperatorVisitEvent,
    OperatorVisitFailureCode, OperatorVisitId, OperatorVisitIneligibleReason,
    OperatorVisitNoProposalReason, OperatorVisitOutcome, OperatorVisitParent,
    OperatorVisitParentId, OperatorVisitSequence, OperatorVisitSourceRule,
    OperatorVisitUnsupportedCode, OperatorVisitValidationError, OperatorVisitWorkExhaustedCode,
    OperatorWorkContext, OperatorWorkEvidence, PRE_LNS_MAX_CANONICAL_SELECTION_RECORD_BYTES,
    PRE_LNS_RESOURCE_LIMITS_SCHEMA_VERSION, PRE_LNS_SELECTION_SCHEMA_VERSION,
    PRE_LNS_SELECTION_TRANSITION_SCHEMA_VERSION,
    PREDECISION_CONTINUATION_COMMITMENT_SCHEMA_VERSION, PREDECISION_DOMAIN_SCHEMA_VERSION,
    PREDECISION_EVENT_SCHEMA_VERSION, PREDECISION_STATE_REF_SCHEMA_VERSION, PRIOR_MILLI_PER_COUNT,
    PROPOSAL_REFINEMENT_LINEAGE_SCHEMA_VERSION, PendingNeighborhoodOperatorVisit,
    PhaseRootObservationError, PreLnsAssignmentScope, PreLnsBinding, PreLnsBrowserContainment,
    PreLnsCandidateLedger, PreLnsCandidateLedgerEntry, PreLnsCandidateLedgerOutcome,
    PreLnsCandidateOrigin, PreLnsDraftAttemptResetScope, PreLnsExecutionError, PreLnsHeuristic,
    PreLnsHeuristicError, PreLnsNoSelectionReason, PreLnsObjectivePrimaryError,
    PreLnsObjectiveTransactionError, PreLnsObservedResources, PreLnsOperatorScheduleConfig,
    PreLnsOperatorScheduleEntry, PreLnsOutcomeAction, PreLnsOutcomePolicy, PreLnsPreflightError,
    PreLnsRegistry, PreLnsResourceLimitsV1, PreLnsRssMeasurementSource, PreLnsScopeError,
    PreLnsScopeOutcome, PreLnsSelectionRecord, PreLnsSelectionTransition, PreLnsValidationArtifact,
    PreLnsValidationEligibilityError, PreLnsValidationManifestV1, PreLnsValidationObservationV1,
    PreLnsValidationPlatform, PreRefinementCandidateOccurrence,
    PredecisionAuthorityValidationError, PredecisionCertificationError,
    PredecisionConfigurationEligibility, PredecisionConfigurationEntry,
    PredecisionConfigurationSelectedEvent, PredecisionConfigurationSelection,
    PredecisionContinuationCommitment, PredecisionContinuationDigest, PredecisionContinuationError,
    PredecisionContinuationHead, PredecisionContinuationIdentity, PredecisionContinuationInput,
    PredecisionContinuationPermit, PredecisionCoverageClass, PredecisionDomainDigest,
    PredecisionDomainDisposition, PredecisionDomainValidationError, PredecisionEventContext,
    PredecisionEventValidationError, PredecisionFactoredDomain, PredecisionFactoredParameter,
    PredecisionFactoredVariable, PredecisionFactoredVariableRef, PredecisionHardConstraint,
    PredecisionNeighborhoodDomainEvent, PredecisionNeighborhoodDomainProvider,
    PredecisionNeighborhoodDomainRequest, PredecisionOperatorDomain,
    PredecisionOperatorDomainEvent, PredecisionOperatorDomainProvider,
    PredecisionOperatorDomainRequest, PredecisionOperatorEligibility, PredecisionOperatorEntry,
    PredecisionOperatorIneligibilityReason, PredecisionProposalAccounting,
    PredecisionProposalCandidate, PredecisionProposalEligibility, PredecisionProposalPool,
    PredecisionProposalPoolEvent, PredecisionProposalPoolProjection,
    PredecisionProposalPoolProvider, PredecisionProposalPoolRequest,
    PredecisionProposalRejectionReason, PredecisionProviderBundle, PredecisionProviderRequestError,
    PredecisionProviderResult, PredecisionRepairDomainEvent, PredecisionRepairDomainProvider,
    PredecisionRepairDomainRequest, PredecisionRunStartAuthority, PredecisionRunStartEvent,
    PredecisionRunStartRequest, PredecisionRunStartValidationError,
    PredecisionSearchConfigurationDomain, PredecisionStateProvider, PredecisionStateRef,
    PredecisionStateRefValidationError, PredecisionStateRequest, PredecisionUnsupportedReason,
    ProofScope, ProposalApplicationContext, ProposalApplicationContextError,
    ProposalApplicationOrigin, ProposalApplicationRole, ProposalBoundArithmeticOperation,
    ProposalBoundProjection, ProposalBoundProjectionEvidence, ProposalBoundProjectionRecord,
    ProposalBoundProjectionWireError, ProposalRealizationBound, ProposalRealizationBoundError,
    ProposalRefinementBinding, ProposalRefinementDraftAttemptResetScope,
    ProposalRefinementExecutionError, ProposalRefinementInvocationFailure,
    ProposalRefinementLineageEvent, ProposalRefinementOutcomeAction,
    ProposalRefinementOutcomePolicy, ProposalRefinementPreflightError,
    ProposalRefinementScheduleConfig, ProposalRefinementScheduleEntry, ProposalRefinementVisit,
    ProposalRefiner, ProposalRefinerError, ProposalRefinerRegistry,
    REFINEMENT_LAYER_TRANSITION_SCHEMA_VERSION, REFINEMENT_ROLLBACK_BOUNDARY_SCHEMA_VERSION,
    RankedNeighborhoodCandidate, RecentNeighborhoodOutcomes, RefinedProposalCandidate,
    RefinedProposalCandidates, RefinementCandidatePath, RefinementLayerTransition,
    RefinementOutputNode, RefinementPathStep, RefinementRollbackBoundary,
    RefinementVisitDisposition, RefinementVisitTransition, RepairBudgetAllocator,
    RepairCandidateEvaluation, RepairCandidateEvaluationOutcome, RepairCandidateObjectiveEvidence,
    RepairPoolBoundCapability, RepeatStateReport, ResolvedAcceptanceHistoryEvidence,
    ResolvedConfigNumber, ResolvedLnsConfigDiscovery, ResolvedLnsConfigOccurrence,
    ResolvedLnsSearchConfigEvidence, ResolvedOperatorScheduleEvidence, RestoreDisposition,
    RetainedRefinementLineage, RewardAccountingScope, RewardClass, RewardEffort,
    RewardEventRetention, RewardObjectiveDelta, RewardPoints, RewardRate, RewardReaction,
    RewardSegment, RewardSegmentPolicy, SCORE_DELTA_SCHEMA_VERSION, SamplingNeighborhoodSelector,
    ScoreDelta, ScoreDeltaValidationError, SearchOperatorRole, SearchRunStartedTransition,
    SearchSource, SearchStagnationSignal, SearchStateAuthority, SearchStateVisitId,
    SearchStateVisitIdentity, SearchableRestoreKind, SearchableRestoreOutcome,
    SearchableRestoreTransition, SegmentedRouletteConfig, SelectedCommitCaptureError,
    SelectedNeighborhoodReceipt, SelectedRepairNeighborhood, SelectedRepairQueue, SelectorPolicy,
    SelectorSlot, SelectorStats, SeverityDecision, SizeDecision, TabuReport, TargetSolvedRateBand,
    TerminalObjectiveRestoreError, TerminalReturnedStateSource, TerminalReturnedStateTransition,
    TrajectoryInstallationTransition, TrialMeasurement, TrialRefusalEvidence,
    TrialRollbackTransition, UCB_COUNT_SCALE_Q32, UCB_DECAY_HALF_Q32, UCB_SCALE_Q,
    UCB_SCHEME_LABEL_V1, UCB_SCHEME_LABEL_V2, UcbArithmeticError, UcbArmEvidence, UcbArmState,
    UcbArmStateVersionError, UcbConfig, UcbDecayContext, UcbEpsilonFloorEvidence, UcbScore,
    UnchangedRefinementOutput, UnfreezeHintStrength, UnsupportedPredecisionProvider,
    ValidatedDomainEvidenceRef, ValidatedLnsSearchConfig, VersionedUcbArmState,
    VisitContinuityViolation, WorkLimitSemantics, decay_signed_q32, decay_unsigned_q32,
    gamma_q32_for_half_life, pow_q32, run_lns, run_lns_with_decision_and_objective_evidence,
    run_lns_with_decision_and_objective_evidence_and_operators, run_lns_with_decision_evidence,
    run_lns_with_decision_evidence_and_operators,
    run_lns_with_decision_objective_and_phase_root_evidence, run_lns_with_observer,
    run_lns_with_phase_root_observer, run_lns_with_validated_config_and_decision_evidence,
    run_lns_with_validated_config_and_predecision_evidence,
};
pub use lns::{
    DirichletArmSample, DirichletClassParam, DirichletDecisionEvidence, DirichletSelection,
    GammaDraw, MAX_ATTEMPTS_MT, MAX_ATTEMPTS_POLAR, NormalCacheState, sample_and_select,
};
pub use lns::{
    SameRootBranchError, SameRootBranchOutcome, SameRootProblem, SameRootRecovery,
    SameRootRestorePhase, SameRootStateClassification, evaluate_same_root_branches,
    evaluate_same_root_branches_narrow,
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
pub use objective_attribution::{
    ObjectiveAttributionError, ObjectiveOwnerKey, ObjectiveOwnershipDeclaration,
    OwnedObjectiveDelta, compute_owned_objective_deltas, objective_owner_keys,
};
pub use objective_observation::{
    OBJECTIVE_OBSERVATION_SCHEMA_VERSION, ObjectiveComponentDefinition, ObjectiveComponentId,
    ObjectiveComponentIdentity, ObjectiveObservation, ObjectiveObservationBinding,
    ObjectiveObservationContract, ObjectiveObservationContractDigest, ObjectiveObservationRole,
    ObjectiveObservationSnapshot, ObjectiveObservationValidationError, ObjectiveParticipation,
    ObjectiveSemanticRef, ObjectiveSemanticVersion, ObjectiveSubjectId, ObjectiveSubjectKindId,
    ObjectiveSubjectRef, ValidatedObjectiveObservationContract,
    ValidatedObjectiveObservationSnapshot,
};
pub use observability::{
    CandidateCheckerStatus, CandidateRejectionReason, CheckerStatus, CollectingObservabilitySink,
    CompactLogObservabilitySink, CompletedLnsAblationRun, EvidenceContributor, EvidenceError,
    EvidenceFragment, EvidenceFragments, EvidenceNamespace, JsonlEventObservabilitySink,
    LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION, LayoutObservabilityHooks, LnsAblationComparison,
    LnsAblationMode, LnsAblationNeighborhoodSet, LnsAblationObjectiveProjectionError,
    LnsAblationOwnedObjectiveDeltaRow, LnsAblationRunRecord, LnsAblationRunStatus,
    LnsAblationSkipReason, LnsAggregateMetrics, LnsArchiveObservabilityRecord,
    LnsCandidateObservabilityRecord, LnsDestroySizePolicy, LnsIterationObservabilityRecord,
    LnsObjectivePoint, LnsObservabilityOptions, LnsObservabilityRecord, LnsObservabilityRecords,
    LnsObservabilityRow, LnsObservabilityRows, LnsRunObservabilityRecord, LnsUsefulnessMetrics,
    MemoryDecision, NoopObservabilitySink, OBSERVABILITY_TRACE_EVENT_SCHEMA_VERSION,
    ObservabilityEventName, ObservabilityField, ObservabilityFieldKey, ObservabilityFieldValue,
    ObservabilityLogLine, ObservabilityMissingReason, ObservabilityPhase, ObservabilityProjection,
    ObservabilitySink, ObservabilitySinkError, ObservabilitySpan, ObservabilityTraceEvent,
    ObservedValue, ProfileArtifactKind, ProfileArtifactMetadata, ProfileToolSummaryField,
    ProofStatus, Ratio, RelationshipGraphEvidence, RunMetadata, RunTier, RuntimeMetrics,
    SCORE_OBSERVATION_SCHEMA_VERSION, SOLVER_VERSION, ScoreObservation,
    ScoreObservationValidationError, SearchEventObservabilityRecord, SolveSummaryRecord,
};

/// Re-exported only under `diagnostics`, so a consumer naming it proves the
/// feature reached this crate.
#[cfg(feature = "diagnostics")]
pub use observability::DiagnosticsEnabled;
#[cfg(feature = "tracing")]
pub use observability::{TracingObservabilitySink, emit_tracing_event};
pub use policy::{
    AcceptanceObservationError, AcceptanceOutcome, AcceptancePolicyName,
    AcceptancePolicyParameters, AcceptanceReason, AcceptanceScoreRole,
    MULTI_LEVEL_ACCEPTANCE_REPORT_SCHEMA_VERSION, MultiLevelAcceptanceFailure,
    MultiLevelAcceptancePolicyConfig, MultiLevelAcceptancePolicyState, MultiLevelAcceptanceReport,
    MultiLevelAcceptanceReportField, MultiLevelAcceptanceReportValidationError,
    MultiLevelAcceptanceThresholds, ThresholdConfigError,
};
pub use problem::{DirtyScope, ReversibleProblem, ViolationSummary};
pub use repair::{
    CandidateSelectionRepairAssembly, CandidateSelectionRepairAssemblyError,
    CandidateSelectionRepairAssemblyErrorKind, CandidateSelectionRepairBackend,
    CandidateSelectionRepairValidationContext, CandidateSelectionRepairValidationFailure,
    CandidateSelectionRepairValidator, CompoundRepairCandidate, CompoundRepairDecisionGroup,
    CompoundRepairSelection, CompoundRepairSelectionBuilder, DEFAULT_REPAIR_POOL_MAX_CANDIDATES,
    FrozenConflictPruning, FrozenConflictPruningEntry, HeuristicRepairBackend, NeighborhoodScope,
    REPAIR_ASSEMBLY_REPORT_SCHEMA_VERSION, RepairAssembly, RepairAssemblyBuilder,
    RepairAssemblyProblem, RepairAssemblyReport, RepairAssignment, RepairBackend,
    RepairBackendBatchAdapter, RepairBackendDispatchReason, RepairBatch, RepairBatchBackend,
    RepairBatchStatus, RepairBatchValidationError, RepairCandidate, RepairCandidates,
    RepairCapabilities, RepairEvidence, RepairFingerprintStatus, RepairMode, RepairModel,
    RepairModelKind, RepairPoolOptions, RepairPoolReport, RepairPoolStatus, RepairResult,
    RepairScopeReport, RepairSource, RepairSubproblem, ScopedRepairAssignment,
    ValidatedCandidateSelectionRepairAssembly,
};
pub use result::{
    SEARCH_REPORT_SCHEMA_VERSION, SearchOutcome, SearchReport, StopReason, TerminalDisposition,
};
pub use rng::{
    CombinationSampleExt, DeterministicRng, Pcg64DxsmInitParameters, ReplayEvidenceError,
    ReproducibleRng, Reservoir, ReservoirSampleExt, Rng, RngAlgorithm, RngEvidence, RngStreamId,
    RngStreamLabel, SampledCombinations, ShuffleRngExt, WeightedSampleExt, WeightedSamplingError,
    WeightedSamplingWorkspace, all_singles_then_sampled_combinations, decimal_serde,
    derive_pcg64dxsm_state,
};
pub use score::{
    EvaluatedScore, EvaluationStatus, EvaluationStatusError, MultiLevelScore, MultiLevelScoreTerm,
    ScoreArithmeticError, ScoreComparisonError, ScoreLevelId, ScoreSchema, ScoreSchemaIdentity,
    ScoreValidationError,
};
pub use score::{
    FEASIBILITY_LEVEL, FeasibilityFirstProjectionError, FeasibilityFirstScore, QualityLevelError,
    QualityValue, ViolationCount, ViolationCountError,
};
pub use search::{SearchOptions, SearchRunError, run_search};
pub use solve::{
    SolveAssignment, SolveBackendReport, SolveEvidence, SolveEvidenceLevel, SolveLoweringReport,
    SolveReport, SolveRequest, SolveTarget,
};
pub use tabu::{TabuDecision, TabuKey, TabuMemory};

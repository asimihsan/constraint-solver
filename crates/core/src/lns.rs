// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Large-neighborhood destroy/repair orchestration.

mod adaptive;
mod application;
mod archive;
mod build_failure;
mod candidate;
mod config;
mod controller_telemetry;
mod decision_evidence;
mod diagnostic_evidence;
mod difficulty;
mod explanation;
mod exploration;
mod exploration_phase;
mod exploration_report;
mod failure_feedback;
mod final_report;
mod final_state;
mod frontdoor;
mod lifecycle;
mod memory;
mod memory_validation;
mod neighborhood;
mod objective_evidence;
mod operator_lifecycle;
mod operator_selection;
mod operator_work;
mod orchestrator;
mod outcome;
mod phase_root_observation;
mod pre_lns;
pub(crate) mod predecision;
mod relationship;
mod report;
mod reward;
mod same_root;
mod sampling;
mod score_state;

pub(crate) fn decode_exact_schema<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    envelope: &'static str,
    expected: u32,
) -> Result<T, report::LnsEnvelopeDecodeError> {
    report::decode::decode_exact_schema(bytes, envelope, expected)
}

use crate::{
    EvaluatedScore as RootEvaluatedScore, LnsStateRestoreError as RootStateRestoreError,
    StateFingerprint as RootStateFingerprint,
};

/// Result of restoring a snapshot and verifying the authoritative score and fingerprint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum RootRestoreVerificationError {
    /// The domain rejected or does not support restoration.
    Restore(RootStateRestoreError),
    /// The restored score differed from the requested score.
    ScoreMismatch {
        /// Score captured before the restore.
        expected: RootEvaluatedScore,
        /// Score observed after the restore.
        actual: RootEvaluatedScore,
    },
    /// The restored fingerprint differed from the requested fingerprint.
    FingerprintMismatch {
        /// Fingerprint captured before the restore.
        expected: RootStateFingerprint,
        /// Fingerprint observed after the restore, if available.
        actual: Option<RootStateFingerprint>,
    },
}

/// Restores one independent snapshot and verifies the domain score and optional fingerprint.
pub(crate) fn restore_and_verify_root<P: application::LnsProblem>(
    problem: &mut P,
    snapshot: P::StateSnapshot,
    expected_score: &RootEvaluatedScore,
    expected_fingerprint: Option<&RootStateFingerprint>,
) -> Result<(), RootRestoreVerificationError> {
    problem
        .restore_state(snapshot)
        .map_err(RootRestoreVerificationError::Restore)?;
    let actual_score = problem.current_score();
    if actual_score != *expected_score {
        return Err(RootRestoreVerificationError::ScoreMismatch {
            expected: expected_score.clone(),
            actual: actual_score,
        });
    }
    if let Some(required_fingerprint) = expected_fingerprint {
        let actual = problem.state_fingerprint();
        if actual.as_ref() != Some(required_fingerprint) {
            return Err(RootRestoreVerificationError::FingerprintMismatch {
                expected: required_fingerprint.clone(),
                actual,
            });
        }
    }
    Ok(())
}

pub use adaptive::{CompoundNeighborhoodSelector, SelectorPolicy, SelectorSlot, SelectorStats};
pub use application::{
    LnsProblem, LnsSearchObservation, ProposalApplicationContext, ProposalApplicationContextError,
    ProposalApplicationOrigin, ProposalApplicationRole,
};
pub use archive::{
    DEFAULT_ARCHIVE_CAPACITY, DEFAULT_ARCHIVE_RESTART_AFTER_NON_IMPROVING_ITERATIONS,
    LNS_ARCHIVE_REPORT_SCHEMA_VERSION, LnsArchiveEntryReport, LnsArchiveEvent, LnsArchiveEventKind,
    LnsArchiveFeedback, LnsArchiveInsertionPolicy, LnsArchiveOptions, LnsArchiveReport,
    LnsArchiveRestartKind, LnsArchiveRestoreOutcome, LnsArchiveRetentionMode,
    LnsArchiveSelectionPolicy, LnsArchiveSelectionReason, LnsArchiveStatus,
};
pub use build_failure::{
    LnsRepairBuildFailure, LnsRepairBuildFailureEvidence, LnsRepairBuildFailureKind,
};
pub use candidate::{
    MeasuredRepairCandidateEvaluation, MeasuredRepairCandidateEvidence,
    MeasuredRepairCandidateOutcome, RepairCandidateEvaluation, RepairCandidateEvaluationOutcome,
    RepairCandidateObjectiveEvidence,
};
pub use config::{
    LNS_CONFIG_COMMON_USIZE_MAX, LNS_CONFIG_DISCOVERY_SCHEMA_VERSION,
    LNS_SEARCH_CONFIG_SCHEMA_VERSION, LnsCheckpointConfig, LnsConfigActivationCondition,
    LnsConfigApplicability, LnsConfigComparator, LnsConfigComparisonReference,
    LnsConfigConstraintDescriptor, LnsConfigConstraintId, LnsConfigConstraintKind,
    LnsConfigConstraintOperand, LnsConfigConstraintOperandRole, LnsConfigConstraintOperandScope,
    LnsConfigCountedEvent, LnsConfigDiscoveryError, LnsConfigFieldSchema, LnsConfigFieldSemantics,
    LnsConfigPath, LnsConfigPathSegment, LnsConfigResetScope, LnsConfigRuntimeContext,
    LnsConfigRuntimeResolution, LnsConfigSchema, LnsConfigSchemaKind, LnsConfigScoreLevelValue,
    LnsConfigStructuredTypeId, LnsConfigUnit, LnsConfigValue, LnsConfigWarning,
    LnsConfigZeroSemantics, LnsEvidencePolicyConfig, LnsNeighborhoodPolicyConfig,
    LnsRestartArchiveConfig, LnsRunLimit, LnsSearchConfig, LnsSearchConfigError,
    LnsTerminationConfig, LnsTrajectoryConfig, PreLnsDraftAttemptResetScope,
    PreLnsOperatorScheduleConfig, PreLnsOperatorScheduleEntry, PreLnsOutcomeAction,
    PreLnsOutcomePolicy, ProposalRefinementDraftAttemptResetScope, ProposalRefinementOutcomeAction,
    ProposalRefinementOutcomePolicy, ProposalRefinementScheduleConfig,
    ProposalRefinementScheduleEntry, ResolvedAcceptanceHistoryEvidence, ResolvedConfigNumber,
    ResolvedLnsConfigDiscovery, ResolvedLnsConfigOccurrence, ResolvedLnsSearchConfigEvidence,
    ResolvedOperatorScheduleEvidence, ValidatedLnsSearchConfig, WorkLimitSemantics,
};
pub use controller_telemetry::{
    CONTROLLER_FEATURE_SCHEMA_VERSION, ControllerActionRecord, ControllerDecisionEvidence,
    ControllerEffort, ControllerObservation, ControllerObservationError,
    ControllerObservationInput, ControllerPolicyIdentity, ControllerPolicyKind,
    ControllerReplayMetadata, OperatorControlState, OperatorReward,
};
pub use decision_evidence::{
    CONVERGENT_REFINEMENT_ALIAS_SCHEMA_VERSION, DOMAIN_EVIDENCE_REF_SCHEMA_VERSION,
    DecisionEvidenceBoundedSelector, DecisionRecordOrdinal, DisabledLnsDecisionEventSink,
    DomainEvidenceDigest, DomainEvidenceDigestAlgorithm, DomainEvidenceDigestEncoding,
    DomainEvidenceRef, DomainEvidenceRefValidationError,
    LNS_DECISION_EVIDENCE_CONTEXT_SCHEMA_VERSION, LNS_DECISION_STREAM_SCHEMA_VERSION,
    LifecycleReplay, LnsAppliedStepDisposition, LnsAppliedStepEvent, LnsArchiveDecisionEvent,
    LnsBestPromotionEvent, LnsDecisionEvent, LnsDecisionEvidenceCapacity,
    LnsDecisionEvidenceCapacityError, LnsDecisionEvidenceContext, LnsDecisionEvidenceContextError,
    LnsDecisionExecutionContext, LnsDecisionRunId, LnsDecisionStream, LnsDecisionStreamError,
    LnsMeasuredProposalEvaluation, LnsPredecisionEvent, LnsProposalDecisionEvent,
    LnsProposalDecisionEvidenceField, LnsProposalDecisionIdentity,
    LnsProposalDecisionIdentityField, LnsProposalDecisionScoreRole,
    LnsProposalDecisionValidationError, LnsProposalDisposition,
    LnsProposalObjectiveValidationError, LnsProposalOriginToken, LnsStepDecisionEvent,
    LnsStepDecisionIdentity, LnsStepDecisionOutcome, LnsStepSelectionReason,
    LnsTrajectoryCommitEvent, OPERATOR_VISIT_EVENT_SCHEMA_VERSION, ObjectiveObservationCapture,
    OperatorSelectionVisitKind, OperatorSelectionVisitOccurrence, OperatorVisitEvent,
    OperatorVisitFailureCode, OperatorVisitId, OperatorVisitIneligibleReason,
    OperatorVisitNoProposalReason, OperatorVisitOutcome, OperatorVisitParent,
    OperatorVisitParentId, OperatorVisitSequence, OperatorVisitSourceRule,
    OperatorVisitUnsupportedCode, OperatorVisitValidationError, OperatorVisitWorkExhaustedCode,
    PREDECISION_CONTINUATION_COMMITMENT_SCHEMA_VERSION, PREDECISION_EVENT_SCHEMA_VERSION,
    PROPOSAL_REFINEMENT_LINEAGE_SCHEMA_VERSION, PreRefinementCandidateOccurrence,
    PredecisionConfigurationSelectedEvent, PredecisionContinuationCommitment,
    PredecisionContinuationDigest, PredecisionContinuationError, PredecisionContinuationHead,
    PredecisionContinuationIdentity, PredecisionContinuationInput, PredecisionContinuationPermit,
    PredecisionEventContext, PredecisionEventValidationError, PredecisionNeighborhoodDomainEvent,
    PredecisionOperatorDomainEvent, PredecisionProposalPoolEvent, PredecisionRepairDomainEvent,
    PredecisionRunStartEvent, ProposalRefinementLineageEvent,
    REFINEMENT_LAYER_TRANSITION_SCHEMA_VERSION, REFINEMENT_ROLLBACK_BOUNDARY_SCHEMA_VERSION,
    RefinementLayerTransition, RefinementOutputNode, RefinementPathStep,
    RefinementRollbackBoundary, RefinementVisitDisposition, RefinementVisitTransition,
    RestoreDisposition, RetainedRefinementLineage, SearchOperatorRole, SearchRunStartedTransition,
    SearchSource, SearchStateAuthority, SearchStateVisitId, SearchStateVisitIdentity,
    SearchableRestoreKind, SearchableRestoreOutcome, SearchableRestoreTransition,
    TerminalReturnedStateSource, TerminalReturnedStateTransition, TrajectoryInstallationTransition,
    TrialRollbackTransition, UnchangedRefinementOutput, ValidatedDomainEvidenceRef,
    VisitContinuityViolation,
};
pub use difficulty::{
    DestroySeverity, DestroySeverityPolicy, DifficultyAdjustmentPriority,
    DifficultyAdjustmentReason, DifficultyDirection, NeighborhoodDifficultyController,
    NeighborhoodDifficultyDecision, NeighborhoodSizeEvidence, NeighborhoodSizePolicy,
    SearchStagnationSignal, SeverityDecision, SizeDecision, TargetSolvedRateBand,
};
pub use explanation::{
    ConflictCore, CoreCompleteness, CoreConstraint, CoreEntity, CoreMinimality, CoreSourceLabel,
    FailureExplanation, FailureExplanationSource, ForcedUnfreezeHint, NeighborhoodExpansion,
    NeighborhoodExpansionReason, UnfreezeHintStrength,
};
pub use exploration::LnsExplorationConfig;
pub use exploration_report::{
    LnsExplorationPhaseDecision, LnsExplorationPhaseKind, LnsExplorationPhaseReport,
    LnsExplorationPhaseValidationError, LnsExplorationProbeOutcome, LnsExplorationProbeReport,
    LnsExplorationProbeStepReport, LnsExplorationSequenceKey, LnsExplorationSequenceStepKey,
};
pub use final_state::{
    LnsFinalStateOutcome, LnsFinalStatePolicy, LnsFinalStateReport, LnsStateRestoreError,
    LnsStateSnapshotStatus, NoLnsStateSnapshot,
};
pub use frontdoor::{
    run_lns, run_lns_with_decision_and_objective_evidence,
    run_lns_with_decision_and_objective_evidence_and_operators, run_lns_with_decision_evidence,
    run_lns_with_decision_evidence_and_operators,
    run_lns_with_decision_objective_and_phase_root_evidence, run_lns_with_phase_root_observer,
    run_lns_with_validated_config_and_decision_evidence,
    run_lns_with_validated_config_and_predecision_evidence,
};
pub use lifecycle::{
    LnsExplorationRestoreIdentity, LnsLifecycleEvent, LnsLifecycleIdentity, LnsLifecycleObserver,
    LnsLifecycleRestoreOutcome, LnsLifecycleRestoreSource, LnsRestoreScore,
};
pub use memory::{LnsMemoryOptions, LnsMemoryReport, RepeatStateReport, TabuReport};
pub use memory_validation::{
    LnsMemoryReportField, LnsMemoryReportValidationError, LnsMemoryScoreRole,
    LnsMemoryValidationContext,
};
pub use neighborhood::{Neighborhood, NeighborhoodSelector, RepairPoolBoundCapability};
pub use objective_evidence::{
    ArchiveObjectiveRestoreError, DeclaredTrialRefusal, EvaluatedObjectiveState,
    ExplorationObjectiveRestoreError, ObjectiveEvaluationFailure, ObjectiveObservationCaptureError,
    ObjectiveRestoreCaptureError, ObjectiveStateEvaluator, SelectedCommitCaptureError,
    TerminalObjectiveRestoreError, TrialMeasurement, TrialRefusalEvidence,
};
pub use operator_lifecycle::{
    ConvergentRefinementAlias, OperatorCandidateDraft, OperatorWorkContext, OperatorWorkEvidence,
    ProposalRefinementBinding, ProposalRefinementExecutionError,
    ProposalRefinementInvocationFailure, ProposalRefinementPreflightError, ProposalRefinementVisit,
    ProposalRefiner, ProposalRefinerError, ProposalRefinerRegistry, RefinedProposalCandidate,
    RefinedProposalCandidates, RefinementCandidatePath,
};
pub use operator_selection::SelectedNeighborhoodReceipt;
pub use operator_selection::{
    DEFAULT_DIRICHLET_TS_COLD_START_MIN_PULLS, DIRICHLET_TS_CLASS_COUNT, DIRICHLET_TS_CLASSES,
    DIRICHLET_TS_SCHEME_LABEL_V1, DirichletArmSample, DirichletClassParam, DirichletClassPriors,
    DirichletDecayContext, DirichletDecisionEvidence, DirichletPriorError, DirichletPriorTable,
    DirichletSampler, DirichletSamplerError, DirichletSelection, DirichletTsConfig,
    DiscountedDirichletArmState, GammaDraw, MAX_ATTEMPTS_MT, MAX_ATTEMPTS_POLAR,
    MAX_PRIOR_MILLI_COUNTS, NormalCacheState, PRIOR_MILLI_PER_COUNT, sample_and_select,
};
pub use operator_selection::{
    DEFAULT_UCB_COEFFICIENT_PPM, DEFAULT_UCB_COLD_START_MIN_PULLS, DiscountedUcbArmEvidence,
    DiscountedUcbArmState, OperatorSelectionPolicyConfig, OperatorSelectionPolicyError,
    UCB_COUNT_SCALE_Q32, UCB_DECAY_HALF_Q32, UCB_SCALE_Q, UCB_SCHEME_LABEL_V1, UCB_SCHEME_LABEL_V2,
    UcbArithmeticError, UcbArmEvidence, UcbArmState, UcbArmStateVersionError, UcbConfig,
    UcbDecayContext, UcbEpsilonFloorEvidence, UcbScore, VersionedUcbArmState, decay_signed_q32,
    decay_unsigned_q32, gamma_q32_for_half_life, pow_q32,
};
pub use operator_selection::{
    DestroyOperatorKind, LnsOperatorAction, LnsOperatorActionValidationError, LnsOperatorSelector,
    NeighborhoodSelectionAttempt, NeighborhoodSelectionAttemptOutcome, OperatorEligibility,
    OperatorIneligibilityReason, OperatorRewardReaction, OperatorRewardSummaryObservation,
    OperatorRewardUpdateSource, OperatorSegmentEvidence, OperatorSelectionAttemptOutcomeDraft,
    OperatorSelectionAttemptRecord, OperatorSelectionAttemptResult, OperatorSelectionConfigError,
    OperatorSelectionDebugMode, OperatorSelectionEvidence, OperatorSelectionExplorationConfig,
    OperatorSelectionPolicy, OperatorSelectionPolicyKind, OperatorSelectionRecord,
    OperatorSelectionSlot, OperatorSelectionSweepResult, OperatorSelectionTranscript,
    OperatorSelectionTranscriptError, PendingNeighborhoodOperatorVisit,
    ProposalBoundArithmeticOperation, ProposalBoundProjection, ProposalBoundProjectionEvidence,
    ProposalBoundProjectionRecord, ProposalBoundProjectionWireError, ProposalRealizationBound,
    ProposalRealizationBoundError, SegmentedRouletteConfig,
};
pub use operator_work::{DraftAttemptMeter, DraftAttemptMeterError, DraftAttemptMeterEvidence};
pub use orchestrator::{LnsRunError, LnsStateOriginTransition, run_lns_with_observer};
pub use phase_root_observation::{
    LnsPhaseRootActionDomain, LnsPhaseRootActionEntry, LnsPhaseRootContext, LnsPhaseRootObserver,
    PhaseRootObservationError,
};
pub use pre_lns::{
    MeasurementAvailability, OperatorLifecycleBindings, OperatorLifecycleKind,
    OperatorLifecycleRegistries, PRE_LNS_MAX_CANONICAL_SELECTION_RECORD_BYTES,
    PRE_LNS_RESOURCE_LIMITS_SCHEMA_VERSION, PRE_LNS_SELECTION_SCHEMA_VERSION,
    PRE_LNS_SELECTION_TRANSITION_SCHEMA_VERSION, PreLnsAssignmentScope, PreLnsBinding,
    PreLnsBrowserContainment, PreLnsCandidateLedger, PreLnsCandidateLedgerEntry,
    PreLnsCandidateLedgerOutcome, PreLnsCandidateOrigin, PreLnsExecutionError, PreLnsHeuristic,
    PreLnsHeuristicError, PreLnsNoSelectionReason, PreLnsObjectivePrimaryError,
    PreLnsObjectiveTransactionError, PreLnsObservedResources, PreLnsPreflightError, PreLnsRegistry,
    PreLnsResourceLimitsV1, PreLnsRssMeasurementSource, PreLnsScopeError, PreLnsScopeOutcome,
    PreLnsSelectionRecord, PreLnsSelectionTransition, PreLnsValidationArtifact,
    PreLnsValidationEligibilityError, PreLnsValidationManifestV1, PreLnsValidationObservationV1,
    PreLnsValidationPlatform,
};
pub(in crate::lns) use predecision::PredecisionOnlineRuntime;
pub use predecision::{
    CertifiedPredecisionCoverage, PREDECISION_DOMAIN_SCHEMA_VERSION,
    PREDECISION_STATE_REF_SCHEMA_VERSION, PredecisionAuthorityValidationError,
    PredecisionCertificationError, PredecisionConfigurationEligibility,
    PredecisionConfigurationEntry, PredecisionConfigurationSelection, PredecisionCoverageClass,
    PredecisionDomainDigest, PredecisionDomainDisposition, PredecisionDomainValidationError,
    PredecisionFactoredDomain, PredecisionFactoredParameter, PredecisionFactoredVariable,
    PredecisionFactoredVariableRef, PredecisionHardConstraint,
    PredecisionNeighborhoodDomainProvider, PredecisionNeighborhoodDomainRequest,
    PredecisionOperatorDomain, PredecisionOperatorDomainProvider, PredecisionOperatorDomainRequest,
    PredecisionOperatorEligibility, PredecisionOperatorEntry,
    PredecisionOperatorIneligibilityReason, PredecisionProposalAccounting,
    PredecisionProposalCandidate, PredecisionProposalEligibility, PredecisionProposalPool,
    PredecisionProposalPoolProjection, PredecisionProposalPoolProvider,
    PredecisionProposalPoolRequest, PredecisionProposalRejectionReason, PredecisionProviderBundle,
    PredecisionProviderRequestError, PredecisionProviderResult, PredecisionRepairDomainProvider,
    PredecisionRepairDomainRequest, PredecisionRunStartAuthority, PredecisionRunStartRequest,
    PredecisionRunStartValidationError, PredecisionSearchConfigurationDomain,
    PredecisionStateProvider, PredecisionStateRef, PredecisionStateRefValidationError,
    PredecisionStateRequest, PredecisionUnsupportedReason, ProofScope,
    UnsupportedPredecisionProvider,
};
pub use relationship::{
    NeighborhoodAnalysis, NeighborhoodEdge, NeighborhoodEdgeKind, NeighborhoodEdgeKindCount,
    NeighborhoodEdgeSource, NeighborhoodEdgeWeight, NeighborhoodGraph, NeighborhoodNode,
    NeighborhoodRelationship, NeighborhoodRelationshipReport,
};
pub use report::{
    LNS_ITERATION_REPORT_SCHEMA_VERSION, LNS_REPORT_SCHEMA_VERSION, LnsBuiltRepairStatus,
    LnsEnvelopeDecodeError, LnsEvidenceKind, LnsIterationReport, LnsOptions,
    LnsProposalOccurrenceIdentity, LnsRepairStatus, LnsReport, LnsReturnedStateOrigin,
    LnsSchemaVersionError, NeighborhoodFeedback, NeighborhoodOutcomeKind,
    SCORE_DELTA_SCHEMA_VERSION, ScoreDelta, ScoreDeltaValidationError,
};
pub use reward::{
    OPERATOR_REWARD_EVENT_SCHEMA_VERSION, OperatorCreditAssignment, OperatorRewardConfig,
    OperatorRewardEvent, OperatorRewardEventValidationError, OperatorRewardJoinKeys,
    OperatorRewardLedger, OperatorRewardObservation, OperatorRewardProjectionError,
    OperatorRewardSummary, OperatorRewardTable, RewardAccountingScope, RewardClass, RewardEffort,
    RewardEventRetention, RewardObjectiveDelta, RewardPoints, RewardRate, RewardReaction,
    RewardSegment, RewardSegmentPolicy,
};
pub use same_root::{
    SameRootBranchError, SameRootBranchOutcome, SameRootProblem, SameRootRecovery,
    SameRootRestorePhase, SameRootStateClassification, evaluate_same_root_branches,
    evaluate_same_root_branches_narrow,
};
pub use sampling::{
    AllocatedRepairBudget, DeterministicNeighborhoodRanker, NeighborhoodCandidate,
    NeighborhoodCandidateFeatures, NeighborhoodFeatureBatch, NeighborhoodRanker,
    NeighborhoodRankingReason, NeighborhoodRankingRecord, NeighborhoodSampler,
    NeighborhoodSamplingDecision, NeighborhoodSamplingRecord, NeighborhoodSamplingRejectionReason,
    NeighborhoodSamplingSummary, NeighborhoodSizeBucket, RankedNeighborhoodCandidate,
    RecentNeighborhoodOutcomes, RepairBudgetAllocator, SamplingNeighborhoodSelector,
    SelectedRepairNeighborhood, SelectedRepairQueue,
};
pub use score_state::{LnsScoreRole, LnsScoreStateError};

use crate::{
    EntityId, EvaluatedScore,
    repair::{RepairBackend, RepairResult, RepairSubproblem},
};

/// Builds a bounded subproblem from stable IDs.
#[must_use]
pub fn extract_subproblem(
    name: impl Into<String>,
    entities: Vec<EntityId>,
    current_score: EvaluatedScore,
) -> RepairSubproblem {
    RepairSubproblem::new(name, entities, current_score)
}

/// Runs a repair backend for a bounded subproblem.
#[must_use]
pub fn run_repair(backend: &impl RepairBackend, subproblem: &RepairSubproblem) -> RepairResult {
    backend.repair(subproblem)
}

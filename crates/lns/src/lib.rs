// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Generic, pull-driven LNS v2 kernel.
//!
//! The engine owns legal-menu capabilities, occurrence ordinals, lifecycle
//! transitions, and observer fan-out. Problem implementations own readable
//! inventory, exact structural state keys, action/candidate evidence, candidate
//! validation, and evaluation. Relationships remain readable and structural.

pub mod acceptance;
pub mod conflict;
pub mod declared;
pub mod event;
pub mod lifecycle;
pub mod lns;
pub mod min_conflicts;
pub mod portfolio;
pub mod proposal;
pub mod related;
pub mod relation;
pub mod run;
pub mod search;
pub mod search_policy;
pub mod stopping;
pub mod variable_selection;
pub mod work;

pub use acceptance::{AcceptancePolicy, AcceptanceReplay};
pub use conflict::{Conflict, ConflictEvaluation, ConflictSet, VariableId};
pub use declared::{
    CspProblem, DeclaredAction, DeclaredCandidate, DeclaredEvaluationAllowance,
    DeclaredEvaluationWork, DeclaredFinalValidationError, DeclaredInventory,
    DeclaredRealizationError, DeclaredValidationAllowance, DeclaredValidationWork,
    DeclaredWorkAccountingError, DeclaredWorkSpec,
};
pub use event::{
    AcceptanceOutcome, ActionOrdinal, AttemptedCandidateEvidence, BoundedRecorder,
    CandidateDecisionEvidence, CandidateOrdinal, ContractViolation, DeclaredRecorder,
    EventRecorder, ExhaustedCause, ExhaustedTransaction, ExhaustionCause, FinalValidationFailure,
    InvalidCandidateSubmission, InvalidRetentionCapacity, IterationOrdinal, LifecycleEvent,
    LifecycleEventFor, NoPolicy, NoopRecorder, Observers, PassCause, PassedTransaction,
    PolicyState, ReadOnlyPolicy, RecordingRecorder, RetentionCapacity, RetentionPolicy,
    RetentionSummary, RunOrdinal, RunStart, StateOccurrence, StateOrdinal, SummaryRecorder,
    TerminalEvent, TransactionEvent, TransactionOrdinal, TransactionOutcome,
    UnavailableActionEvidence,
};
pub use lifecycle::{Advance, Engine, TerminalCause, TerminalResult, TerminalResultFor};
pub use lns::{
    AttemptedRepair, ChangedToRealized, CompleteRealizationError, CompleteRealizationResult,
    ConstructedRepair, DestroyActionProblem, DestroySchedule, DestroySize, LnsProposer,
    MaterializationFacts, ProducerPhase, ReactiveDestroy, RealizationFacts, RealizedRepair,
    RejectedChanges, RelateChangesError, RelatedChanges, RelatedChangesResult, Repair,
    RepairContext, RepairResult, RepairSelection, SelectionContext, bind_complete_realization,
    relate_changes,
};
pub use min_conflicts::{
    AccountScoredRealization, ConflictWalk, ConflictWalkWorkspace, ConflictedK, IncidenceWeighted,
    IncidenceWeightedWorkspace, MinConflictsProblem, MinConflictsRepair, MinConflictsWorkspace,
    ProbeMeter, RandomK, RelatedWalk, RelatedWalkWorkspace, ScoredEvidence,
    ScoredMinConflictsRepair, ScoredMinConflictsWorkspace, ScoredRealizationFailure,
    ScoredRealizationPrecondition, ScoredWorkUnits, SelectFreed,
};
pub use portfolio::{
    DeclaredOperator, DeclaredPortfolio, DirectProposalSource, DistinctPrivateBinding,
    IdentityPolicyView, OperatorCapability, OperatorDescriptor, OperatorEntry, OperatorMenu,
    OperatorName, OperatorOrdinal, OperatorPortfolio, OperatorSelectionError,
    OperatorSelectionRejection, OperatorSelectionRejectionEvidence, OperatorSelectionResult,
    PolicyViewAdapter, PortfolioBuilderError, PortfolioDeclarationError, PortfolioSelectionPolicy,
    ProposalSource, ProposalSourceKind, SelectedOperator, SelectedOperatorEvidence,
};
pub use proposal::{
    AccountingRejectionFacts, ActionCapability, ActionFacts, CandidateAttempt, CandidateSubmission,
    CompletionErrorFacts, PrefixErrorFacts, ProposalContext, ProposalData, ProposalDecision,
    ProposalMenu, ProposalProgressFacts, ProposalStep, ProposalTerminal, ProposalTerminalFacts,
    RealizedAction, RelationPrefixFacts, RepairConstructed, SelectedAction, UnavailableAction,
    UnavailableCause,
};
pub use related::RelatedVariables;
pub use relation::{
    CandidateRelations, CandidateRelationsCompletionError, CandidateRelationsCompletionResult,
    CandidateRelationsError, CandidateRelationsPrefix, CandidateRelationsPrefixError, ChangedValue,
    ChangedValueError, OrderedValues, OrderedValuesError, RelationEdge, RelationEdges,
    RelationEdgesError,
};
pub use run::{RunSequence, StartedRun};
pub use search::{
    BackendUsed, CandidateAttemptFacts, CandidateAttemptFactsData, CandidateFacts,
    CandidateFactsData, CandidateValidationError, CandidateValidationErrorData, Evaluated,
    EvaluatedCandidateFacts, EvaluatedCandidateFactsData, EvaluatedState, Evaluation,
    EvaluationContext, EvaluationUsed, LegalMenu, MaterializationUsed, NoQuality, PhaseExecution,
    Problem, ProblemWorkSpec, Propose, RealizationUsed, RepairConstructionUsed, RunSetupEvaluation,
    Score, SelectionUsed, ValidationUsed,
};
pub use search_policy::{SearchPolicyState, SearchPolicyView};
pub use stopping::StoppingRule;
pub use variable_selection::{
    LegalDomainTooSmall, LegalVariables, NonFiniteScoreClass, ReadyScorer, ScoreFreed,
    ScoredAbstainedWork, ScoredFailedWork, ScoredRealizationDisposition, ScoredRealizationEvidence,
    ScoredRealizationWork, ScoredResolverWork, ScoredSelectedWork, ScoredSelectionError,
    ScoredSelectionFailure, ScoredSelectionOutcome, ScoredSelectionWorkspace, ScorerInvocation,
    ScorerInvocationFor, ScorerPreflight, ScorerRuntimeIncompatibility, ScoringContext,
    SelectedVariables, VariableScoreRow, VariableSelectionDomain, VariableSelectionWorkspace,
    with_scored_variables, with_selected_variables,
};
pub use work::{
    CountedPrecondition, CountedSelectionArbitration, CountedSelectionCompositionCause,
    CountedSelectionCompositionError, CountedWork, CountedWorkError, CountedWorkSpec,
    IterationBudget, IterationGrant, PhaseAllowanceExceeded, PhaseFailure, PhaseFailureCode,
    PhaseKind, PhaseStopClass, PhaseWorkBudget, PhaseWorkBudgetComponents, PhaseWorkRemaining,
    PhaseWorkVector, ProtocolRejection, SelectionCompositionError, SelectionCompositionResult,
    SelectionSpec, SelectionWorkSpec, checked_phase_allowance,
};

pub use constraint_solver_model::{FeasibilityFirstScore, ViolationCount};
pub use deterministic_rng::{
    DeterministicRng, ReplayEvidenceError, ReproducibleRng, RngEvidence, RngStreamLabel,
    WeightedSampleExt, WeightedSamplingError, WeightedSamplingWorkspace,
};
pub use deterministic_rng::{ReservoirSampleExt, ShuffleRngExt};

#[cfg(test)]
mod v2_tests;

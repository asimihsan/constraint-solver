// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Compiling authority for the pull-driven `constraint-solver-lns` v2 surface.
//!
//! Every closed state machine is matched wildcard-free. The fixture names the
//! structural inventory, menu, action, candidate, and state agreement seams
//! directly; removed v1 receipts and push observers have no compatibility pin.

#![allow(dead_code, reason = "compiling the named shapes is the assertion")]
#![allow(
    clippy::expect_used,
    reason = "surface scaffolding fails loudly when its own fixtures are invalid"
)]
#![allow(
    clippy::redundant_type_annotations,
    reason = "explicit types are the conformance assertions"
)]
#![allow(
    clippy::let_underscore_must_use,
    reason = "explicit discarded values pin compile-time surface shapes"
)]

use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};

use constraint_solver_lns::min_conflicts::{
    MinConflictsBackend, MinConflictsMaterialization, MinConflictsRealization,
    MinConflictsRepairConstruction,
};
use constraint_solver_lns::related::RelatedVariables;
use constraint_solver_lns::{
    AcceptanceOutcome, AcceptancePolicy, Advance, AttemptedRepair, CandidateFacts,
    CandidateValidationError, CandidateValidationErrorData, ChangedValue, ChangedValueError,
    Conflict, ConflictEvaluation, ConflictSet, ConflictWalk, ConflictWalkWorkspace, ConflictedK,
    ConstructedRepair, ContractViolation, CountedPrecondition, CountedWork, CountedWorkSpec,
    CspProblem, DeclaredEvaluationAllowance, DeclaredValidationAllowance, DestroyActionProblem,
    DestroySchedule, DestroySize, DeterministicRng, Engine, EvaluatedCandidateFacts,
    EvaluatedState, Evaluation as _, EvaluationContext, FeasibilityFirstScore, IncidenceWeighted,
    IncidenceWeightedWorkspace, IterationBudget, IterationGrant, LegalVariables, LifecycleEvent,
    LifecycleEventFor, LnsProposer, MaterializationFacts, MinConflictsProblem, MinConflictsRepair,
    MinConflictsWorkspace, NoPolicy, NoQuality, Observers, OrderedValues, PhaseExecution,
    PhaseFailure, PhaseFailureCode, PhaseWorkBudget, PhaseWorkBudgetComponents, ProbeMeter,
    Problem, ProducerPhase, ProposalContext, ProposalData, ProposalMenu, Propose, RandomK,
    ReactiveDestroy, ReadyScorer, RealizationFacts, RecordingRecorder, RelationEdge, RelationEdges,
    Repair, RepairResult, RepairSelection, ReproducibleRng as _, RunSequence, RunSetupEvaluation,
    Score, ScoreFreed, ScoredRealizationEvidence, ScoredResolverWork, ScoredSelectionOutcome,
    ScoredSelectionWorkspace, ScorerInvocation, ScorerPreflight, ScorerRuntimeIncompatibility,
    ScoringContext, SelectFreed, SelectedVariables, SelectionUsed, StoppingRule, TerminalCause,
    TerminalResultFor, TransactionOutcome, VariableId, VariableScoreRow, VariableSelectionDomain,
    VariableSelectionWorkspace, ViolationCount, WeightedSamplingWorkspace, advance_or_finish,
    with_scored_variables, with_selected_variables,
};

#[path = "frozen_surface/rng.rs"]
pub mod frozen_rng;
#[path = "frozen_surface/selection.rs"]
pub mod frozen_selection;

#[path = "frozen_surface/problem.rs"]
pub mod frozen_problem;
use frozen_problem::*;
#[path = "frozen_surface/conflict.rs"]
pub mod frozen_conflict;
use frozen_conflict::*;

fn frozen_work_and_stopping() -> (IterationBudget, IterationGrant, StoppingRule<NoQuality>) {
    let one = NonZeroU64::MIN;
    let budget = IterationBudget::iterations(one);
    let grant = IterationGrant::iterations(one);
    let stopping = StoppingRule::none()
        .with_target(FeasibilityFirstScore::new(
            ViolationCount::new(0),
            NoQuality,
        ))
        .with_stagnation(one);
    (budget, grant, stopping)
}

fn frozen_phase_work_budget() -> PhaseWorkBudget<CountedWorkSpec> {
    let allowance = CountedWork(1);
    PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: allowance,
        realization: allowance,
        repair_construction: allowance,
        backend: allowance,
        materialization: allowance,
        evaluation: allowance,
        validation: allowance,
    })
}

fn frozen_acceptance() -> AcceptancePolicy {
    let history = NonZeroUsize::MIN;
    let _: AcceptancePolicy = AcceptancePolicy::late_acceptance(history);
    let _: AcceptancePolicy = AcceptancePolicy::diversified_late_acceptance(history);
    AcceptancePolicy::greedy()
}

fn frozen_destroy() -> DestroySchedule {
    let size = DestroySize::new(NonZeroUsize::MIN);
    let mut schedule = DestroySchedule::fixed(size);
    let _: DestroySchedule =
        DestroySchedule::fraction(NonZeroU32::MIN, NonZeroU32::MIN, NonZeroUsize::MIN);
    let _: DestroySchedule = DestroySchedule::reactive(ReactiveDestroy {
        initial: size,
        ceiling: size,
        grow_after: NonZeroU64::MIN,
    });
    let _: DestroySize = schedule.next_size();
    schedule.record(true);
    schedule
}

fn frozen_engine() {
    let (budget, grant, stopping) = frozen_work_and_stopping();
    let mut runs = RunSequence::new();
    let engine = Engine::builder()
        .started(runs.start_run("frozen structural configuration"))
        .problem(FrozenProblem::new())
        .proposer(FrozenProposer)
        .observers(Observers::new(NoPolicy, RecordingRecorder::default()))
        .initial(3)
        .budget(budget)
        .phase_work_budget(frozen_phase_work_budget())
        .rng(DeterministicRng::new(0))
        .stopping(stopping)
        .acceptance(frozen_acceptance())
        .build();
    let _: &EvaluatedState<FrozenProblem> = engine.best();
    let _: &EvaluatedState<FrozenProblem> = engine.current();
    let _: &[LifecycleEventFor<&'static str, FrozenProblem>] = engine.recorder().events();

    match engine.advance(grant) {
        Advance::Paused(paused) => {
            let report: TerminalResultFor<
                &'static str,
                FrozenProblem,
                NoPolicy,
                RecordingRecorder<&'static str, FrozenProblem>,
            > = paused.finish();
            frozen_terminal_cause(&report.cause);
        }
        Advance::Terminal(report) => frozen_terminal_cause(&report.cause),
    }
}

fn frozen_terminal_cause(cause: &TerminalCause<FrozenProblem>) {
    match cause {
        TerminalCause::BudgetExhausted
        | TerminalCause::PhaseWorkExhausted { .. }
        | TerminalCause::PhaseWorkAccountingRejected { .. }
        | TerminalCause::Abandoned { .. }
        | TerminalCause::FeasibilityReached { .. }
        | TerminalCause::TargetReached { .. }
        | TerminalCause::Stagnated { .. }
        | TerminalCause::ContractViolation(
            ContractViolation::InvalidCandidateSubmission(_)
            | ContractViolation::ProposalProtocol(_),
        ) => {}
    }
}

fn frozen_observation() {
    let recording: RecordingRecorder<&'static str, FrozenProblem> = RecordingRecorder::default();
    let _: &[LifecycleEventFor<&'static str, FrozenProblem>] = recording.events();
    let _: Option<LifecycleEvent<&'static str, FrozenProblem>> = None;
    let _: Option<AcceptanceOutcome> = None;
    let _: Option<TransactionOutcome<FrozenProblem>> = None;

    let evaluation = FrozenProblem::evaluate(1);
    let _: FeasibilityFirstScore<NoQuality> = evaluation.score();
}

#[test]
fn the_frozen_surface_compiles() {
    let surface: [fn(); 4] = [
        frozen_engine,
        frozen_selection::frozen_declared_layer,
        frozen_observation,
        frozen_rng::frozen_reproducible_rng_surface,
    ];
    assert_eq!(surface.len(), 4);
}

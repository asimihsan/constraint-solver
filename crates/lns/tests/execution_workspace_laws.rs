// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://www.mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws for operation-policy and execution-workspace separation.

#![allow(
    clippy::expect_used,
    reason = "law-test scaffolding fails loudly when it is itself invalid"
)]
#![allow(
    clippy::panic,
    reason = "law-test scaffolding rejects an impossible terminal on a strict partial grant"
)]

mod support;

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use constraint_solver_lns::{
    AcceptancePolicy, Advance, CountedWork, CspProblem, DeclaredEvaluationAllowance,
    DeclaredValidationAllowance, DestroySchedule, DeterministicRng, Engine, EvaluatedState,
    IterationBudget, IterationGrant, LegalVariables, LnsProposer, MinConflictsRepair,
    MinConflictsWorkspace, NoopRecorder, Observers, PhaseWorkBudget, PhaseWorkBudgetComponents,
    Problem as _, RecordingRecorder, Repair, RepairContext, RepairResult, ReproducibleRng as _,
    RunSequence, RunSetupEvaluation, SelectFreed, SelectionContext, StoppingRule, TerminalCause,
    VariableId,
};
use proptest::prelude::{ProptestConfig, any, proptest};

use support::{
    Countdown, countdown_candidate_result, destroy_size, phase_work_budget, select_countdown_action,
};

#[derive(Clone)]
struct WorkspaceRepair {
    factories: Rc<Cell<u32>>,
}

#[derive(Default)]
struct StepWorkspace {
    calls: u32,
}

impl Repair<Countdown> for WorkspaceRepair {
    type Workspace = StepWorkspace;

    fn new_workspace(&self) -> Self::Workspace {
        self.factories.set(self.factories.get().saturating_add(1));
        StepWorkspace::default()
    }

    fn select<'menu>(
        &self,
        context: SelectionContext<'menu, '_, Countdown>,
        _workspace: &mut Self::Workspace,
    ) -> constraint_solver_lns::RepairSelection<'menu, Countdown>
    where
        support::CountdownAction: 'menu,
    {
        let SelectionContext {
            destroy, actions, ..
        } = context;
        select_countdown_action(destroy, actions)
    }

    fn repair(
        &self,
        context: RepairContext<'_, Countdown>,
        workspace: &mut Self::Workspace,
    ) -> RepairResult<Countdown> {
        let RepairContext {
            current,
            requested,
            rng,
            ..
        } = context;
        let _draw = deterministic_rng::ReproducibleRng::next_bool(rng);
        workspace.calls = workspace.calls.saturating_add(1);
        current.state().checked_sub(workspace.calls).map_or_else(
            || RepairResult::RealizationFailed {
                used: constraint_solver_lns::CountedWork(1),
                failure: constraint_solver_lns::PhaseFailure::new(
                    constraint_solver_lns::PhaseFailureCode::ProducerRejected,
                    u64::from(workspace.calls),
                ),
            },
            |next| countdown_candidate_result(requested, *current.state(), next),
        )
    }
}

struct WorkspaceRun {
    cause: TerminalCause<Countdown>,
    best: u32,
    current: u32,
    iterations: u64,
    rng: deterministic_rng::RngEvidence,
    events: Vec<constraint_solver_lns::LifecycleEvent<&'static str, Countdown>>,
    factories: u32,
}

fn run_workspace_stepper(seed: u64, first_grant: Option<u64>) -> WorkspaceRun {
    let factories = Rc::new(Cell::new(0));
    let repair = WorkspaceRepair {
        factories: Rc::clone(&factories),
    };
    let workspace = repair.new_workspace();
    let proposer = LnsProposer::new(repair, workspace);
    let mut runs = RunSequence::new();
    let engine = Engine::builder()
        .started(runs.start_run("workspace stepper"))
        .problem(Countdown)
        .proposer(proposer)
        .observers(Observers::new(
            DestroySchedule::fixed(destroy_size(1)),
            RecordingRecorder::default(),
        ))
        .initial(20)
        .budget(IterationBudget::iterations(
            NonZeroU64::new(4).expect("non-zero law budget"),
        ))
        .phase_work_budget(phase_work_budget(20, 4))
        .rng(DeterministicRng::new(seed))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build();
    let report = if let Some(grant) = first_grant {
        let first = IterationGrant::iterations(NonZeroU64::new(grant).expect("non-zero law grant"));
        let Advance::Paused(paused) = engine.advance(first) else {
            panic!("a strict partial grant must pause");
        };
        paused.run_to_terminal()
    } else {
        engine.run_to_terminal()
    };
    let events = report.recorder().events().to_vec();
    WorkspaceRun {
        cause: report.cause,
        best: *report.best.state(),
        current: *report.current.state(),
        iterations: report.iterations,
        rng: report.rng,
        events,
        factories: factories.get(),
    }
}

fn law_workspace_survives_grants_and_is_fresh_per_engine(seed: u64, split_tag: u8) {
    let split = 1 + u64::from(split_tag.rem_euclid(3));
    let uninterrupted = run_workspace_stepper(seed, None);
    let paused = run_workspace_stepper(seed, Some(split));

    assert_eq!(
        paused.cause, uninterrupted.cause,
        "grant split preserves cause"
    );
    assert_eq!(
        paused.best, uninterrupted.best,
        "grant split preserves best"
    );
    assert_eq!(
        paused.current, uninterrupted.current,
        "grant split preserves current"
    );
    assert_eq!(
        paused.iterations, uninterrupted.iterations,
        "grant split preserves work"
    );
    assert_eq!(paused.rng, uninterrupted.rng, "grant split preserves RNG");
    assert_eq!(
        paused.events, uninterrupted.events,
        "grant split preserves events"
    );
    assert_eq!(
        uninterrupted.factories, 1,
        "one engine creates one workspace"
    );
    assert_eq!(
        paused.factories, 1,
        "pausing must not recreate the workspace"
    );

    let second_fresh_run = run_workspace_stepper(seed, None);
    assert_eq!(
        second_fresh_run.factories, 1,
        "a fresh engine creates a fresh workspace"
    );
    assert_eq!(
        second_fresh_run.current, uninterrupted.current,
        "fresh workspaces replay identically"
    );
}

#[derive(Default)]
struct FactoryWorkspace {
    ready: bool,
}

#[derive(Clone)]
struct FactorySelector {
    factories: Rc<Cell<u32>>,
}

impl SelectFreed<CspProblem<u8>> for FactorySelector {
    type Workspace = FactoryWorkspace;

    fn new_workspace(&self) -> Self::Workspace {
        self.factories.set(self.factories.get().saturating_add(1));
        FactoryWorkspace { ready: true }
    }

    fn select(
        &self,
        _problem: &CspProblem<u8>,
        _current: &EvaluatedState<CspProblem<u8>>,
        legal: LegalVariables<'_>,
        _destroy: constraint_solver_lns::DestroySize,
        _rng: &mut DeterministicRng,
        workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        assert!(
            workspace.ready,
            "the selector factory must initialize its workspace"
        );
        if let Some(first) = legal.iter().next() {
            selected.push(first);
        }
    }
}

fn law_composites_delegate_workspace_factories(seed: u64) {
    let mut problem = CspProblem::new();
    let variables = problem.variables(2, vec![0_u8, 1]);
    problem.constraint(
        variables,
        |values| matches!(values, [left, right] if left != right),
    );
    let factories = Rc::new(Cell::new(0));
    let selector = FactorySelector {
        factories: Rc::clone(&factories),
    };
    let repair = MinConflictsRepair::new(selector);
    let workspace =
        <MinConflictsRepair<FactorySelector> as Repair<CspProblem<u8>>>::new_workspace(&repair);
    let proposer = LnsProposer::new(repair, workspace);
    let phase_budget = PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: CountedWork(16),
        realization: CountedWork(16),
        repair_construction: CountedWork(16),
        backend: CountedWork(16),
        materialization: CountedWork(16),
        evaluation: DeclaredEvaluationAllowance {
            evaluations: 1,
            constraint_tests: 1,
            soft_objective_evaluations: 1,
        },
        validation: DeclaredValidationAllowance {
            validations: 1,
            decisions: 2,
            constraint_tests: 1,
            soft_objective_evaluations: 1,
            evaluation_comparisons: 1,
        },
    });
    let mut runs = RunSequence::new();
    let report = Engine::builder()
        .started(runs.start_run("nested workspace factory"))
        .problem(problem)
        .proposer(proposer)
        .observers(Observers::new(
            DestroySchedule::fixed(destroy_size(1)),
            NoopRecorder,
        ))
        .initial(vec![0, 0])
        .budget(IterationBudget::iterations(NonZeroU64::MIN))
        .phase_work_budget(phase_budget)
        .rng(DeterministicRng::new(seed))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal();
    assert_eq!(
        factories.get(),
        1,
        "nested selector factory is forwarded once"
    );
    assert_eq!(
        report.iterations, 1,
        "factory-initialized selection completes work"
    );
}

fn law_warmed_min_conflicts_workspace_replays(seed: u64) {
    let mut problem = CspProblem::new();
    let variables = problem.variables(2, vec![0_u8, 1, 2]);
    problem.constraint(
        variables,
        |values| matches!(values, [left, right] if left != right),
    );
    let repair = MinConflictsRepair::new(constraint_solver_lns::RandomK);
    let warm_current = RunSetupEvaluation::evaluate(&problem, vec![0, 0])
        .into_parts()
        .0;
    let target = RunSetupEvaluation::evaluate(&problem, vec![1, 1])
        .into_parts()
        .0;
    let mut warmed: MinConflictsWorkspace<(), u8> = <MinConflictsRepair<
        constraint_solver_lns::RandomK,
    > as Repair<CspProblem<u8>>>::new_workspace(
        &repair
    );
    let mut warm_rng = DeterministicRng::new(91);
    let destroy = destroy_size(2);
    let action = problem
        .legal_menu(&target)
        .into_iter()
        .find(|action| action.destroy == destroy)
        .expect("declared menu contains the requested destroy size");
    let requested = problem.requested_scope(&action);
    let _warmup = repair.repair(
        RepairContext {
            problem: &problem,
            current: &warm_current,
            destroy,
            requested: &requested,
            rng: &mut warm_rng,
        },
        &mut warmed,
    );
    let mut fresh: MinConflictsWorkspace<(), u8> = <MinConflictsRepair<
        constraint_solver_lns::RandomK,
    > as Repair<CspProblem<u8>>>::new_workspace(
        &repair
    );
    let mut fresh_rng = DeterministicRng::new(seed);
    let mut warmed_rng = DeterministicRng::new(seed);
    let fresh_proposal = repair.repair(
        RepairContext {
            problem: &problem,
            current: &target,
            destroy,
            requested: &requested,
            rng: &mut fresh_rng,
        },
        &mut fresh,
    );
    let warmed_proposal = repair.repair(
        RepairContext {
            problem: &problem,
            current: &target,
            destroy,
            requested: &requested,
            rng: &mut warmed_rng,
        },
        &mut warmed,
    );
    let RepairResult::Candidate {
        attempted: warmed_attempt,
        materialized: warmed_materialized,
        ..
    } = warmed_proposal
    else {
        panic!("warmed workspace produces a candidate");
    };
    let RepairResult::Candidate {
        attempted: fresh_attempt,
        materialized: fresh_materialized,
        ..
    } = fresh_proposal
    else {
        panic!("fresh workspace produces a candidate");
    };
    assert_eq!(
        warmed_materialized.state, fresh_materialized.state,
        "workspace reuse preserves candidate state"
    );
    assert_eq!(
        warmed_attempt.evidence, fresh_attempt.evidence,
        "workspace reuse preserves candidate evidence"
    );
    assert_eq!(
        warmed_rng.evidence(),
        fresh_rng.evidence(),
        "warm buffers preserve RNG replay"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn workspace_lifecycle_is_generated(seed in any::<u64>(), split_tag in any::<u8>()) {
        law_workspace_survives_grants_and_is_fresh_per_engine(seed, split_tag);
    }

    #[test]
    fn nested_factory_delegation_is_generated(seed in any::<u64>()) {
        law_composites_delegate_workspace_factories(seed);
    }

    #[test]
    fn warmed_min_conflicts_workspace_is_generated(seed in any::<u64>()) {
        law_warmed_min_conflicts_workspace_replays(seed);
    }
}

#[test]
fn workspace_laws_are_also_driven_by_bolero() {
    bolero::check!()
        .with_type::<(u64, u8)>()
        .for_each(|(seed, split_tag)| {
            law_workspace_survives_grants_and_is_fresh_per_engine(*seed, *split_tag);
            law_composites_delegate_workspace_factories(*seed);
            law_warmed_min_conflicts_workspace_replays(*seed);
        });
}

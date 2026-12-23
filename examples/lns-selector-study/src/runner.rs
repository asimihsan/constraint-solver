// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Execution of the frozen matched cells. Nothing here chooses study settings.

#![expect(
    clippy::expect_used,
    reason = "all expect sites unwrap nonzero frozen protocol literals"
)]

use std::num::{NonZeroU64, NonZeroUsize};
use std::time::Instant;

use constraint_solver_example_lns_employee_scheduling::{
    ScheduleQuality, Shift, schedule_problem, two_week_instance,
};
use constraint_solver_lns::{
    AcceptancePolicy, DestroySchedule, DestroySize, DeterministicRng, Engine,
    FeasibilityFirstScore, IterationBudget, LnsProposer, MinConflictsProblem, MinConflictsRepair,
    NoQuality, Observers, ProbeMeter, Problem, RelatedVariables, RelatedWalk, ReproducibleRng as _,
    RunSequence, RunSetupEvaluation, StoppingRule, ViolationCount,
};

use crate::StudyBudget;
use crate::fixtures::colouring::{queen_five, sparse};
use crate::fixtures::nqueens;
use crate::fixtures::rectangles::ClusteredRectangles;
use crate::fixtures::scheduling;
use crate::instrumentation::{CountNoops, NoopMeter, StudySink};
use crate::manifest::FixtureInputs;
use crate::protocol::StudyProtocol;
use crate::report::{ROW_SCHEMA_VERSION, RunRow, StudyTerminal};
use crate::selector::{SelectorArm, UnweightedRelated};

const SEARCH_CELLS: u64 = 50;

struct RunMetrics<Q> {
    terminal: StudyTerminal,
    terminal_iteration: u64,
    target_iteration: Option<u64>,
    initial_score: FeasibilityFirstScore<Q>,
    best_score: FeasibilityFirstScore<Q>,
    decided: u64,
    passes: u64,
    evaluations: u64,
    probes: u64,
    noops: u64,
    rng: constraint_solver_lns::RngEvidence,
    wall_time_ns: u128,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct StudyRunConfiguration {
    search_seed: u64,
    destroy_size: usize,
    budget_iterations: u64,
}

/// Executes all 1,300 frozen rows in canonical fixture/cell/arm order.
#[must_use]
pub fn run_full(protocol: &StudyProtocol) -> Vec<RunRow> {
    let mut rows = Vec::with_capacity(1_300);
    for search_seed in 0..SEARCH_CELLS {
        append_cell(&mut rows, protocol, search_seed);
    }
    rows
}

/// Executes the specified 26-row deterministic replay slice.
#[must_use]
pub fn run_replay_slice(protocol: &StudyProtocol) -> Vec<RunRow> {
    let mut rows = Vec::with_capacity(26);
    append_cell(&mut rows, protocol, 11);
    rows
}

fn append_cell(rows: &mut Vec<RunRow>, protocol: &StudyProtocol, search_seed: u64) {
    append_satisfaction_fixture(
        rows,
        protocol,
        "q5",
        "queen-graph-v1:side=5:colours=5",
        None,
        None,
        queen_five(),
        search_seed,
        2,
        2_000,
    );
    append_satisfaction_fixture(
        rows,
        protocol,
        "sparse-er-24",
        "erdos-renyi-pair-order-v1:order=24:percent=25:colours=5",
        Some(10_000_u64.saturating_add(search_seed)),
        None,
        sparse(search_seed),
        search_seed,
        2,
        1_000,
    );
    append_nqueens(rows, protocol, search_seed);
    append_rectangles(rows, protocol, search_seed);
    append_scheduling(rows, protocol, search_seed);
}

#[expect(
    clippy::too_many_arguments,
    reason = "one call binds every specified fixture setting visibly"
)]
fn append_satisfaction_fixture(
    rows: &mut Vec<RunRow>,
    protocol: &StudyProtocol,
    fixture_id: &str,
    generator_id: &str,
    instance_seed: Option<u64>,
    start_seed: Option<u64>,
    case: crate::fixtures::colouring::ColouringCase,
    search_seed: u64,
    destroy: usize,
    budget: u64,
) {
    for arm in SelectorArm::all() {
        let arm_id = arm.label();
        let metrics = run_satisfaction(
            case.problem.clone(),
            case.initial.clone(),
            arm,
            search_seed,
            destroy,
            budget,
        );
        rows.push(row(
            protocol,
            fixture_id,
            generator_id,
            instance_seed,
            start_seed,
            case.inputs(),
            search_seed,
            arm_id,
            None,
            destroy,
            budget,
            "greedy",
            metrics,
            |_| Vec::new(),
        ));
    }
}

fn append_nqueens(rows: &mut Vec<RunRow>, protocol: &StudyProtocol, search_seed: u64) {
    let case = nqueens::cell(search_seed);
    for arm in SelectorArm::all() {
        let arm_id = arm.label();
        let metrics = run_satisfaction(
            constraint_solver_example_lns_nqueens_declared::n_queens(16),
            case.initial.clone(),
            arm,
            search_seed,
            2,
            2_000,
        );
        rows.push(row(
            protocol,
            "declared-nqueens-16",
            "declared-n-queens-v1:side=16",
            None,
            Some(case.start_seed),
            case.inputs(),
            search_seed,
            arm_id,
            None,
            2,
            2_000,
            "greedy",
            metrics,
            |_| Vec::new(),
        ));
    }
}

fn append_rectangles(rows: &mut Vec<RunRow>, protocol: &StudyProtocol, search_seed: u64) {
    let problem = ClusteredRectangles::study_fixture();
    let initial = problem.start();
    let inputs = problem.inputs();
    for arm in SelectorArm::all() {
        let arm_id = arm.label();
        let metrics =
            run_satisfaction(problem.clone(), initial.clone(), arm, search_seed, 5, 3_000);
        rows.push(row(
            protocol,
            "clustered-rectangles",
            "clustered-rectangle-path-v1:lanes=6,6:width=4:height=4:gap=2",
            None,
            None,
            inputs.clone(),
            search_seed,
            arm_id,
            None,
            5,
            3_000,
            "greedy",
            metrics,
            |_| Vec::new(),
        ));
    }
}

fn append_scheduling(rows: &mut Vec<RunRow>, protocol: &StudyProtocol, search_seed: u64) {
    let case = scheduling::cell(search_seed);
    for arm in SelectorArm::all() {
        let arm_id = arm.label();
        let metrics = run_schedule(
            schedule_problem(&two_week_instance()),
            case.initial.clone(),
            arm,
            search_seed,
        );
        rows.push(schedule_row(
            protocol,
            &case,
            search_seed,
            arm_id,
            None,
            metrics,
        ));
    }
    let metrics = run_schedule_unweighted(
        schedule_problem(&two_week_instance()),
        case.initial.clone(),
        search_seed,
    );
    rows.push(schedule_row(
        protocol,
        &case,
        search_seed,
        "RelatedWalk",
        Some("unweighted-structural-mass"),
        metrics,
    ));
}

fn schedule_row(
    protocol: &StudyProtocol,
    case: &scheduling::SchedulingCase,
    search_seed: u64,
    arm_id: &str,
    ablation: Option<&str>,
    metrics: RunMetrics<ScheduleQuality>,
) -> RunRow {
    row(
        protocol,
        "two-week",
        "two-week-employee-scheduling-v1",
        None,
        Some(case.start_seed),
        case.inputs(),
        search_seed,
        arm_id,
        ablation,
        3,
        2_000,
        "late-acceptance-history-50",
        metrics,
        |quality| vec![quality.worst_overshoot, quality.preference_violations],
    )
}

fn run_satisfaction<P, V>(
    problem: P,
    initial: Vec<V>,
    arm: SelectorArm,
    search_seed: u64,
    destroy: usize,
    budget: u64,
) -> RunMetrics<NoQuality>
where
    P: MinConflictsProblem<Value = V>
        + RelatedVariables
        + constraint_solver_lns::DestroyActionProblem
        + Problem<State = Vec<V>, Quality = NoQuality>
        + StudyBudget,
    V: Copy + Eq,
{
    run(
        problem,
        initial,
        arm,
        search_seed,
        destroy,
        budget,
        AcceptancePolicy::greedy(),
        StoppingRule::none().with_target(FeasibilityFirstScore::new(
            ViolationCount::new(0),
            NoQuality,
        )),
    )
}

fn run_schedule(
    problem: constraint_solver_lns::CspProblem<Shift, ScheduleQuality>,
    initial: Vec<Shift>,
    arm: SelectorArm,
    search_seed: u64,
) -> RunMetrics<ScheduleQuality> {
    run(
        problem,
        initial,
        arm,
        search_seed,
        3,
        2_000,
        AcceptancePolicy::late_acceptance(NonZeroUsize::new(50).expect("history is nonzero")),
        StoppingRule::none(),
    )
}

fn run_schedule_unweighted(
    problem: constraint_solver_lns::CspProblem<Shift, ScheduleQuality>,
    initial: Vec<Shift>,
    search_seed: u64,
) -> RunMetrics<ScheduleQuality> {
    run(
        UnweightedRelated::new(problem),
        initial,
        SelectorArm::RelatedWalk(RelatedWalk),
        search_seed,
        3,
        2_000,
        AcceptancePolicy::late_acceptance(NonZeroUsize::new(50).expect("history is nonzero")),
        StoppingRule::none(),
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "one generic execution site receives all frozen engine inputs explicitly"
)]
fn run<P, V, Q>(
    problem: P,
    initial: Vec<V>,
    arm: SelectorArm,
    search_seed: u64,
    destroy: usize,
    budget: u64,
    acceptance: AcceptancePolicy,
    stopping: StoppingRule<Q>,
) -> RunMetrics<Q>
where
    P: MinConflictsProblem<Value = V>
        + RelatedVariables
        + constraint_solver_lns::DestroyActionProblem
        + Problem<State = Vec<V>, Quality = Q>
        + StudyBudget,
    V: Copy + Eq,
    Q: Copy + Ord,
{
    let initial_score = RunSetupEvaluation::evaluate(&problem, initial.clone())
        .evaluated()
        .score();
    let probes = ProbeMeter::new();
    let noops = NoopMeter::new();
    let metered_repair = MinConflictsRepair::new(arm).metered(probes.clone());
    let repair = CountNoops::new(metered_repair, noops.clone());
    let workspace = <CountNoops<MinConflictsRepair<SelectorArm>> as constraint_solver_lns::Repair<
        P,
    >>::new_workspace(&repair);
    let proposer = LnsProposer::new(repair, workspace);
    let schedule = DestroySchedule::fixed(DestroySize::new(
        NonZeroUsize::new(destroy).expect("protocol destroy is nonzero"),
    ));
    let configuration = StudyRunConfiguration {
        search_seed,
        destroy_size: destroy,
        budget_iterations: budget,
    };
    let phase_work_budget = problem.phase_work_budget(budget, destroy);
    let started = Instant::now();
    let report = Engine::builder()
        .started(RunSequence::new().start_run(configuration))
        .problem(problem)
        .proposer(proposer)
        .observers(Observers::new(schedule, StudySink::default()))
        .initial(initial)
        .budget(IterationBudget::iterations(
            NonZeroU64::new(budget).expect("protocol budget is nonzero"),
        ))
        .phase_work_budget(phase_work_budget)
        .rng(DeterministicRng::new(search_seed).fork("search"))
        .stopping(stopping)
        .acceptance(acceptance)
        .build()
        .run_to_terminal();
    let wall_time_ns = started.elapsed().as_nanos();
    let sink = report.observers.recorder();
    RunMetrics {
        terminal: StudyTerminal::from(&report.cause),
        terminal_iteration: report.iterations,
        target_iteration: sink.target_iteration(),
        initial_score,
        best_score: report.best.score(),
        decided: sink.decided(),
        passes: sink.passes(),
        evaluations: sink.evaluations(),
        probes: probes.probes(),
        noops: noops.noops(),
        rng: report.rng,
        wall_time_ns,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "one row constructor mirrors the frozen wire schema"
)]
fn row<Q: Copy>(
    protocol: &StudyProtocol,
    fixture_id: &str,
    generator_id: &str,
    instance_seed: Option<u64>,
    start_seed: Option<u64>,
    inputs: FixtureInputs,
    search_seed: u64,
    arm_id: &str,
    ablation_id: Option<&str>,
    destroy_size: usize,
    budget_iterations: u64,
    acceptance_id: &str,
    metrics: RunMetrics<Q>,
    quality: impl Fn(&Q) -> Vec<u32>,
) -> RunRow {
    RunRow {
        schema_version: ROW_SCHEMA_VERSION,
        protocol: protocol.clone(),
        fixture_id: fixture_id.to_owned(),
        generator_id: generator_id.to_owned(),
        instance_seed,
        start_seed,
        inputs,
        search_seed,
        arm_id: arm_id.to_owned(),
        ablation_id: ablation_id.map(str::to_owned),
        destroy_size,
        budget_iterations,
        acceptance_id: acceptance_id.to_owned(),
        terminal: metrics.terminal,
        terminal_iteration: metrics.terminal_iteration,
        target_iteration: metrics.target_iteration,
        initial_violations: metrics.initial_score.violations().get(),
        initial_quality: quality(metrics.initial_score.quality()),
        best_violations: metrics.best_score.violations().get(),
        best_quality: quality(metrics.best_score.quality()),
        decided: metrics.decided,
        passes: metrics.passes,
        evaluations: metrics.evaluations,
        probes: metrics.probes,
        noops: metrics.noops,
        rng: metrics.rng,
        wall_time_ns: metrics.wall_time_ns,
    }
}

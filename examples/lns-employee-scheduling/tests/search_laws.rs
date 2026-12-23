// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Runtime trajectory and replay laws for the employee scheduler.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_example_lns_employee_scheduling::{
    ScheduleProblem, ScheduleProposer, Shift, phase_work_budget, schedule_problem,
    two_week_instance,
};
use constraint_solver_lns::{
    AcceptancePolicy, Advance, DeterministicRng, Engine, Evaluation as _, EvaluationContext,
    IterationBudget, IterationGrant, MinConflictsProblem as _, NoPolicy, Observers, Problem as _,
    RecordingRecorder, ReproducibleRng as _, RunSequence, StoppingRule,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TestConfiguration {
    seed: u64,
    budget: u64,
}

type TestEngine = Engine<
    TestConfiguration,
    ScheduleProblem,
    ScheduleProposer,
    NoPolicy,
    RecordingRecorder<TestConfiguration, ScheduleProblem>,
>;

fn engine(seed: u64, budget: u64, acceptance: AcceptancePolicy) -> TestEngine {
    let instance = two_week_instance();
    let problem = ScheduleProblem::new(instance);
    let root = DeterministicRng::new(seed);
    let mut init_rng = root.fork("initial-assignment");
    let initial = problem.random_assignment(&mut init_rng);
    let work = phase_work_budget(&problem, budget);
    Engine::builder()
        .started(RunSequence::new().start_run(TestConfiguration { seed, budget }))
        .problem(problem)
        .proposer(ScheduleProposer)
        .observers(Observers::new(NoPolicy, RecordingRecorder::default()))
        .initial(initial)
        .budget(IterationBudget::iterations(
            NonZeroU64::new(budget).expect("nonzero"),
        ))
        .phase_work_budget(work)
        .rng(root.fork("search"))
        .stopping(StoppingRule::none())
        .acceptance(acceptance)
        .build()
}

/// The law: every searched state respects every employee's declared
/// availability, across a whole quality-bearing run on the two-week
/// instance — no employee is ever assigned a shift they cannot work.
#[test]
fn searched_schedules_respect_availability() {
    let instance = two_week_instance();
    let report = engine(
        7,
        2_000,
        AcceptancePolicy::late_acceptance(NonZeroUsize::new(50).expect("nonzero")),
    )
    .run_to_terminal();

    for (employee, spec) in instance.employees.iter().enumerate() {
        for day in 0..instance.days {
            for state in [report.best.state(), report.current.state()] {
                let assigned = state[instance.slot(employee, day)];
                assert!(
                    assigned == Shift::Off || spec.can_work.contains(&assigned),
                    "{} cannot work {assigned:?}",
                    spec.name
                );
            }
        }
    }
}

/// The law: the counting probe agrees with the evaluation's derived
/// incidence for every variable of the real instance, on a live searched
/// state — the n-ary agreement law at scheduling arities (coverage
/// scopes of eight, windows of six).
#[test]
fn probe_and_evaluation_incidence_agree_on_the_real_instance() {
    let instance = two_week_instance();
    let problem = schedule_problem(&instance);
    let root = DeterministicRng::new(13);
    let mut init_rng = root.fork("initial-assignment");
    let state = problem.random_assignment(&mut init_rng);
    let (evaluation, _) = problem.evaluate_with_work(&state, EvaluationContext::RunSetup);
    assert!(
        !evaluation.conflicts().is_empty(),
        "a random schedule starts conflicted"
    );
    let mut scratch = Vec::new();
    let mut distinct = std::collections::BTreeSet::new();
    for employee in 0..instance.employees.len() {
        for day in 0..instance.days {
            let slot = instance.slot(employee, day);
            let variable =
                constraint_solver_lns::VariableId(u32::try_from(slot).expect("slots fit u32"));
            let probed = problem.conflicts_incident_to(&state, variable, &mut scratch);
            assert_eq!(
                probed,
                evaluation.conflicts().incidence(variable),
                "incidence for employee {employee} day {day}"
            );
            distinct.insert(probed);
        }
    }
    assert!(
        distinct.len() > 1,
        "the agreement is non-vacuous: incidence varies across variables"
    );
}

/// The law: grant-split driving replays the whole run bit for bit on the
/// real instance — the real-problem version of the synthetic law.
#[test]
fn grant_splits_replay_identically_on_the_real_instance() {
    let build = || {
        engine(
            21,
            600,
            AcceptancePolicy::late_acceptance(NonZeroUsize::new(20).expect("nonzero")),
        )
    };
    let whole = build().run_to_terminal();

    let mut engine = build();
    let split = loop {
        match engine.advance(IterationGrant::iterations(
            NonZeroU64::new(37).expect("nonzero"),
        )) {
            Advance::Terminal(report) => break report,
            Advance::Paused(paused) => engine = paused,
        }
    };

    assert_eq!(whole.recorder().events(), split.recorder().events());
    assert_eq!(whole.cause, split.cause);
    assert_eq!(whole.iterations, split.iterations);
    assert_eq!(whole.rng, split.rng);
}

/// The law: runs are deterministic per seed, and the determinism is not
/// vacuous — another seed diverges.
#[test]
fn runs_are_deterministic_per_seed_with_a_divergence_control() {
    let run = |seed: u64| {
        engine(seed, 300, AcceptancePolicy::greedy())
            .run_to_terminal()
            .recorder()
            .events()
            .to_vec()
    };
    assert_eq!(run(2), run(2));
    assert_ne!(run(2), run(3));
}

/// The law: the search actually schedules — a late-acceptance run on the
/// two-week instance reaches a feasible schedule within the walkthrough
/// budget (the exact behavior the runner narrates).
#[test]
fn late_acceptance_reaches_a_feasible_schedule() {
    let report = engine(
        0,
        4_000,
        AcceptancePolicy::late_acceptance(NonZeroUsize::new(50).expect("nonzero")),
    )
    .run_to_terminal();
    assert!(
        report.best.evaluation().conflicts().is_empty(),
        "the two-week instance schedules within the walkthrough budget \
         (best violations: {})",
        report.best.evaluation().score().violations().get()
    );
}

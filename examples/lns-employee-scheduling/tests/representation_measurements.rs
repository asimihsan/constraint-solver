// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Deterministic representation measurements for the full-width walkthrough.
//!
//! These count semantic atoms and records. They deliberately make no timing,
//! allocation-layout, or platform-dependent byte-size claim.

#![allow(
    clippy::expect_used,
    reason = "measurement fixtures use declared non-zero constants"
)]

use std::num::NonZeroU64;

use constraint_solver_example_lns_employee_scheduling::{
    ScheduleProblem, ScheduleProposer, Shift, phase_work_budget, two_week_instance,
};
use constraint_solver_lns::{
    AcceptancePolicy, DeterministicRng, Engine, IterationBudget, LifecycleEvent, NoPolicy,
    Observers, Problem as _, RecordingRecorder, ReproducibleRng as _, RunSequence,
    RunSetupEvaluation, StoppingRule,
};

fn atom_comparisons_until_difference(left: &[Shift], right: &[Shift]) -> (bool, usize) {
    if left.len() != right.len() {
        return (false, 0);
    }
    let mut comparisons = 0;
    for (left_atom, right_atom) in left.iter().zip(right) {
        comparisons += 1;
        if left_atom != right_atom {
            return (false, comparisons);
        }
    }
    (true, comparisons)
}

#[test]
fn worst_case_state_key_comparison_is_linear_in_readable_schedule_cells() {
    let instance = two_week_instance();
    let problem = ScheduleProblem::new(instance.clone());
    let cells = instance.employees.len()
        * usize::try_from(instance.days).expect("the walkthrough horizon fits usize");
    assert_eq!(cells, 112, "eight employees over fourteen days");
    let left = vec![Shift::Off; cells];
    let mut right = left.clone();
    right[cells - 1] = Shift::Early;

    let left_key = problem.state_key(&left);
    let right_key = problem.state_key(&right);
    let (equal, atom_comparisons) = atom_comparisons_until_difference(left_key, right_key);

    assert!(!equal);
    assert_eq!(left_key.len(), cells);
    assert_eq!(atom_comparisons, cells);
}

#[test]
fn sealed_menu_and_real_short_run_have_readable_linear_counts() {
    const ITERATIONS: u64 = 4;
    let instance = two_week_instance();
    let expected_actions = instance.employees.len()
        * usize::try_from(instance.days).expect("the walkthrough horizon fits usize");
    assert_eq!(expected_actions, 112, "one action per employee/day cell");
    let root = DeterministicRng::new(29);
    let problem = ScheduleProblem::new(instance);
    let mut initial_rng = root.fork("representation-initial");
    let initial = problem.random_assignment(&mut initial_rng);
    let setup = RunSetupEvaluation::evaluate(&problem, initial.clone());
    let sealed_menu = problem.legal_menu(setup.evaluated());

    assert_eq!(sealed_menu.len(), expected_actions);

    let work = phase_work_budget(&problem, ITERATIONS);
    let report = Engine::builder()
        .started(RunSequence::new().start_run("employee representation measurement"))
        .problem(problem)
        .proposer(ScheduleProposer)
        .observers(Observers::new(NoPolicy, RecordingRecorder::default()))
        .initial(initial)
        .budget(IterationBudget::iterations(
            NonZeroU64::new(ITERATIONS).expect("nonzero"),
        ))
        .phase_work_budget(work)
        .rng(root.fork("representation-search"))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal();

    let events = report.recorder().events();
    let starts = events
        .iter()
        .filter(|event| matches!(event, LifecycleEvent::Start(_)))
        .count();
    let transactions = events
        .iter()
        .filter(|event| matches!(event, LifecycleEvent::Transaction(_)))
        .count();
    let terminals = events
        .iter()
        .filter(|event| matches!(event, LifecycleEvent::Terminal(_)))
        .count();

    assert_eq!(starts, 1);
    assert_eq!(u64::try_from(transactions), Ok(ITERATIONS));
    assert_eq!(terminals, 1);
    assert_eq!(events.len(), starts + transactions + terminals);
    assert_eq!(events.len(), 6, "start + four transactions + terminal");
}

#[test]
fn phase_work_budget_has_seven_named_logical_slots() {
    const ITERATIONS: u64 = 3;
    let problem = ScheduleProblem::new(two_week_instance());
    let remaining = phase_work_budget(&problem, ITERATIONS).remaining();
    let starts_match = [
        remaining.selection().starts == ITERATIONS,
        remaining.realization().starts == ITERATIONS,
        remaining.repair_construction().starts == ITERATIONS,
        remaining.backend().starts == ITERATIONS,
        remaining.materialization().starts == ITERATIONS,
        remaining.evaluation().starts == ITERATIONS,
        remaining.validation().starts == ITERATIONS,
    ];

    assert_eq!(starts_match.len(), 7);
    assert!(starts_match.into_iter().all(|matches| matches));
}

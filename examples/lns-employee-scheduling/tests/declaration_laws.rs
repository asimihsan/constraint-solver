// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exhaustive laws for the scheduling declaration and its independent oracle.
//!
//! The tiny instance is exhaustively enumerable: an independent
//! brute-force checker reimplements the coverage, succession, and
//! window rules directly from the instance (never through the declared
//! problem) and must agree with the declared evaluation on every one of
//! the 729 total assignments — violations and quality both.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

use constraint_solver_example_lns_employee_scheduling::{
    Instance, ScheduleQuality, Shift, WORKING_SHIFTS, quality, schedule_problem, tiny_instance,
    two_week_instance,
};
use constraint_solver_lns::{
    Evaluation as _, EvaluationContext, Problem as _, RelatedVariables as _,
};

/// The independent checker's quality half: both terms recomputed
/// directly from the instance's rules, sharing no code with
/// [`quality`] (which the declared objective itself calls) — the
/// agreement below therefore validates the formula, not the plumbing
/// alone.
fn brute_force_quality(instance: &Instance, state: &[Shift]) -> ScheduleQuality {
    let mut worst = 0_u32;
    for day in 0..instance.days {
        for (index, shift) in WORKING_SHIFTS.iter().enumerate() {
            let mut staffed = 0_u32;
            for employee in 0..instance.employees.len() {
                if state[instance.slot(employee, day)] == *shift {
                    staffed += 1;
                }
            }
            let minimum = instance.coverage_minimums[index];
            if staffed > minimum && staffed - minimum > worst {
                worst = staffed - minimum;
            }
        }
    }
    let mut unhonored = 0_u32;
    for (employee, spec) in instance.employees.iter().enumerate() {
        for (day, wanted) in &spec.requests {
            if state[instance.slot(employee, *day)] != *wanted {
                unhonored += 1;
            }
        }
    }
    ScheduleQuality {
        worst_overshoot: worst,
        preference_violations: unhonored,
    }
}

/// The independent checker: violation count computed directly from the
/// instance's rules, never through the declared problem.
fn brute_force_violations(instance: &Instance, state: &[Shift]) -> u32 {
    let mut violations = 0_u32;
    // Coverage minimums per (day, working shift).
    for day in 0..instance.days {
        for (index, shift) in WORKING_SHIFTS.iter().enumerate() {
            let staffed = (0..instance.employees.len())
                .filter(|employee| state[instance.slot(*employee, day)] == *shift)
                .count();
            let staffed_count = u32::try_from(staffed).expect("staff counts fit u32");
            if staffed_count < instance.coverage_minimums[index] {
                violations += 1;
            }
        }
    }
    // Forbidden successions per employee per day boundary.
    for employee in 0..instance.employees.len() {
        for day in 1..instance.days {
            let yesterday = state[instance.slot(employee, day - 1)];
            let today = state[instance.slot(employee, day)];
            if instance
                .forbidden_successions
                .iter()
                .any(|(first, second)| *first == yesterday && *second == today)
            {
                violations += 1;
            }
        }
    }
    // Consecutive-workday windows.
    let window = instance.max_consecutive_workdays + 1;
    for employee in 0..instance.employees.len() {
        for start in 0..instance.days.saturating_sub(window - 1) {
            let all_working = (start..start + window)
                .all(|day| state[instance.slot(employee, day)] != Shift::Off);
            if all_working {
                violations += 1;
            }
        }
    }
    violations
}

/// Every total assignment of the tiny instance, in lexicographic order
/// over each variable's declared domain.
fn all_tiny_states(instance: &Instance) -> Vec<Vec<Shift>> {
    let domains: Vec<Vec<Shift>> = instance
        .employees
        .iter()
        .flat_map(|employee| {
            let mut domain = vec![Shift::Off];
            domain.extend(employee.can_work.iter().copied());
            std::iter::repeat_n(domain, usize::try_from(instance.days).expect("small"))
        })
        .collect();
    let mut states = vec![Vec::new()];
    for domain in domains {
        let mut next = Vec::new();
        for state in &states {
            for value in &domain {
                let mut grown = state.clone();
                grown.push(*value);
                next.push(grown);
            }
        }
        states = next;
    }
    states
}

/// The law: on every one of the tiny instance's 729 total assignments,
/// the declared evaluation agrees with the independent brute-force
/// checker — violation count and both quality terms — and every
/// constraint family is live in the enumeration, the window class
/// pinned against ground truth on a hand-checked state.
#[test]
fn the_declaration_agrees_with_the_brute_force_oracle_everywhere() {
    let instance = tiny_instance();
    let problem = schedule_problem(&instance);

    // The declared domains are the instance's availability rule — pinned
    // directly so the enumeration below cannot silently mirror a wrong
    // domain construction.
    for (employee, spec) in instance.employees.iter().enumerate() {
        let mut expected = vec![Shift::Off];
        expected.extend(spec.can_work.iter().copied());
        for day in 0..instance.days {
            let variable = constraint_solver_lns::VariableId(
                u32::try_from(instance.slot(employee, day)).expect("slots fit u32"),
            );
            assert_eq!(problem.domain(variable), expected.as_slice());
        }
    }

    // The window family, pinned on a hand-checked state: Ada working all
    // three days violates exactly the one consecutive-workday window and
    // nothing else (Early is covered every day, no forbidden succession).
    let all_working = vec![
        Shift::Early,
        Shift::Early,
        Shift::Early,
        Shift::Off,
        Shift::Off,
        Shift::Off,
    ];
    assert_eq!(brute_force_violations(&instance, &all_working), 1);
    assert_eq!(
        problem
            .evaluate_with_work(&all_working, EvaluationContext::RunSetup)
            .0
            .score()
            .violations()
            .get(),
        1,
        "the declaration agrees on the window-only violation"
    );

    let states = all_tiny_states(&instance);
    assert_eq!(states.len(), 729, "3^6 total assignments");

    let mut feasible = 0_u32;
    for state in states {
        let evaluation = problem
            .evaluate_with_work(&state, EvaluationContext::RunSetup)
            .0;
        assert_eq!(
            evaluation.score().violations().get(),
            brute_force_violations(&instance, &state),
            "violations must agree on {state:?}"
        );
        assert_eq!(
            *evaluation.score().quality(),
            brute_force_quality(&instance, &state),
            "quality must agree with the independent recount on {state:?}"
        );
        assert_eq!(
            quality(&instance, &state),
            brute_force_quality(&instance, &state),
            "the shared quality authority agrees with the recount on {state:?}"
        );
        if evaluation.conflicts().is_empty() {
            feasible += 1;
        }
    }
    // Non-vacuity: the instance has feasible states, and not only
    // feasible states.
    assert!(feasible > 0, "the tiny instance is satisfiable");
    assert!(feasible < 729, "the tiny instance is constrained");
}

/// The static relation stream preserves each constraint occurrence, its
/// declaration order, and its arity. Ada's day-one variable participates in
/// three arity-eight coverage constraints, two binary succession constraints,
/// and two arity-six windows; the coverage and window constraints therefore
/// deliberately repeat the same neighbours.
#[test]
fn two_week_relationships_preserve_mixed_arity_and_multiplicity() {
    let instance = two_week_instance();
    let problem = schedule_problem(&instance);
    let days = usize::try_from(instance.days).expect("the fixture fits usize");
    let variable = constraint_solver_lns::VariableId(1);
    let mut actual = Vec::new();
    problem.related(variable, &mut actual);

    let mut expected = Vec::new();
    // Coverage is declared day-major, with Early/Late/Night in this order.
    for _constraint in 0_usize..3 {
        for employee in 1..instance.employees.len() {
            let slot = employee * days + 1;
            expected.push((
                constraint_solver_lns::VariableId(
                    u32::try_from(slot).expect("the fixture slots fit u32"),
                ),
                8,
            ));
        }
    }
    // Ada's day-one succession constraints are declared before all windows.
    expected.push((constraint_solver_lns::VariableId(0), 2));
    expected.push((constraint_solver_lns::VariableId(2), 2));
    // Day-one occurs in the first two six-day windows.
    for day in 0_usize..6 {
        if day != 1 {
            expected.push((
                constraint_solver_lns::VariableId(
                    u32::try_from(day).expect("the fixture slots fit u32"),
                ),
                6,
            ));
        }
    }
    for day in 1_usize..7 {
        if day != 1 {
            expected.push((
                constraint_solver_lns::VariableId(
                    u32::try_from(day).expect("the fixture slots fit u32"),
                ),
                6,
            ));
        }
    }

    assert_eq!(actual.len(), 33);
    assert_eq!(actual, expected);
    assert_eq!(actual.iter().filter(|(_, arity)| *arity == 8).count(), 21);
    assert_eq!(
        actual
            .iter()
            .filter(|(neighbour, arity)| {
                *neighbour == constraint_solver_lns::VariableId(15) && *arity == 8
            })
            .count(),
        3,
        "the same employee-day pair occurs once per coverage constraint"
    );
}

/// The law: the declared quality orders schedules with feasibility
/// strictly dominant, both ways, on live scheduling values.
///
/// Rejection geometry: the fully-rested schedule beats the staffed one
/// on the subordinate term (its only quality deficit, one preference
/// unit, disappears) at the cost of one coverage violation — a weighted
/// sum weighting preferences above coverage would prefer it; the
/// lexicographic order never does, at any weights.
///
/// State layout is employee-major:
/// `[ada.d0, ada.d1, ada.d2, bert.d0, bert.d1, bert.d2]`.
#[test]
fn feasibility_dominates_schedule_quality_both_ways() {
    let instance = tiny_instance();
    let problem = schedule_problem(&instance);
    // Ada covers Early on days 0-1 and rests day 2 (window respected);
    // Bert covers day 2 — but wanted it Off: feasible, overshoot 0, one
    // preference violation.
    let staffed = vec![
        Shift::Early,
        Shift::Early,
        Shift::Off,
        Shift::Off,
        Shift::Off,
        Shift::Early,
    ];
    // Both requests honored and nobody works day 2 at all — quality
    // {0, 0}, strictly better — but Early is uncovered on day 2: one
    // violation.
    let rested = vec![
        Shift::Early,
        Shift::Early,
        Shift::Off,
        Shift::Off,
        Shift::Off,
        Shift::Off,
    ];
    let staffed_score = problem
        .evaluate_with_work(&staffed, EvaluationContext::RunSetup)
        .0
        .score();
    let rested_score = problem
        .evaluate_with_work(&rested, EvaluationContext::RunSetup)
        .0
        .score();
    assert_eq!(staffed_score.violations().get(), 0);
    assert_eq!(
        *staffed_score.quality(),
        ScheduleQuality {
            worst_overshoot: 0,
            preference_violations: 1
        }
    );
    assert_eq!(rested_score.violations().get(), 1);
    assert_eq!(
        *rested_score.quality(),
        ScheduleQuality {
            worst_overshoot: 0,
            preference_violations: 0
        }
    );
    assert!(
        staffed_score < rested_score,
        "feasibility dominates a strictly better quality"
    );

    // The other way: among equally feasible schedules the quality is
    // live — on the DOMINANT quality term this time. Bert also works
    // days 0 and 2 (resting day 1 keeps his window legal): day 0's
    // Early staffing doubles, so the worst overshoot rises to one while
    // the preference picture matches the staffed schedule exactly.
    let worse_quality = vec![
        Shift::Early,
        Shift::Early,
        Shift::Off,
        Shift::Early,
        Shift::Off,
        Shift::Early,
    ];
    let worse_score = problem
        .evaluate_with_work(&worse_quality, EvaluationContext::RunSetup)
        .0
        .score();
    assert_eq!(worse_score.violations().get(), 0);
    assert_eq!(
        *worse_score.quality(),
        ScheduleQuality {
            worst_overshoot: 1,
            preference_violations: 1
        }
    );
    assert!(
        staffed_score < worse_score,
        "among feasible schedules the declared quality is live"
    );
}

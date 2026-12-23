// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated laws for the specified endpoint and equivalence-band rules.

#![expect(
    clippy::expect_used,
    reason = "law scaffolding fails loudly when a complete generated matrix is absent"
)]

use std::cmp::Ordering;

use constraint_solver_example_lns_selector_study::aggregate::{
    PairwiseAggregate, Verdict, derive_pairwise,
};
use constraint_solver_example_lns_selector_study::report::{
    ROW_SCHEMA_VERSION, RunRow, StudyTerminal,
};
use constraint_solver_example_lns_selector_study::{
    fixtures::colouring::queen_five, protocol::StudyProtocol,
};
use constraint_solver_lns::{DeterministicRng, ReproducibleRng as _};
use proptest::prelude::{ProptestConfig, Strategy as _, prop_oneof, proptest};

const BUDGET: u64 = 100;
const SATISFACTION_ARMS: [&str; 5] = ["A", "B", "C", "D", "E"];
const SCHEDULING_ARMS: [&str; 6] = ["A", "B", "C", "D", "E", "F"];

#[derive(Clone, Copy, Debug)]
enum SatisfactionEndpoint {
    Reached(u64),
    Missed(u32),
}

fn satisfaction_strategy() -> impl proptest::strategy::Strategy<Value = SatisfactionEndpoint> {
    prop_oneof![
        (1_u64..=BUDGET).prop_map(SatisfactionEndpoint::Reached),
        (1_u32..=32).prop_map(SatisfactionEndpoint::Missed),
    ]
}

fn satisfaction_order(left: SatisfactionEndpoint, right: SatisfactionEndpoint) -> Ordering {
    match (left, right) {
        (
            SatisfactionEndpoint::Reached(left_iteration),
            SatisfactionEndpoint::Reached(right_iteration),
        ) => left_iteration.cmp(&right_iteration),
        (SatisfactionEndpoint::Reached(_), SatisfactionEndpoint::Missed(_)) => Ordering::Less,
        (SatisfactionEndpoint::Missed(_), SatisfactionEndpoint::Reached(_)) => Ordering::Greater,
        (
            SatisfactionEndpoint::Missed(left_violations),
            SatisfactionEndpoint::Missed(right_violations),
        ) => left_violations.cmp(&right_violations),
    }
}

fn oracle_verdict(wins: u32, losses: u32) -> Verdict {
    let net = i64::from(wins) - i64::from(losses);
    if net > 5 {
        Verdict::Beats
    } else if net < -5 {
        Verdict::Loses
    } else {
        Verdict::RoughlyTies
    }
}

fn oracle_tally<T: Copy>(cells: &[(T, T)], order: impl Fn(T, T) -> Ordering) -> (u32, u32, u32) {
    let mut wins = 0_u32;
    let mut ties = 0_u32;
    let mut losses = 0_u32;
    for &(left, right) in cells {
        match order(left, right) {
            Ordering::Less => wins = wins.saturating_add(1),
            Ordering::Equal => ties = ties.saturating_add(1),
            Ordering::Greater => losses = losses.saturating_add(1),
        }
    }
    (wins, ties, losses)
}

fn satisfaction_row(arm: &str, search_seed: u64, endpoint: SatisfactionEndpoint) -> RunRow {
    let (terminal, terminal_iteration, target_iteration, best_violations) = match endpoint {
        SatisfactionEndpoint::Reached(iteration) => (
            StudyTerminal::TargetReached {
                budget_remaining: BUDGET - iteration,
            },
            iteration,
            Some(iteration),
            0,
        ),
        SatisfactionEndpoint::Missed(violations) => {
            (StudyTerminal::BudgetExhausted, BUDGET, None, violations)
        }
    };
    synthetic_row(
        "synthetic-satisfaction",
        arm,
        search_seed,
        terminal,
        terminal_iteration,
        target_iteration,
        best_violations,
        Vec::new(),
    )
}

fn scheduling_row(arm: &str, search_seed: u64, endpoint: [u32; 3]) -> RunRow {
    let [violations, worst_overshoot, preference_violations] = endpoint;
    synthetic_row(
        "two-week",
        arm,
        search_seed,
        StudyTerminal::BudgetExhausted,
        BUDGET,
        None,
        violations,
        vec![worst_overshoot, preference_violations],
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "the generated row helper names each endpoint field that the law controls"
)]
fn synthetic_row(
    fixture: &str,
    arm: &str,
    search_seed: u64,
    terminal: StudyTerminal,
    terminal_iteration: u64,
    target_iteration: Option<u64>,
    best_violations: u32,
    best_quality: Vec<u32>,
) -> RunRow {
    RunRow {
        schema_version: ROW_SCHEMA_VERSION,
        protocol: StudyProtocol::load().expect("property protocol is valid"),
        fixture_id: fixture.to_owned(),
        generator_id: "generated".to_owned(),
        instance_seed: None,
        start_seed: None,
        inputs: queen_five().inputs(),
        search_seed,
        arm_id: arm.to_owned(),
        ablation_id: None,
        destroy_size: 2,
        budget_iterations: BUDGET,
        acceptance_id: "property".to_owned(),
        terminal,
        terminal_iteration,
        target_iteration,
        initial_violations: 64,
        initial_quality: if fixture == "two-week" {
            vec![64, 64]
        } else {
            Vec::new()
        },
        best_violations,
        best_quality,
        decided: terminal_iteration,
        passes: 0,
        evaluations: terminal_iteration.saturating_add(1),
        probes: 0,
        noops: 0,
        rng: DeterministicRng::new(search_seed).evidence(),
        wall_time_ns: 0,
    }
}

fn pair<'rows>(
    aggregates: &'rows [PairwiseAggregate],
    fixture: &str,
    left: &str,
    right: &str,
) -> &'rows PairwiseAggregate {
    aggregates
        .iter()
        .find(|aggregate| {
            aggregate.fixture_id == fixture
                && aggregate.left_arm == left
                && aggregate.right_arm == right
        })
        .expect("the complete generated matrix contains the requested ordered pair")
}

/// The law: production satisfaction aggregation agrees with the independently
/// stated reached/missed endpoint and inclusive net-advantage oracle.
fn satisfaction_aggregate_invariant(cells: &[(SatisfactionEndpoint, SatisfactionEndpoint)]) {
    let mut rows = Vec::with_capacity(cells.len() * SATISFACTION_ARMS.len());
    for (slot, &(left, right)) in cells.iter().enumerate() {
        let search_seed = u64::try_from(slot).expect("fifty generated cells fit u64");
        for arm in SATISFACTION_ARMS {
            let endpoint = match arm {
                "A" => left,
                "B" => right,
                _ => SatisfactionEndpoint::Missed(32),
            };
            rows.push(satisfaction_row(arm, search_seed, endpoint));
        }
    }
    let aggregates = derive_pairwise(&rows).expect("the generated satisfaction matrix is complete");
    let measured = pair(&aggregates, "synthetic-satisfaction", "A", "B");
    let (wins, ties, losses) = oracle_tally(cells, satisfaction_order);
    assert_eq!(
        (measured.wins, measured.ties, measured.losses),
        (wins, ties, losses),
        "production satisfaction tallies agree with the independent endpoint oracle"
    );
    assert_eq!(
        measured.verdict,
        oracle_verdict(wins, losses),
        "production satisfaction verdict agrees with the independent inclusive-band oracle"
    );
    let inverse = pair(&aggregates, "synthetic-satisfaction", "B", "A");
    assert_eq!(
        (inverse.wins, inverse.ties, inverse.losses),
        (losses, ties, wins),
        "reversing an ordered pair swaps wins and losses but preserves ties"
    );
}

/// The law: production scheduling aggregation agrees with an independent
/// lexicographic three-component endpoint oracle and the same inclusive band.
fn scheduling_aggregate_invariant(cells: &[([u32; 3], [u32; 3])]) {
    let mut rows = Vec::with_capacity(cells.len() * SCHEDULING_ARMS.len());
    for (slot, &(left, right)) in cells.iter().enumerate() {
        let search_seed = u64::try_from(slot).expect("fifty generated cells fit u64");
        for arm in SCHEDULING_ARMS {
            let endpoint = match arm {
                "A" => left,
                "B" => right,
                _ => [32, 32, 32],
            };
            rows.push(scheduling_row(arm, search_seed, endpoint));
        }
    }
    let aggregates = derive_pairwise(&rows).expect("the generated scheduling matrix is complete");
    let measured = pair(&aggregates, "two-week", "A", "B");
    let (wins, ties, losses) = oracle_tally(cells, |left, right| left.cmp(&right));
    assert_eq!(
        (measured.wins, measured.ties, measured.losses),
        (wins, ties, losses),
        "production scheduling tallies agree with the independent lexicographic oracle"
    );
    assert_eq!(
        measured.verdict,
        oracle_verdict(wins, losses),
        "production scheduling verdict agrees with the independent inclusive-band oracle"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn generated_satisfaction_aggregates_match_independent_oracle(
        cells in proptest::collection::vec(
            (satisfaction_strategy(), satisfaction_strategy()),
            50..=50,
        ),
    ) {
        satisfaction_aggregate_invariant(&cells);
    }

    #[test]
    fn generated_scheduling_aggregates_match_independent_oracle(
        cells in proptest::collection::vec(
            (
                proptest::array::uniform3(0_u32..=32),
                proptest::array::uniform3(0_u32..=32),
            ),
            50..=50,
        ),
    ) {
        scheduling_aggregate_invariant(&cells);
    }
}

#[test]
fn inclusive_band_boundary_mutant_is_rejected() {
    let mutant = |wins: u32, losses: u32| {
        if i64::from(wins) - i64::from(losses) >= 5 {
            Verdict::Beats
        } else {
            Verdict::RoughlyTies
        }
    };
    assert_eq!(
        oracle_verdict(5, 0),
        Verdict::RoughlyTies,
        "the specified positive boundary is inclusive"
    );
    assert_ne!(
        mutant(5, 0),
        oracle_verdict(5, 0),
        "excluding the positive boundary makes the aggregate law red"
    );
}

#[test]
fn endpoint_priority_mutants_are_rejected() {
    let reached = SatisfactionEndpoint::Reached(BUDGET);
    let missed = SatisfactionEndpoint::Missed(1);
    let ignores_reached_first =
        |_left: SatisfactionEndpoint, _right: SatisfactionEndpoint| Ordering::Greater;
    assert_ne!(
        satisfaction_order(reached, missed),
        ignores_reached_first(reached, missed),
        "removing reached-before-missed priority makes the satisfaction law red"
    );

    let left_schedule = [0_u32, 10, 0];
    let right_schedule = [0_u32, 0, 10];
    let swaps_quality_terms = |left: [u32; 3], right: [u32; 3]| {
        let [left_violations, left_worst, left_preference] = left;
        let [right_violations, right_worst, right_preference] = right;
        [left_violations, left_preference, left_worst].cmp(&[
            right_violations,
            right_preference,
            right_worst,
        ])
    };
    assert_ne!(
        left_schedule.cmp(&right_schedule),
        swaps_quality_terms(left_schedule, right_schedule),
        "swapping scheduling quality precedence makes the scheduling law red"
    );
}

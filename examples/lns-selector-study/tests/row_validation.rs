// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Negative controls for the study row validation boundary.

#![expect(
    clippy::expect_used,
    reason = "row fixtures must fail loudly if the checked-in protocol is invalid"
)]

use constraint_solver_example_lns_selector_study::report::{
    ROW_SCHEMA_VERSION, RowError, RunRow, StudyTerminal, validate_row,
};
use constraint_solver_example_lns_selector_study::{
    fixtures::colouring::queen_five, protocol::StudyProtocol,
};
use constraint_solver_lns::{DeterministicRng, ReproducibleRng as _};

fn budget_row(target_iteration: Option<u64>) -> RunRow {
    RunRow {
        schema_version: ROW_SCHEMA_VERSION,
        protocol: StudyProtocol::load().expect("test protocol is valid"),
        fixture_id: "schedule".to_owned(),
        generator_id: "fixture".to_owned(),
        instance_seed: None,
        start_seed: Some(1),
        inputs: queen_five().inputs(),
        search_seed: 0,
        arm_id: "arm".to_owned(),
        ablation_id: None,
        destroy_size: 1,
        budget_iterations: 10,
        acceptance_id: "fixed-budget".to_owned(),
        terminal: StudyTerminal::BudgetExhausted,
        terminal_iteration: 10,
        target_iteration,
        initial_violations: 1,
        initial_quality: vec![0],
        best_violations: 0,
        best_quality: vec![0],
        decided: 10,
        passes: 0,
        evaluations: 11,
        probes: 10,
        noops: 0,
        rng: DeterministicRng::new(0).evidence(),
        wall_time_ns: 0,
    }
}

#[test]
fn fixed_budget_run_can_retain_an_earlier_target_iteration() {
    assert_eq!(
        validate_row(&budget_row(Some(4))),
        Ok(()),
        "a fixed-budget run may record feasibility and continue to its budget"
    );
}

#[test]
fn target_after_terminal_is_rejected() {
    assert_eq!(
        validate_row(&budget_row(Some(11))),
        Err(RowError::InvalidTargetEvidence),
        "target evidence cannot point beyond the charged terminal"
    );
}

#[test]
fn partially_consumed_budget_cannot_claim_exhaustion() {
    let mut row = budget_row(None);
    row.terminal_iteration = 9;
    row.decided = 9;
    row.evaluations = 10;
    assert_eq!(
        validate_row(&row),
        Err(RowError::BudgetTerminalArithmetic {
            terminal_iteration: 9,
            budget_iterations: 10,
        }),
        "budget exhaustion means that the entire declared budget was charged"
    );
}

#[test]
fn early_terminal_must_reconstruct_used_and_remaining_budget() {
    let mut row = budget_row(Some(4));
    row.terminal = StudyTerminal::TargetReached {
        budget_remaining: 5,
    };
    row.terminal_iteration = 4;
    row.decided = 4;
    row.evaluations = 5;
    assert_eq!(
        validate_row(&row),
        Err(RowError::RemainingBudgetArithmetic {
            terminal_iteration: 4,
            budget_remaining: 5,
            budget_iterations: 10,
        }),
        "an early terminal must preserve exactly the unspent budget"
    );
}

#[test]
fn saturating_lifecycle_counts_cannot_hide_overflow() {
    let mut row = budget_row(None);
    row.budget_iterations = u64::MAX;
    row.terminal_iteration = u64::MAX;
    row.decided = u64::MAX;
    row.passes = 1;
    row.evaluations = u64::MAX;
    assert_eq!(
        validate_row(&row),
        Err(RowError::IterationArithmetic {
            terminal_iteration: u64::MAX,
            decided: u64::MAX,
            passes: 1,
        }),
        "checked arithmetic rejects a saturated lifecycle identity"
    );
}

// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exhaustive difficulty-reason classification tests.

use constraint_solver_core::{
    DifficultyAdjustmentPriority, DifficultyAdjustmentReason, DifficultyDirection,
};

#[test]
fn every_difficulty_reason_has_an_explicit_priority_and_direction() {
    let cases = [
        (
            DifficultyAdjustmentReason::Infeasible,
            DifficultyAdjustmentPriority::Increase,
            DifficultyDirection::Increase,
        ),
        (
            DifficultyAdjustmentReason::Stale,
            DifficultyAdjustmentPriority::Increase,
            DifficultyDirection::Increase,
        ),
        (
            DifficultyAdjustmentReason::Rejected,
            DifficultyAdjustmentPriority::Increase,
            DifficultyDirection::Increase,
        ),
        (
            DifficultyAdjustmentReason::Stagnant,
            DifficultyAdjustmentPriority::Increase,
            DifficultyDirection::Increase,
        ),
        (
            DifficultyAdjustmentReason::TooSmall,
            DifficultyAdjustmentPriority::Increase,
            DifficultyDirection::Increase,
        ),
        (
            DifficultyAdjustmentReason::TooEasy,
            DifficultyAdjustmentPriority::Increase,
            DifficultyDirection::Increase,
        ),
        (
            DifficultyAdjustmentReason::TooSlow,
            DifficultyAdjustmentPriority::ImmediateDecrease,
            DifficultyDirection::Decrease,
        ),
        (
            DifficultyAdjustmentReason::TooDestructive,
            DifficultyAdjustmentPriority::ImmediateDecrease,
            DifficultyDirection::Decrease,
        ),
        (
            DifficultyAdjustmentReason::BudgetConstrained,
            DifficultyAdjustmentPriority::BudgetDecrease,
            DifficultyDirection::Decrease,
        ),
        (
            DifficultyAdjustmentReason::SolvedRateTooLow,
            DifficultyAdjustmentPriority::BudgetDecrease,
            DifficultyDirection::Decrease,
        ),
        (
            DifficultyAdjustmentReason::SolvedRateTooHigh,
            DifficultyAdjustmentPriority::Increase,
            DifficultyDirection::Increase,
        ),
    ];

    for (reason, priority, direction) in cases {
        assert_eq!(
            reason.priority(),
            priority,
            "{reason:?} priority classification drifted"
        );
        assert_eq!(
            reason.priority().direction(),
            direction,
            "{reason:?} direction classification drifted"
        );
    }
}

#[test]
fn difficulty_reason_priority_resolves_conflicts_explicitly() {
    assert_eq!(
        DifficultyAdjustmentReason::direction_for(&[
            DifficultyAdjustmentReason::TooSlow,
            DifficultyAdjustmentReason::Stagnant,
        ]),
        DifficultyDirection::Decrease,
        "runtime pressure outranks growth"
    );
    assert_eq!(
        DifficultyAdjustmentReason::direction_for(&[
            DifficultyAdjustmentReason::BudgetConstrained,
            DifficultyAdjustmentReason::Stagnant,
        ]),
        DifficultyDirection::Increase,
        "growth outranks aggregate budget pressure"
    );
}

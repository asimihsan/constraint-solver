// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exhaustive terminal-status projection tests.

use std::num::NonZeroUsize;

use constraint_solver_model::CandidateSelectionStatus;

use super::status::terminal_status;
use crate::engine::{BudgetStop, SearchFailure, SearchTerminal};

/// One arbitrary budget stop. Which limit stopped the run does not change any
/// cardinality projection, so the tests below need only one.
fn budget_exhausted() -> SearchTerminal {
    SearchTerminal::BudgetExhausted(BudgetStop::SearchCycles(
        constraint_solver_model::ExhaustedSearchCycleLimit::Total(std::num::NonZeroU64::MIN),
    ))
}

#[test]
fn every_valid_terminal_cardinality_maps_exhaustively() {
    let terminals = [
        SearchTerminal::Exhausted,
        SearchTerminal::GoalSatisfied,
        SearchTerminal::MoreSolutionsExist,
        budget_exhausted(),
        SearchTerminal::Failed(SearchFailure::CounterOverflow(
            constraint_solver_model::CandidateSelectionSearchWorkError {
                counter: constraint_solver_model::CandidateSelectionSearchWorkCounter::Decisions,
                current: u64::MAX,
                increment: 1,
            },
        )),
    ];
    for terminal in terminals {
        for requested in 1..=3 {
            for retained in 0..=4 {
                let valid = match terminal {
                    SearchTerminal::GoalSatisfied => requested == 1 && retained == 1,
                    SearchTerminal::MoreSolutionsExist => requested > 1 && retained == requested,
                    SearchTerminal::Exhausted | SearchTerminal::BudgetExhausted(_) => {
                        retained <= requested && (requested > 1 || retained <= 1)
                    }
                    SearchTerminal::Failed(_) => retained == 0,
                };
                assert_eq!(
                    terminal_status(
                        &terminal,
                        retained,
                        NonZeroUsize::new(requested).expect("non-zero request"),
                    )
                    .is_ok(),
                    valid,
                    "terminal={terminal:?}, requested={requested}, retained={retained}",
                );
            }
        }
    }
    assert_eq!(
        terminal_status(&SearchTerminal::Exhausted, 0, NonZeroUsize::MIN)
            .map(super::status::SearchReportStatus::public),
        Ok(CandidateSelectionStatus::Infeasible)
    );
    assert_eq!(
        terminal_status(&budget_exhausted(), 1, NonZeroUsize::new(2).expect("two"),)
            .map(super::status::SearchReportStatus::public),
        Ok(CandidateSelectionStatus::Feasible)
    );
}

#[test]
fn every_invalid_terminal_cardinality_has_typed_operands() {
    let invalid = [
        (
            SearchTerminal::GoalSatisfied,
            1,
            2,
            constraint_solver_model::CandidateSelectionOutcomeProjectionCause::GoalRequest {
                requested: 2,
            },
        ),
        (
            SearchTerminal::GoalSatisfied,
            0,
            1,
            constraint_solver_model::CandidateSelectionOutcomeProjectionCause::GoalCardinality {
                retained: 0,
            },
        ),
        (
            SearchTerminal::MoreSolutionsExist,
            1,
            1,
            constraint_solver_model::CandidateSelectionOutcomeProjectionCause::MoreSolutionsRequest {
                requested: 1,
            },
        ),
        (
            SearchTerminal::MoreSolutionsExist,
            1,
            2,
            constraint_solver_model::CandidateSelectionOutcomeProjectionCause::MoreSolutionsCardinality {
                requested: 2,
                retained: 1,
            },
        ),
        (
            SearchTerminal::Exhausted,
            2,
            1,
            constraint_solver_model::CandidateSelectionOutcomeProjectionCause::SingleRetainedBeyondOne {
                retained: 2,
            },
        ),
        (
            budget_exhausted(),
            2,
            1,
            constraint_solver_model::CandidateSelectionOutcomeProjectionCause::SingleRetainedBeyondOne {
                retained: 2,
            },
        ),
        (
            budget_exhausted(),
            3,
            2,
            constraint_solver_model::CandidateSelectionOutcomeProjectionCause::RetainedBeyondRequest {
                requested: 2,
                retained: 3,
            },
        ),
        (
            SearchTerminal::Failed(SearchFailure::InvariantViolation(
                crate::engine::SearchInvariant::MissingSingleton { item: usize::MAX },
            )),
            1,
            2,
            constraint_solver_model::CandidateSelectionOutcomeProjectionCause::FailedRetained {
                retained: 1,
            },
        ),
    ];
    for (terminal, retained, requested, expected) in invalid {
        assert_eq!(
            terminal_status(
                &terminal,
                retained,
                NonZeroUsize::new(requested).expect("non-zero request"),
            ),
            Err(expected)
        );
    }
}

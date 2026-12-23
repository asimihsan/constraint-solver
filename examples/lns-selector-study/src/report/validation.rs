// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Structural validation for retained selector-study rows.

use std::collections::BTreeSet;

use super::{ROW_SCHEMA_VERSION, RowError, RunRow, StudyTerminal};

/// Checks lifecycle arithmetic and the study's forbidden terminal shapes.
pub fn validate_row(row: &RunRow) -> Result<(), RowError> {
    if row.schema_version != ROW_SCHEMA_VERSION {
        return Err(RowError::UnsupportedSchemaVersion {
            actual: row.schema_version,
        });
    }
    if row.decided.checked_add(row.passes) != Some(row.terminal_iteration) {
        return Err(RowError::IterationArithmetic {
            terminal_iteration: row.terminal_iteration,
            decided: row.decided,
            passes: row.passes,
        });
    }
    if row.decided.checked_add(1) != Some(row.evaluations) {
        return Err(RowError::EvaluationArithmetic {
            evaluations: row.evaluations,
            decided: row.decided,
        });
    }
    if row.noops > row.decided {
        return Err(RowError::NoopsExceedDecided {
            noops: row.noops,
            decided: row.decided,
        });
    }
    match row.terminal {
        StudyTerminal::BudgetExhausted => {
            if row.terminal_iteration != row.budget_iterations {
                return Err(RowError::BudgetTerminalArithmetic {
                    terminal_iteration: row.terminal_iteration,
                    budget_iterations: row.budget_iterations,
                });
            }
        }
        StudyTerminal::ProposerExhausted { budget_remaining }
        | StudyTerminal::TargetReached { budget_remaining } => {
            if row.terminal_iteration.checked_add(budget_remaining) != Some(row.budget_iterations) {
                return Err(RowError::RemainingBudgetArithmetic {
                    terminal_iteration: row.terminal_iteration,
                    budget_remaining,
                    budget_iterations: row.budget_iterations,
                });
            }
        }
        StudyTerminal::FeasibilityReached { .. }
        | StudyTerminal::Abandoned { .. }
        | StudyTerminal::Stagnated { .. }
        | StudyTerminal::ContractViolation => {
            return Err(RowError::ForbiddenTerminal);
        }
    }
    match (&row.terminal, row.target_iteration) {
        (StudyTerminal::TargetReached { .. }, Some(iteration))
            if iteration <= row.terminal_iteration => {}
        (StudyTerminal::TargetReached { .. }, _) => return Err(RowError::InvalidTargetEvidence),
        (StudyTerminal::BudgetExhausted | StudyTerminal::ProposerExhausted { .. }, None) => {}
        (
            StudyTerminal::BudgetExhausted | StudyTerminal::ProposerExhausted { .. },
            Some(iteration),
        ) if iteration <= row.terminal_iteration => {}
        (StudyTerminal::BudgetExhausted | StudyTerminal::ProposerExhausted { .. }, Some(_)) => {
            return Err(RowError::InvalidTargetEvidence);
        }
        (
            StudyTerminal::FeasibilityReached { .. }
            | StudyTerminal::Abandoned { .. }
            | StudyTerminal::Stagnated { .. }
            | StudyTerminal::ContractViolation,
            _,
        ) => {
            return Err(RowError::ForbiddenTerminal);
        }
    }
    Ok(())
}

/// Validates all rows and rejects duplicate run keys.
pub fn validate_rows(rows: &[RunRow]) -> Result<(), RowError> {
    let mut keys = BTreeSet::new();
    for row in rows {
        validate_row(row)?;
        let key = (
            row.fixture_id.as_str(),
            row.instance_seed,
            row.start_seed,
            row.search_seed,
            row.arm_id.as_str(),
            row.ablation_id.as_deref(),
        );
        if !keys.insert(key) {
            return Err(RowError::DuplicateRunKey {
                fixture: row.fixture_id.clone(),
                search_seed: row.search_seed,
                arm: row.arm_label(),
            });
        }
    }
    Ok(())
}

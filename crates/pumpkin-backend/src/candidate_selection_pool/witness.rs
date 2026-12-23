// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Validates a pool stage's assignment against the admitted problem.

use constraint_solver_core::{
    CandidateRef, CandidateSelectionAssignment, CandidateSelectionTerminalCause,
    candidate_selection::backend_index::{CandidateKey, CandidateSelectionIndex},
};

pub(super) fn checked_candidate_keys(
    index: &CandidateSelectionIndex,
    assignment: &CandidateSelectionAssignment,
) -> Result<Vec<CandidateKey>, CandidateSelectionTerminalCause> {
    let selected = index.selected_candidate_keys(assignment);
    let expected_items = index.item_count();
    if selected.len() != expected_items || assignment.choices.len() != expected_items {
        return Err(CandidateSelectionTerminalCause::IncompletePoolAssignment {
            expected_items: u64::try_from(expected_items).unwrap_or(u64::MAX),
            choices: assignment
                .choices
                .iter()
                .map(|(item, candidate)| CandidateRef::new(item.clone(), candidate.clone()))
                .collect(),
        });
    }
    if let Some(conflict) = index.violated_conflicts_for_keys(&selected).next() {
        return Err(CandidateSelectionTerminalCause::ConflictingPoolAssignment {
            left: index.candidate_ref(conflict.left()),
            right: index.candidate_ref(conflict.right()),
        });
    }
    Ok(selected)
}

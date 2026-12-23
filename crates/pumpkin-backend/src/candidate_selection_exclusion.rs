// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exclusion constraints for Pumpkin candidate-selection pools.

use constraint_solver_core::candidate_selection::backend_index::{
    CandidateKey, CandidateSelectionIndex,
};
use pumpkin_constraints::negative_table;
use pumpkin_core::Solver;

use crate::runtime::{TranslationFailure, post};

use super::encoding::{ChoiceVariables, choice_domain_variable, i32_ordinal};

pub(in crate::candidate_selection) fn add_assignment_exclusion(
    solver: &mut Solver,
    choices: &ChoiceVariables,
    index: &CandidateSelectionIndex,
    selected: &[CandidateKey],
) -> Result<(), TranslationFailure> {
    if selected.is_empty() {
        return Err(TranslationFailure::infeasible(
            "candidate-pool exclusion exhausted the empty assignment",
        ));
    }
    let pairs = selected
        .iter()
        .map(|candidate| {
            Ok((
                choice_domain_variable(choices, candidate.item(), index)?,
                i32_ordinal(*candidate, index)?,
            ))
        })
        .collect::<Result<Vec<_>, TranslationFailure>>()?;
    let (variables, row): (Vec<_>, Vec<_>) = pairs.into_iter().unzip();
    let tag = solver.new_constraint_tag();
    post(
        solver,
        negative_table(variables, vec![row], tag),
        "candidate-pool-exclusion",
    )
}

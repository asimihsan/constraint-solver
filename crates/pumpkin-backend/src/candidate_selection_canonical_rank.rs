// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Public-ID rank encoding for source-ordered candidate variables.

use constraint_solver_core::candidate_selection::backend_index::{
    CandidateSelectionIndex, ItemKey,
};
use pumpkin_constraints::table;
use pumpkin_core::{Solver, variables::DomainId};

use crate::runtime::{TranslationFailure, post};

use super::encoding::ChoiceVariables;

pub(in crate::candidate_selection) fn add_canonical_rank_variable(
    solver: &mut Solver,
    index: &CandidateSelectionIndex,
    item: ItemKey,
    source_choice: DomainId,
    upper: i32,
) -> Result<DomainId, TranslationFailure> {
    let canonical_rank =
        solver.new_named_bounded_integer(0, upper, format!("choice-rank:{}", index.item_id(item)));
    let mut rank_by_source_ordinal = vec![0_i32; index.candidate_keys_for_item(item).len()];
    for (rank, candidate) in index
        .canonical_candidate_keys_for_item(item)
        .iter()
        .copied()
        .enumerate()
    {
        let source_ordinal = usize::try_from(candidate.ordinal()).map_err(|_error| {
            TranslationFailure::unsupported(format!(
                "candidate ordinal for {}:{} is outside usize range",
                index.item_id(item),
                index.candidate_id(candidate)
            ))
        })?;
        rank_by_source_ordinal[source_ordinal] = checked_i32(
            rank,
            format!("canonical candidate rank for {}", index.item_id(item)),
        )?;
    }
    let rows = rank_by_source_ordinal
        .into_iter()
        .enumerate()
        .map(|(source_ordinal, rank)| {
            Ok(vec![
                checked_i32(
                    source_ordinal,
                    format!("candidate source ordinal for {}", index.item_id(item)),
                )?,
                rank,
            ])
        })
        .collect::<Result<Vec<_>, TranslationFailure>>()?;
    let tag = solver.new_constraint_tag();
    post(
        solver,
        table([source_choice, canonical_rank], rows, tag),
        "candidate-canonical-rank-table",
    )?;
    Ok(canonical_rank)
}

/// Returns rank variables in the public item-ID order used by assignments.
pub(in crate::candidate_selection) fn canonical_rank_variables(
    index: &CandidateSelectionIndex,
    choices: &ChoiceVariables,
) -> Vec<DomainId> {
    index
        .canonical_item_keys()
        .filter_map(|item| {
            choices
                .get(item.index())
                .map(|choice| choice.canonical_rank)
        })
        .collect()
}

fn checked_i32(value: usize, context: impl AsRef<str>) -> Result<i32, TranslationFailure> {
    i32::try_from(value).map_err(|_error| {
        TranslationFailure::unsupported(format!("{} is outside i32 range", context.as_ref()))
    })
}

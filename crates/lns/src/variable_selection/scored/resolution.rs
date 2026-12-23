// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://www.mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::cmp::Ordering;

use crate::DestroySize;

use super::{
    LegalVariables, ScoredResolutionFailure, ScoredResolutionWorkspace, ScoredResolverWork,
    ScoredSelectionError, VariableScoreRow,
};

/// Resolves complete keyed finite scores to exactly `k` canonical variables.
pub(super) fn resolve_scores(
    legal: LegalVariables<'_>,
    destroy: DestroySize,
    bound: usize,
    rows: &[VariableScoreRow],
    workspace: &mut ScoredResolutionWorkspace,
) -> Result<ScoredResolverWork, ScoredResolutionFailure> {
    let mut work = ScoredResolverWork::default();
    validate_cardinality(legal, rows)
        .and_then(|()| validate_rows(legal, bound, rows, &mut workspace.row_positions, &mut work))
        .map_err(|error| ScoredResolutionFailure { error, work })?;

    select_top_k(legal, destroy, rows, workspace, &mut work);
    Ok(work)
}

fn validate_cardinality(
    legal: LegalVariables<'_>,
    rows: &[VariableScoreRow],
) -> Result<(), ScoredSelectionError> {
    match rows.len().cmp(&legal.len()) {
        Ordering::Less => Err(ScoredSelectionError::MissingRows {
            expected: legal.len(),
            actual: rows.len(),
        }),
        Ordering::Greater => Err(ScoredSelectionError::ExtraRows {
            expected: legal.len(),
            actual: rows.len(),
        }),
        Ordering::Equal => Ok(()),
    }
}

fn validate_rows(
    legal: LegalVariables<'_>,
    bound: usize,
    rows: &[VariableScoreRow],
    row_positions: &mut Vec<usize>,
    work: &mut ScoredResolverWork,
) -> Result<(), ScoredSelectionError> {
    row_positions.clear();
    row_positions.resize(legal.len(), usize::MAX);
    for (position, row) in rows.iter().copied().enumerate() {
        work.inspected_rows = position + 1;
        let Some(legal_position) = legal.position(row.variable) else {
            let error = if row.variable.slot_within(bound).is_none() {
                ScoredSelectionError::StaleScore {
                    variable: row.variable,
                    position,
                    bound,
                }
            } else {
                ScoredSelectionError::IllegalScore {
                    variable: row.variable,
                    position,
                }
            };
            return Err(error);
        };
        if !row.score.is_finite() {
            let class = if row.score.is_nan() {
                super::NonFiniteScoreClass::Nan
            } else if row.score.is_sign_positive() {
                super::NonFiniteScoreClass::PositiveInfinity
            } else {
                super::NonFiniteScoreClass::NegativeInfinity
            };
            return Err(ScoredSelectionError::NonFiniteScore {
                variable: row.variable,
                position,
                score_bits: row.score.to_bits(),
                class,
            });
        }
        if row_positions[legal_position] != usize::MAX {
            return Err(ScoredSelectionError::DuplicateScore {
                variable: row.variable,
                first_position: row_positions[legal_position],
                duplicate_position: position,
            });
        }
        row_positions[legal_position] = position;
    }
    Ok(())
}

fn select_top_k(
    legal: LegalVariables<'_>,
    destroy: DestroySize,
    rows: &[VariableScoreRow],
    workspace: &mut ScoredResolutionWorkspace,
    work: &mut ScoredResolverWork,
) {
    workspace.ranked_positions.clear();
    workspace.ranked_positions.extend(0..legal.len());
    work.ranked_rows = legal.len();
    let compare = |left: &usize, right: &usize| {
        let left_score = rows[workspace.row_positions[*left]].score;
        let right_score = rows[workspace.row_positions[*right]].score;
        right_score
            .partial_cmp(&left_score)
            .unwrap_or(Ordering::Equal)
            .then_with(|| left.cmp(right))
    };
    let selected_count = destroy.get();
    if selected_count < workspace.ranked_positions.len() {
        workspace
            .ranked_positions
            .select_nth_unstable_by(selected_count, compare);
        workspace.ranked_positions.truncate(selected_count);
    }
    workspace.ranked_positions.sort_unstable();

    workspace.selected.clear();
    workspace.selected.extend(
        workspace
            .ranked_positions
            .iter()
            .map(|position| legal.as_slice()[*position]),
    );
    work.selected_variables = workspace.selected.len();
}

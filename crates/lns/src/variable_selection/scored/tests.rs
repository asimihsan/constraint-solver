// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://www.mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::resolution::resolve_scores;
use super::{
    LegalVariables, ScoredResolutionWorkspace, ScoredSelectionError, VariableId, VariableScoreRow,
};
use crate::DestroySize;
use std::num::NonZeroUsize;

fn legal(ids: &[VariableId]) -> LegalVariables<'_> {
    LegalVariables {
        ids,
        membership: super::super::LegalMembership::Scan,
    }
}

fn destroy(size: usize) -> DestroySize {
    DestroySize::new(NonZeroUsize::new(size).expect("test destroy size is non-zero"))
}

fn resolve(
    ids: &[VariableId],
    rows: &[VariableScoreRow],
    size: usize,
) -> Result<Vec<VariableId>, ScoredSelectionError> {
    let mut workspace = ScoredResolutionWorkspace::default();
    resolve_scores(
        legal(ids),
        destroy(size),
        ids.iter()
            .filter_map(|id| id.slot_within(usize::MAX))
            .max()
            .map_or(0, |slot| slot + 1),
        rows,
        &mut workspace,
    )
    .map(|_| workspace.selected)
    .map_err(|failure| failure.error)
}

#[test]
fn resolves_highest_scores_and_canonicalizes_membership() {
    let ids = [VariableId(9), VariableId(2), VariableId(7), VariableId(4)];
    let rows = [
        VariableScoreRow::new(VariableId(4), 5.0),
        VariableScoreRow::new(VariableId(9), 5.0),
        VariableScoreRow::new(VariableId(7), 1.0),
        VariableScoreRow::new(VariableId(2), 9.0),
    ];
    assert_eq!(
        resolve(&ids, &rows, 2).expect("complete finite rows resolve"),
        [VariableId(9), VariableId(2)]
    );
}

#[test]
fn rejects_missing_duplicate_nonfinite_and_illegal_rows() {
    let ids = [VariableId(3), VariableId(8)];
    assert!(matches!(
        resolve(&ids, &[VariableScoreRow::new(VariableId(3), 1.0)], 1),
        Err(ScoredSelectionError::MissingRows {
            expected: 2,
            actual: 1
        })
    ));
    assert!(matches!(
        resolve(
            &ids,
            &[
                VariableScoreRow::new(VariableId(3), 1.0),
                VariableScoreRow::new(VariableId(3), 2.0),
            ],
            1,
        ),
        Err(ScoredSelectionError::DuplicateScore { .. })
    ));
    assert!(matches!(
        resolve(
            &ids,
            &[
                VariableScoreRow::new(VariableId(3), f64::NAN),
                VariableScoreRow::new(VariableId(8), 2.0),
            ],
            1,
        ),
        Err(ScoredSelectionError::NonFiniteScore { .. })
    ));
    assert!(matches!(
        resolve(
            &ids,
            &[
                VariableScoreRow::new(VariableId(3), 1.0),
                VariableScoreRow::new(VariableId(4), 2.0),
            ],
            1,
        ),
        Err(ScoredSelectionError::IllegalScore {
            variable: VariableId(4),
            ..
        })
    ));
    assert!(matches!(
        resolve(
            &ids,
            &[
                VariableScoreRow::new(VariableId(3), 1.0),
                VariableScoreRow::new(VariableId(8), 2.0),
                VariableScoreRow::new(VariableId(8), 3.0),
            ],
            1,
        ),
        Err(ScoredSelectionError::ExtraRows {
            expected: 2,
            actual: 3
        })
    ));
}

#[test]
fn rejects_stale_rows() {
    let ids = [VariableId(3), VariableId(8)];
    assert!(matches!(
        resolve(
            &ids,
            &[
                VariableScoreRow::new(VariableId(3), 1.0),
                VariableScoreRow::new(VariableId(12), 2.0),
            ],
            1,
        ),
        Err(ScoredSelectionError::StaleScore {
            variable: VariableId(12),
            bound: 9,
            ..
        })
    ));
}

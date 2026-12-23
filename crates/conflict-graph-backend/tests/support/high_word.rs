// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Width-boundary conflict-graph laws.

use super::*;

#[test]
fn width_sixty_four_bit_sixty_three_is_solved() {
    let candidates = (0_usize..64_usize)
        .map(|ordinal| CandidateSelectionCandidate::new(format!("c{ordinal}")))
        .collect();
    let mut problem = CandidateSelectionProblem::new("bit63")
        .with_item(CandidateSelectionItem::new("wide", candidates));
    for ordinal in 0_usize..63_usize {
        problem = problem.with_conflict(CandidateConflict::new(
            CandidateRef::new("wide", format!("c{ordinal}")),
            CandidateRef::new("wide", format!("c{ordinal}")),
        ));
    }
    let report = super::request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
    );
    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        report
            .assignment()
            .expect("bit63 assignment")
            .get("wide")
            .map(std::convert::AsRef::as_ref),
        Some("c63")
    );
}

#[test]
fn width_one_hundred_twenty_nine_high_word_conflict_survives_propagation() {
    let candidates = (0_usize..129_usize)
        .map(|ordinal| CandidateSelectionCandidate::new(format!("c{ordinal}")))
        .collect();
    let mut problem = CandidateSelectionProblem::new("bit128")
        .with_item(CandidateSelectionItem::new("wide", candidates));
    for ordinal in 0_usize..128_usize {
        problem = problem.with_conflict(CandidateConflict::new(
            CandidateRef::new("wide", format!("c{ordinal}")),
            CandidateRef::new("wide", format!("c{ordinal}")),
        ));
    }
    let report = super::request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
    );
    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        report
            .assignment()
            .expect("high-word assignment")
            .get("wide")
            .map(std::convert::AsRef::as_ref),
        Some("c128")
    );
}

#[test]
fn width_one_hundred_twenty_nine_cross_item_high_word_conflict_is_infeasible() {
    let candidates = |prefix: &str| {
        (0_usize..129_usize)
            .map(|ordinal| CandidateSelectionCandidate::new(format!("{prefix}{ordinal}")))
            .collect::<Vec<_>>()
    };
    let mut problem = CandidateSelectionProblem::new("bit128-cross")
        .with_item(CandidateSelectionItem::new("left", candidates("l")))
        .with_item(CandidateSelectionItem::new("right", candidates("r")));
    for ordinal in 0_usize..128_usize {
        problem = problem
            .with_conflict(CandidateConflict::new(
                CandidateRef::new("left", format!("l{ordinal}")),
                CandidateRef::new("left", format!("l{ordinal}")),
            ))
            .with_conflict(CandidateConflict::new(
                CandidateRef::new("right", format!("r{ordinal}")),
                CandidateRef::new("right", format!("r{ordinal}")),
            ));
    }
    let cross_problem = problem.with_conflict(CandidateConflict::new(
        CandidateRef::new("left", "l128"),
        CandidateRef::new("right", "r128"),
    ));
    let report = super::request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &cross_problem,
        CpSolveBudget::Unbounded,
    );
    assert_eq!(report.status(), CandidateSelectionStatus::Infeasible);
}

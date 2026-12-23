// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::{CandidateSelectionBackend as _, SmallCandidateSelectionBackend};
use crate::{
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionProblem,
    CandidateSelectionSolveRequest, CpSolveBudget, EntityId, ValidatedCandidateModel,
};

fn solve(problem: CandidateSelectionProblem) -> crate::CandidateSelectionReport {
    SmallCandidateSelectionBackend
        .solve_request(
            CandidateSelectionSolveRequest::builder()
                .model(ValidatedCandidateModel::new(&problem).expect("valid fixture model"))
                .budget(CpSolveBudget::assignment_limit(1))
                .build(),
        )
        .into_report()
}

fn source_permuted_problem(reverse: bool) -> CandidateSelectionProblem {
    let item = |id: &str| {
        let candidates = if reverse {
            vec![
                CandidateSelectionCandidate::new("candidate:a"),
                CandidateSelectionCandidate::new("candidate:z"),
            ]
        } else {
            vec![
                CandidateSelectionCandidate::new("candidate:z"),
                CandidateSelectionCandidate::new("candidate:a"),
            ]
        };
        CandidateSelectionItem::new(id, candidates)
    };
    let items = if reverse {
        vec![item("item:a"), item("item:z")]
    } else {
        vec![item("item:z"), item("item:a")]
    };
    CandidateSelectionProblem::new("assignment-limit-prefix").with_items(items)
}

#[test]
fn assignment_limit_prefix_is_source_permutation_invariant() {
    let first = solve(source_permuted_problem(false));
    let second = solve(source_permuted_problem(true));
    assert_eq!(first.assignment(), second.assignment());
    let assignment = first.assignment().expect("the first leaf is feasible");
    assert_eq!(
        assignment.get("item:a").map(EntityId::as_str),
        Some("candidate:a")
    );
    assert_eq!(
        assignment.get("item:z").map(EntityId::as_str),
        Some("candidate:a")
    );
}

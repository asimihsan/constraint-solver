// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem,
};

#[expect(
    clippy::redundant_pub_crate,
    reason = "the study fixture is shared by the private test and example"
)]
pub(super) fn wide_model() -> CandidateSelectionProblem {
    let value = |ordinal| format!("v{ordinal:03}");
    let item = |name, width| {
        CandidateSelectionItem::new(
            name,
            (0_usize..width)
                .map(value)
                .map(CandidateSelectionCandidate::new)
                .collect(),
        )
    };
    let mut problem = CandidateSelectionProblem::new("mac-support-wide-multistep")
        .with_item(item("a", 2))
        .with_item(item("b", 130))
        .with_item(item("c", 3));
    for ordinal in 0_usize..128 {
        problem = problem.with_conflict(CandidateConflict::new(
            CandidateRef::new("a", value(0_usize)),
            CandidateRef::new("b", value(ordinal)),
        ));
    }
    for (middle, tail) in [(128_usize, 0_usize), (129, 1), (0, 2)] {
        problem = problem.with_conflict(CandidateConflict::new(
            CandidateRef::new("b", value(middle)),
            CandidateRef::new("c", value(tail)),
        ));
    }
    problem.with_conflict(CandidateConflict::new(
        CandidateRef::new("a", value(1_usize)),
        CandidateRef::new("c", value(0_usize)),
    ))
}

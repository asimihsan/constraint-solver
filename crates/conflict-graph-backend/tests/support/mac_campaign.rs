// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem,
};

#[path = "families.rs"]
mod families;

#[expect(
    clippy::redundant_pub_crate,
    reason = "this generator is shared only with its integration test"
)]
pub(super) fn mac_campaign_models() -> [CandidateSelectionProblem; 6] {
    [
        families::fixed_binary_csp(families::WIDE_SEPARATING),
        families::fixed_binary_csp(families::SMALL_SEPARATING),
        families::coloring(
            "mac-odd-five-cycle",
            5,
            2,
            &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 0)],
        ),
        easy_connected(),
        lifted_five_cycle("mac-lifted-five-cycle-small", 2),
        lifted_five_cycle("mac-lifted-five-cycle", 8),
    ]
}

fn easy_connected() -> CandidateSelectionProblem {
    let item = |name| {
        CandidateSelectionItem::new(
            name,
            ["c0", "c1", "c2"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        )
    };
    let mut problem = CandidateSelectionProblem::new("mac-easy-connected")
        .with_items(["a", "b", "c"].into_iter().map(item));
    for (left, right) in [("a", "b"), ("b", "c")] {
        for right_candidate in ["c0", "c1"] {
            problem = problem.with_conflict(CandidateConflict::new(
                CandidateRef::new(left, "c0"),
                CandidateRef::new(right, right_candidate),
            ));
        }
    }
    problem
}

/// Duplicate each logical color, forbidding every same-color pair across
/// each edge of an odd cycle. Every raw value has support at the root.
/// A fixed color leaves several raw values at its neighbors, and the odd
/// cycle remains impossible regardless of the selected copies.
fn lifted_five_cycle(name: &str, copies: usize) -> CandidateSelectionProblem {
    let item_id = |item: usize| format!("v{item}");
    let value_id = |color: usize, copy: usize| format!("c{color}:{copy}");
    let mut problem = CandidateSelectionProblem::new(name).with_items((0_usize..5).map(|item| {
        CandidateSelectionItem::new(
            item_id(item),
            (0_usize..2)
                .flat_map(|color| (0..copies).map(move |copy| value_id(color, copy)))
                .map(CandidateSelectionCandidate::new)
                .collect(),
        )
    }));
    for (left, right) in [(0_usize, 1_usize), (1, 2), (2, 3), (3, 4), (4, 0)] {
        for color in 0_usize..2 {
            for left_copy in 0..copies {
                for right_copy in 0..copies {
                    problem = problem.with_conflict(CandidateConflict::new(
                        CandidateRef::new(item_id(left), value_id(color, left_copy)),
                        CandidateRef::new(item_id(right), value_id(color, right_copy)),
                    ));
                }
            }
        }
    }
    problem
}

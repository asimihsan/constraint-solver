// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(missing_docs, reason = "integration test helper has no public API")]

use super::*;

#[cfg(not(target_arch = "wasm32"))]
fn colored_graph(
    name: &str,
    vertices: usize,
    colors: usize,
    edges: &[(usize, usize)],
) -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new(name);
    for vertex in 0..vertices {
        problem = problem.with_item(CandidateSelectionItem::new(
            format!("v{vertex}"),
            (0..colors)
                .map(|color| CandidateSelectionCandidate::new(format!("c{color}")))
                .collect(),
        ));
    }
    for &(left, right) in edges {
        for color in 0..colors {
            problem = problem.with_conflict(CandidateConflict::new(
                CandidateRef::new(format!("v{left}"), format!("c{color}")),
                CandidateRef::new(format!("v{right}"), format!("c{color}")),
            ));
        }
    }
    problem
}

#[cfg(not(target_arch = "wasm32"))]
fn assert_named_family_parity(problem: &CandidateSelectionProblem) {
    let graph = super::request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        problem,
        CpSolveBudget::Unbounded,
    );
    let small = super::request_support::solve(
        &constraint_solver_model::SmallCandidateSelectionBackend,
        problem,
        CpSolveBudget::Unbounded,
    );
    let pumpkin = super::request_support::solve(
        &PumpkinCandidateSelectionBackend,
        problem,
        CpSolveBudget::Unbounded,
    );
    assert_eq!(
        graph.status(),
        small.status(),
        "{} graph/small",
        problem.name
    );
    assert_eq!(
        graph.status(),
        pumpkin.status(),
        "{} graph/pumpkin",
        problem.name
    );
    assert_eq!(graph.score(), small.score(), "{} score", problem.name);
    assert_eq!(
        graph.assignment(),
        small.assignment(),
        "{} assignment",
        problem.name
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one table-like law enumerates the named standard CP families"
)]
fn named_standard_families_match_small_and_dev_pumpkin() {
    assert_named_family_parity(&colored_graph("pigeonhole-sat", 2, 2, &[(0, 1)]));
    assert_named_family_parity(&colored_graph(
        "pigeonhole-unsat",
        3,
        2,
        &[(0, 1), (0, 2), (1, 2)],
    ));
    assert_named_family_parity(&colored_graph(
        "coloring-clique-k4-k3",
        4,
        3,
        &[(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)],
    ));
    let mut queens = CandidateSelectionProblem::new("n-queens-4");
    for row in 0..4_usize {
        queens = queens.with_item(CandidateSelectionItem::new(
            format!("r{row}"),
            (0_usize..4_usize)
                .map(|column| CandidateSelectionCandidate::new(format!("c{column}")))
                .collect(),
        ));
    }
    for left in 0..4_usize {
        for right in (left + 1)..4_usize {
            for column in 0..4_usize {
                queens = queens.with_conflict(CandidateConflict::new(
                    CandidateRef::new(format!("r{left}"), format!("c{column}")),
                    CandidateRef::new(format!("r{right}"), format!("c{column}")),
                ));
                let distance = right - left;
                if column + distance < 4 {
                    queens = queens.with_conflict(CandidateConflict::new(
                        CandidateRef::new(format!("r{left}"), format!("c{column}")),
                        CandidateRef::new(format!("r{right}"), format!("c{}", column + distance)),
                    ));
                }
                if column >= distance {
                    queens = queens.with_conflict(CandidateConflict::new(
                        CandidateRef::new(format!("r{left}"), format!("c{column}")),
                        CandidateRef::new(format!("r{right}"), format!("c{}", column - distance)),
                    ));
                }
            }
        }
    }
    assert_named_family_parity(&queens);
    assert_eq!(
        super::request_support::solve(
            &ConflictGraphCandidateSelectionBackend,
            &queens,
            CpSolveBudget::Unbounded,
        )
        .status(),
        CandidateSelectionStatus::Optimal
    );
    assert_named_family_parity(&colored_graph(
        "odd-cycle",
        5,
        2,
        &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 0)],
    ));
    assert_named_family_parity(&colored_graph(
        "bipartite-cycle",
        4,
        2,
        &[(0, 1), (1, 2), (2, 3), (3, 0)],
    ));
    let mut latin = CandidateSelectionProblem::new("latin-square-3");
    for row in 0..3_usize {
        for column in 0..3_usize {
            latin = latin.with_item(CandidateSelectionItem::new(
                format!("{row}:{column}"),
                (0_usize..3_usize)
                    .map(|symbol| CandidateSelectionCandidate::new(format!("s{symbol}")))
                    .collect(),
            ));
        }
    }
    for row in 0..3_usize {
        for left_column in 0..3_usize {
            for right_column in (left_column + 1)..3_usize {
                for symbol in 0_usize..3_usize {
                    latin = latin.with_conflict(CandidateConflict::new(
                        CandidateRef::new(format!("{row}:{left_column}"), format!("s{symbol}")),
                        CandidateRef::new(format!("{row}:{right_column}"), format!("s{symbol}")),
                    ));
                }
            }
        }
    }
    for column in 0..3_usize {
        for left_row in 0..3_usize {
            for right_row in (left_row + 1)..3_usize {
                for symbol in 0_usize..3_usize {
                    latin = latin.with_conflict(CandidateConflict::new(
                        CandidateRef::new(format!("{left_row}:{column}"), format!("s{symbol}")),
                        CandidateRef::new(format!("{right_row}:{column}"), format!("s{symbol}")),
                    ));
                }
            }
        }
    }
    assert_named_family_parity(&latin);
}

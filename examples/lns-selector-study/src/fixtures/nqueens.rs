// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Frozen declared 16-queens cells.

use constraint_solver_example_lns_nqueens_declared::n_queens;
use constraint_solver_lns::{DeterministicRng, ReproducibleRng as _};

use crate::manifest::{
    FixtureDeclaration, FixtureInputs, InitialAssignment, NQueensConstraintDeclaration,
};

const STUDY_SIDE: u8 = 16;

/// One realized 16-queens start and its readable declaration.
pub struct NQueensCase {
    /// Random total assignment from the frozen start stream.
    pub initial: Vec<u8>,
    /// Numeric start-seed namespace, distinct from search seeds.
    pub start_seed: u64,
    /// Complete declared model.
    pub declaration: FixtureDeclaration,
}

impl NQueensCase {
    /// Returns the direct structural inputs represented by this case.
    #[must_use]
    pub fn inputs(&self) -> FixtureInputs {
        FixtureInputs {
            declaration: self.declaration.clone(),
            initial_assignment: InitialAssignment::QueenRows(self.initial.clone()),
        }
    }
}

/// Realizes cell `0..50` without touching the search stream.
#[must_use]
pub fn cell(index: u64) -> NQueensCase {
    assert!(index < 50, "the frozen study has fifty n-queens starts");
    let problem = n_queens(STUDY_SIDE);
    let start_seed = 20_000_u64.saturating_add(index);
    let mut start_rng = DeterministicRng::new(start_seed).fork("initial-assignment");
    NQueensCase {
        initial: problem.random_assignment(&mut start_rng),
        start_seed,
        declaration: declaration(STUDY_SIDE),
    }
}

fn declaration(side: u8) -> FixtureDeclaration {
    let domain: Vec<u8> = (0..side).collect();
    let domains = vec![domain; usize::from(side)];
    let mut constraints = Vec::new();
    for left in 0..side {
        for right in left.saturating_add(1)..side {
            constraints.push(NQueensConstraintDeclaration {
                scope: [left, right],
                column_gap: right.abs_diff(left),
            });
        }
    }
    FixtureDeclaration::DeclaredNQueens {
        side,
        domains,
        constraints,
    }
}

#[cfg(test)]
mod tests {
    use crate::manifest::FixtureDeclaration;

    use super::declaration;

    #[test]
    fn readable_structural_mutants_differ_directly() {
        let expected = declaration(16);
        assert_ne!(declaration(15), expected, "side is part of the declaration");

        let FixtureDeclaration::DeclaredNQueens {
            side,
            mut domains,
            mut constraints,
        } = expected.clone()
        else {
            panic!("the fixture must be a declared n-queens model");
        };
        assert!(domains[0].pop().is_some());
        let domain_mutant = FixtureDeclaration::DeclaredNQueens {
            side,
            domains,
            constraints: constraints.clone(),
        };
        assert_ne!(domain_mutant, expected, "domains compare structurally");

        constraints[0].column_gap = constraints[0].column_gap.saturating_add(1);
        let constraint_mutant = FixtureDeclaration::DeclaredNQueens {
            side,
            domains: vec![(0..side).collect(); usize::from(side)],
            constraints,
        };
        assert_ne!(
            constraint_mutant, expected,
            "constraint declarations compare structurally"
        );
    }
}

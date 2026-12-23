// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Structural absence/non-empty split for retained candidate solutions.

use super::CandidateSelectionSolution;

/// One structurally non-empty retained solution sequence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CandidateSelectionNonEmptySolutions {
    first: CandidateSelectionSolution,
    remaining: Vec<CandidateSelectionSolution>,
}

impl CandidateSelectionNonEmptySolutions {
    /// Constructs a one-solution sequence.
    #[must_use]
    pub const fn one(first: CandidateSelectionSolution) -> Self {
        Self {
            first,
            remaining: Vec::new(),
        }
    }

    /// Converts the non-empty sequence to its wire collection.
    #[must_use]
    pub fn into_vec(self) -> Vec<CandidateSelectionSolution> {
        let mut solutions = Vec::with_capacity(self.remaining.len() + 1);
        solutions.push(self.first);
        solutions.extend(self.remaining);
        solutions
    }
}

impl From<(CandidateSelectionSolution, Vec<CandidateSelectionSolution>)>
    for CandidateSelectionNonEmptySolutions
{
    fn from(
        (first, remaining): (CandidateSelectionSolution, Vec<CandidateSelectionSolution>),
    ) -> Self {
        Self { first, remaining }
    }
}

/// Retained-solution disposition at a backend projection boundary.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CandidateSelectionSolutionRetention {
    /// No solution was retained.
    None,
    /// At least one solution was retained.
    NonEmpty(CandidateSelectionNonEmptySolutions),
}

impl CandidateSelectionSolutionRetention {
    /// Returns whether no solution was retained.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        matches!(self, Self::None)
    }

    /// Returns the number of retained solutions.
    #[must_use]
    pub const fn len(&self) -> usize {
        match self {
            Self::None => 0,
            Self::NonEmpty(solutions) => solutions.remaining.len() + 1,
        }
    }

    /// Converts the typed disposition to its report wire collection.
    #[must_use]
    pub fn into_vec(self) -> Vec<CandidateSelectionSolution> {
        match self {
            Self::None => Vec::new(),
            Self::NonEmpty(solutions) => solutions.into_vec(),
        }
    }
}

impl From<Vec<CandidateSelectionSolution>> for CandidateSelectionSolutionRetention {
    fn from(solutions: Vec<CandidateSelectionSolution>) -> Self {
        let mut solution_iter = solutions.into_iter();
        let Some(first) = solution_iter.next() else {
            return Self::None;
        };
        Self::NonEmpty(CandidateSelectionNonEmptySolutions {
            first,
            remaining: solution_iter.collect(),
        })
    }
}

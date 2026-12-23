// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! API-only proof fixture for a tiny Ackley-like discrete landscape.

#![allow(
    clippy::expect_used,
    reason = "proof fixtures use static schemas and fail loudly when their contract is invalid"
)]

use constraint_solver_core::{
    EvaluatedScore, EvaluationStatus, MoveKey, MultiLevelScore, RegionKey, ReversibleProblem,
    ScoreSchema, SearchBudget, SearchOptions, SearchReport, run_search,
};

/// Runs the canonical Ackley-like proof fixture.
#[must_use]
pub fn proof_report() -> SearchReport {
    let mut problem = AckleyLikeProblem::default();
    run_search(
        &mut problem,
        SearchBudget::iterations(31, 8).with_target_score(ackley_score(0)),
        SearchOptions::default(),
    )
    .expect("Ackley proof search should be valid")
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct AckleyLikeProblem {
    position: i64,
}

impl Default for AckleyLikeProblem {
    fn default() -> Self {
        Self { position: 4 }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PositionMove {
    next_position: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PositionUndo {
    previous_position: i64,
}

impl ReversibleProblem for AckleyLikeProblem {
    type Move = PositionMove;
    type Undo = PositionUndo;

    fn fixture_name(&self) -> &str {
        "ackley-like-one-dimensional"
    }

    fn current_score(&self) -> EvaluatedScore {
        ackley_score(self.position.saturating_mul(self.position))
    }

    fn propose_moves(&self, _iteration: u64, _seed: u64) -> Vec<Self::Move> {
        if self.position == 0 {
            return Vec::new();
        }
        let step = if self.position > 0 { -1 } else { 1 };
        vec![
            PositionMove {
                next_position: self.position,
            },
            PositionMove {
                next_position: self.position.saturating_add(step),
            },
        ]
    }

    fn move_key(&self, candidate: &Self::Move) -> MoveKey {
        MoveKey::new(format!("position:{}", candidate.next_position))
    }

    fn apply(&mut self, candidate: &Self::Move) -> Self::Undo {
        let previous_position = self.position;
        self.position = candidate.next_position;
        PositionUndo { previous_position }
    }

    fn undo(&mut self, undo: Self::Undo) {
        self.position = undo.previous_position;
    }

    fn dirty_regions(&self, _candidate: &Self::Move) -> Vec<RegionKey> {
        vec![RegionKey::from("ackley-coordinate:x")]
    }
}

fn ackley_score(energy: i64) -> EvaluatedScore {
    let schema =
        ScoreSchema::new("example:ackley", 1, ["energy"]).expect("Ackley score schema is valid");
    MultiLevelScore::from_values(schema, [energy])
        .expect("Ackley score matches schema")
        .evaluated(EvaluationStatus::ModelFeasible)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proof_reaches_origin() {
        let report = proof_report();

        assert!(report.initial_score.score.values()[0] > report.final_score.score.values()[0]);
        assert_eq!(report.final_score.score.values(), &[0]);
        assert_eq!(report.final_score.status, EvaluationStatus::ModelFeasible);
        assert!(report.accepted_count > 0);
        assert!(report.rejected_count > 0);
    }
}

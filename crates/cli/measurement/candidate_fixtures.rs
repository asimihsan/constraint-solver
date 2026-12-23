// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared public-model inputs; no connectivity implementation or private keys.
#![allow(
    dead_code,
    clippy::redundant_pub_crate,
    clippy::field_scoped_visibility_modifiers,
    reason = "Private DTO visibility is intentionally limited to sibling executable harness modules; shared definitions are unused in some targets"
)]

use constraint_solver_core::candidate_selection::backend_index::{
    CandidateKey, CandidateSelectionIndex,
};
use constraint_solver_core::{
    AssignmentCheckReport, CandidateConflict, CandidateCost, CandidateCostSource, CandidateRef,
    CandidateSelectionAssignment, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem, CandidateSelectionProblemShape, CandidateSelectionValidationError,
    CandidateTupleCost, CheckTarget, EntityId, EvaluationStatus, MultiLevelScore,
    MultiLevelScoreTerm, ScoreSchema, ScoreValidationError, check_candidate_selection_assignment,
};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub(super) enum Case {
    Isolates,
    Chain,
    Objective,
}

impl Case {
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Isolates => "isolates-4096",
            Self::Chain => "chain-4096",
            Self::Objective => "objective-2",
        }
    }
    pub(super) const fn items(self) -> u32 {
        match self {
            Self::Isolates | Self::Chain => 4096,
            Self::Objective => 2,
        }
    }
    pub(super) fn links(self, mut emit: impl FnMut(u32, u32)) {
        if self == Self::Chain {
            for right in 1..self.items() {
                emit(right - 1, right);
            }
        }
    }
}

#[derive(Debug, Serialize)]
pub(super) enum FixtureFailure {
    Validation(Box<CandidateSelectionValidationError>),
    ScoreValidation(Box<ScoreValidationError>),
    Count {
        observed: u128,
        maximum: u64,
    },
    Shape {
        expected: Box<CandidateSelectionProblemShape>,
        actual: Box<CandidateSelectionProblemShape>,
    },
    Score {
        expected: Box<MultiLevelScore>,
        actual: Box<MultiLevelScore>,
    },
    Checker {
        expected: Box<AssignmentCheckReport>,
        actual: Box<AssignmentCheckReport>,
    },
    Key {
        item_ordinal: u32,
        candidate_ordinal: u32,
        item_count: u64,
    },
}
impl From<CandidateSelectionValidationError> for FixtureFailure {
    fn from(cause: CandidateSelectionValidationError) -> Self {
        Self::Validation(Box::new(cause))
    }
}

pub(super) struct Fixture {
    pub(super) case: Case,
    pub(super) active: bool,
    pub(super) problem: CandidateSelectionProblem,
    pub(super) assignment: CandidateSelectionAssignment,
}

impl Fixture {
    pub(super) fn new(case: Case, active: bool) -> Self {
        let mut problem = CandidateSelectionProblem::new(case.name());
        let mut assignment = CandidateSelectionAssignment::default();
        for item in 0..case.items() {
            let id = item_id(case, item);
            let candidates =
                [0, 1].map(|choice| CandidateSelectionCandidate::new(candidate_id(case, choice)));
            problem =
                problem.with_item(CandidateSelectionItem::new(id.clone(), candidates.to_vec()));
            let choice = u32::from(!(case == Case::Objective && active));
            assignment.insert(
                EntityId::from(id),
                EntityId::from(candidate_id(case, choice)),
            );
        }
        case.links(|left, right| {
            problem.conflicts.push(CandidateConflict::new(
                CandidateRef::new(item_id(case, left), "a"),
                CandidateRef::new(item_id(case, right), "a"),
            ));
        });
        if case == Case::Objective {
            let left = CandidateRef::new("left", "0");
            let right = CandidateRef::new("right", "0");
            problem.costs = vec![
                CandidateCost::new(left.clone(), "left-unary", 1, 2, "left unary"),
                CandidateCost::new(right.clone(), "right-unary", 1, 3, "right unary"),
            ];
            problem.tuple_costs.push(
                CandidateTupleCost::builder()
                    .candidates([left, right])
                    .feature("pair")
                    .weight(1)
                    .value(7)
                    .description("pair interaction")
                    .sources([CandidateCostSource::new("fixture")])
                    .build(),
            );
        }
        Self {
            case,
            active,
            problem,
            assignment,
        }
    }

    pub(super) fn expected_score(&self) -> [i64; 2] {
        [
            0,
            if self.case == Case::Objective && self.active {
                12
            } else {
                0
            },
        ]
    }

    #[expect(
        clippy::as_conversions,
        reason = "usize item count widens to u128 solely as a refused wire-conversion operand"
    )]
    pub(super) fn keys(
        &self,
        index: &CandidateSelectionIndex,
    ) -> Result<[CandidateKey; 2], FixtureFailure> {
        let choice = u32::from(!self.active);
        let get = |ordinal: u32| {
            let item = usize::try_from(ordinal)
                .ok()
                .and_then(|slot| index.item_key_at(slot));
            let key = item.and_then(|issued_item| {
                let candidate_slot = usize::try_from(choice).ok()?;
                index.candidate_key_at(issued_item, candidate_slot)
            });
            let missing = FixtureFailure::Key {
                item_ordinal: ordinal,
                candidate_ordinal: choice,
                item_count: u64::try_from(index.item_count()).map_err(|_error| {
                    FixtureFailure::Count {
                        observed: index.item_count() as u128,
                        maximum: u64::MAX,
                    }
                })?,
            };
            key.ok_or(missing)
        };
        Ok([get(0)?, get(1)?])
    }

    pub(super) fn check(&self) -> Result<(), FixtureFailure> {
        let index = CandidateSelectionIndex::new(&self.problem)?;
        let actual = index.problem_shape();
        let expected = self.expected_shape();
        if actual != expected {
            return Err(FixtureFailure::Shape {
                expected: Box::new(expected),
                actual: Box::new(actual),
            });
        }
        let score = self.problem.score_assignment(&self.assignment)?;
        self.check_score(score)?;
        let report =
            check_candidate_selection_assignment(&self.problem, &self.assignment, "fixture-check");
        let expected_report = AssignmentCheckReport {
            target: CheckTarget::CandidateSelection {
                problem: self.case.name().to_owned(),
                assignment: "fixture-check".into(),
            },
            valid: true,
            score: Some(
                self.expected_portable()?
                    .evaluated(EvaluationStatus::ModelFeasible),
            ),
            failures: Vec::new(),
        };
        if report != expected_report {
            return Err(FixtureFailure::Checker {
                expected: Box::new(expected_report),
                actual: Box::new(report),
            });
        }
        if self.case == Case::Objective {
            let keys = self.keys(&index)?;
            let mut membership = [0; 4];
            let mut generation = 0;
            let mut tuples = Vec::with_capacity(1);
            let result = index.dense_objective_score(
                &keys,
                &mut membership,
                &mut generation,
                &mut tuples,
            )?;
            self.check_score(index.materialize_evaluated_selection(&result.snapshot())?.1)?;
        }
        Ok(())
    }

    pub(super) fn check_score(&self, actual: MultiLevelScore) -> Result<(), FixtureFailure> {
        let expected = self.expected_portable()?;
        if actual == expected && actual.terms() == expected.terms() {
            Ok(())
        } else {
            Err(FixtureFailure::Score {
                expected: Box::new(expected),
                actual: Box::new(actual),
            })
        }
    }

    fn expected_portable(&self) -> Result<MultiLevelScore, FixtureFailure> {
        let schema = ScoreSchema::new(
            "constraint-solver:candidate-selection-estimate",
            1,
            ["violations", "cost"],
        )
        .map_err(|cause| FixtureFailure::ScoreValidation(Box::new(cause)))?;
        let terms = if self.case == Case::Objective && self.active {
            vec![
                MultiLevelScoreTerm::new("left-unary", "cost", 1, 2, "left unary"),
                MultiLevelScoreTerm::new("right-unary", "cost", 1, 3, "right unary"),
                MultiLevelScoreTerm::new("pair", "cost", 1, 7, "pair interaction"),
            ]
        } else {
            Vec::new()
        };
        MultiLevelScore::from_terms(schema, terms)
            .map_err(|cause| FixtureFailure::ScoreValidation(Box::new(cause)))
    }

    fn expected_shape(&self) -> CandidateSelectionProblemShape {
        let n = match self.case {
            Case::Isolates | Case::Chain => 4096,
            Case::Objective => 2,
        };
        let conflicts = if self.case == Case::Chain { 4095 } else { 0 };
        CandidateSelectionProblemShape {
            item_count: n,
            candidate_count: n * 2,
            cost_count: if self.case == Case::Objective { 2 } else { 0 },
            tuple_cost_count: usize::from(self.case == Case::Objective),
            conflict_count: conflicts,
            domain_histogram: vec![0, 0, n],
            min_domain_width: 2,
            max_domain_width: 2,
            cartesian_product: (self.case == Case::Objective).then_some(4),
            self_conflict_count: 0,
            same_item_redundant_conflict_count: 0,
            cross_item_conflict_count: conflicts,
            cross_item_component_sizes: if self.case == Case::Chain {
                vec![n]
            } else {
                vec![1; n]
            },
        }
    }
}

fn item_id(case: Case, ordinal: u32) -> String {
    if case == Case::Objective {
        if ordinal == 0 {
            "left".to_owned()
        } else {
            "right".to_owned()
        }
    } else {
        format!("item-{ordinal:04}")
    }
}
const fn candidate_id(case: Case, ordinal: u32) -> &'static str {
    match (case, ordinal) {
        (Case::Objective, 0) => "0",
        (Case::Objective, _) => "1",
        (_, 0) => "a",
        (_, _) => "b",
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn all_fixture_shapes_and_scores_are_real_public_results() {
        use super::{Case, Fixture};
        for case in [Case::Isolates, Case::Chain, Case::Objective] {
            for active in [false, true] {
                Fixture::new(case, active)
                    .check()
                    .expect("whole public fixture agrees");
            }
        }
    }
    #[test]
    fn missing_key_retains_actual_owner_count() {
        use super::{Case, Fixture};
        let fixture = Fixture::new(Case::Objective, true);
        let empty = constraint_solver_core::CandidateSelectionProblem::new("empty-owner");
        let index =
            super::CandidateSelectionIndex::new(&empty).expect("empty actual owner admitted");
        let cause = fixture
            .keys(&index)
            .expect_err("keys cannot precede owner issuance");
        let wire = serde_json::to_value(cause).expect("whole key failure serializes");
        assert_eq!(
            wire["Key"]["item_count"], 0_u64,
            "actual owner count survives"
        );
        assert_eq!(
            wire["Key"]["item_ordinal"], 0_u32,
            "requested ordinal survives"
        );
    }
    #[test]
    fn whole_validation_cause_survives_fixture_envelope() {
        let problem = constraint_solver_core::CandidateSelectionProblem::new("");
        let cause = super::CandidateSelectionIndex::new(&problem)
            .expect_err("invalid actual model refuses");
        let whole = serde_json::to_value(&cause).expect("original cause serializes");
        let envelope = serde_json::to_value(super::FixtureFailure::Validation(Box::new(cause)))
            .expect("whole envelope serializes");
        assert_eq!(
            envelope["Validation"], whole,
            "no cause operand projected away"
        );
    }
    #[test]
    fn candidate_dense_active_inactive_and_generation_wrap_use_same_actual_owner() {
        use super::{Case, Fixture};
        let active = Fixture::new(Case::Objective, true);
        let inactive = Fixture::new(Case::Objective, false);
        let index =
            super::CandidateSelectionIndex::new(&active.problem).expect("actual objective owner");
        let mut membership = [0; 4];
        let mut generation = u32::MAX;
        let mut tuples = Vec::with_capacity(1);
        for (fixture, expected, expected_tuples) in
            [(&active, 12, 1), (&inactive, 0, 0), (&active, 12, 1)]
        {
            let keys = fixture.keys(&index).expect("actual owner issues keys");
            let score = index
                .dense_objective_score(&keys, &mut membership, &mut generation, &mut tuples)
                .expect("actual borrowed score");
            assert_eq!(score.score(), expected, "whole active/inactive objective");
            assert_eq!(
                score.active_tuple_indices().len(),
                expected_tuples,
                "actual tuple activation"
            );
            assert_eq!(score.selected(), keys.as_slice(), "same issued selection");
        }
    }
}

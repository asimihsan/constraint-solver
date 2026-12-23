// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use crate::{
    CandidateCost, CandidateCostSource, CandidateRef, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionProblem, CandidateSelectionValidationCause,
    CandidateTupleCost,
};

use super::CandidateSelectionIndex;

fn pair_problem(tuple: CandidateTupleCost) -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("dense-objective")
        .with_item(CandidateSelectionItem::new(
            "left",
            ["left-0", "left-1"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ))
        .with_item(CandidateSelectionItem::new(
            "right",
            ["right-0", "right-1"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ))
        .with_tuple_cost(tuple)
}

fn tuple(value: i64) -> CandidateTupleCost {
    CandidateTupleCost::builder()
        .candidates([
            CandidateRef::new("left", "left-0"),
            CandidateRef::new("right", "right-0"),
        ])
        .feature("dense-tuple")
        .weight(1)
        .value(value)
        .description("dense tuple")
        .sources([CandidateCostSource::new("dense-objective-test")])
        .build()
}

fn tuple_with_feature(feature: &str, value: i64) -> CandidateTupleCost {
    CandidateTupleCost::builder()
        .candidates([
            CandidateRef::new("left", "left-0"),
            CandidateRef::new("right", "right-0"),
        ])
        .feature(feature)
        .weight(1)
        .value(value)
        .description("dense tuple variant")
        .sources([CandidateCostSource::new("dense-objective-test")])
        .build()
}

#[test]
fn dense_score_counts_only_active_tuples() {
    let problem = pair_problem(tuple(7));
    let index = CandidateSelectionIndex::new(&problem).expect("valid index");
    let left = index.item_key_by_str("left").expect("left");
    let right = index.item_key_by_str("right").expect("right");
    let active = [
        index
            .candidate_key_by_str("left", "left-0")
            .expect("active left"),
        index
            .candidate_key_by_str("right", "right-0")
            .expect("active right"),
    ];
    let inactive = [
        index
            .canonical_candidate_key_at(left, 0)
            .expect("canonical left"),
        index
            .canonical_candidate_key_at(right, 1)
            .expect("inactive right"),
    ];
    let mut active_tuple_indices = Vec::new();
    let mut selected_membership = vec![0_u32; index.stats().candidate_count];
    let mut membership_generation = 0_u32;
    let active_evaluation = index
        .dense_objective_score(
            &active,
            &mut selected_membership,
            &mut membership_generation,
            &mut active_tuple_indices,
        )
        .expect("active tuple evaluates");
    assert_eq!(active_evaluation.score(), 7);
    assert_eq!(active_evaluation.active_tuple_indices(), [0]);
    let inactive_evaluation = index
        .dense_objective_score(
            &inactive,
            &mut selected_membership,
            &mut membership_generation,
            &mut active_tuple_indices,
        )
        .expect("inactive tuple evaluates");
    assert_eq!(inactive_evaluation.score(), 0);
    assert_eq!(
        inactive_evaluation.active_tuple_indices(),
        Vec::<usize>::new()
    );
    assert_eq!(active_tuple_indices, Vec::<usize>::new());
}

#[test]
fn public_index_rejects_objective_overflow_before_dense_evaluation() {
    let problem = pair_problem(tuple(1))
        .with_cost(CandidateCost::new(
            CandidateRef::new("left", "left-0"),
            "overflow-left",
            1,
            i64::MAX,
            "left overflow",
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("right", "right-0"),
            "overflow-right",
            1,
            i64::MAX,
            "right overflow",
        ));
    let error = CandidateSelectionIndex::new(&problem)
        .expect_err("public index construction must reject overflowing bounds");
    assert_eq!(
        error.validation_cause(),
        &CandidateSelectionValidationCause::ObjectiveOverflow
    );
}

#[test]
fn evaluated_selection_rejects_cross_index_even_for_same_total() {
    let first = CandidateSelectionIndex::new(&pair_problem(tuple(7))).expect("first index");
    let second_problem = pair_problem(tuple_with_feature("dense-first", 3))
        .with_tuple_cost(tuple_with_feature("dense-second", 4));
    let second = CandidateSelectionIndex::new(&second_problem).expect("second index");
    let selected = [
        first.candidate_key_by_str("left", "left-0").expect("left"),
        first
            .candidate_key_by_str("right", "right-0")
            .expect("right"),
    ];
    let mut membership = vec![0_u32; first.stats().candidate_count];
    let mut membership_generation = 0_u32;
    let mut active = Vec::new();
    let evaluation = first
        .dense_objective_score(
            &selected,
            &mut membership,
            &mut membership_generation,
            &mut active,
        )
        .expect("first evaluation")
        .snapshot();
    assert_eq!(evaluation.score(), 7);
    let error = second
        .materialize_evaluated_selection(&evaluation)
        .expect_err("an evaluation cannot cross index ownership");
    assert_eq!(
        error.validation_cause(),
        &CandidateSelectionValidationCause::DenseEvaluationOwnerMismatch
    );
}

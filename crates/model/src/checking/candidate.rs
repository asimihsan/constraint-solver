// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent candidate-selection assignment checker.

use crate::{
    CandidateRef, CandidateSelectionAssignment, CandidateSelectionProblem, EvaluationStatus,
    candidate_selection::backend_index::CandidateSelectionIndex,
};

use super::{
    AssignmentCheckReport, AssignmentId, CheckFailure, CheckFailureKind, CheckInvariant,
    CheckTarget,
};

/// Independently checks a candidate-selection assignment.
#[must_use]
pub fn check_candidate_selection_assignment(
    problem: &CandidateSelectionProblem,
    assignment: &CandidateSelectionAssignment,
    assignment_id: impl Into<AssignmentId>,
) -> AssignmentCheckReport {
    let target = CheckTarget::candidate(problem, assignment_id.into());
    let mut failures = Vec::new();
    let maybe_index = match CandidateSelectionIndex::new(problem) {
        Ok(index) => Some(index),
        Err(error) => {
            failures.push(CheckFailure::new(
                &target,
                CheckFailureKind::InvalidProblem,
                CheckInvariant::ProblemValid,
                error.to_string(),
            ));
            None
        }
    };
    if let Some(candidate_index) = maybe_index.as_ref() {
        push_indexed_candidate_assignment_failures(
            candidate_index,
            assignment,
            &target,
            &mut failures,
        );
        push_candidate_conflict_failures(candidate_index, assignment, &target, &mut failures);
    } else {
        push_public_candidate_assignment_failures(problem, assignment, &target, &mut failures);
    }
    let score = if failures.is_empty() {
        maybe_index.as_ref().and_then(|candidate_index| {
            match candidate_index.score_assignment(assignment) {
                Ok(score) => Some(score.evaluated(EvaluationStatus::ModelFeasible)),
                Err(error) => {
                    failures.push(CheckFailure::new(
                        &target,
                        CheckFailureKind::InvalidProblem,
                        CheckInvariant::ProblemValid,
                        error.to_string(),
                    ));
                    None
                }
            }
        })
    } else {
        None
    };
    AssignmentCheckReport::new(target, score, failures)
}

fn push_indexed_candidate_assignment_failures(
    index: &CandidateSelectionIndex,
    assignment: &CandidateSelectionAssignment,
    target: &CheckTarget,
    failures: &mut Vec<CheckFailure>,
) {
    for item in index.item_keys() {
        let item_id = index.item_id(item);
        match assignment.get(item_id) {
            Some(candidate) if index.candidate_key_by_str(item_id, candidate).is_none() => {
                failures.push(
                    CheckFailure::new(
                        target,
                        CheckFailureKind::InvalidAssignedValue,
                        CheckInvariant::KnownCandidateChoice,
                        format!("item {item_id} selects unknown candidate {candidate}"),
                    )
                    .with_entities(vec![item_id.clone()])
                    .with_candidate_refs(vec![CandidateRef::new(
                        item_id.clone(),
                        candidate.clone(),
                    )]),
                );
            }
            Some(_) => {}
            None => failures.push(
                CheckFailure::new(
                    target,
                    CheckFailureKind::MissingAssignment,
                    CheckInvariant::CompleteAssignment,
                    format!("item {item_id} is missing from assignment"),
                )
                .with_entities(vec![item_id.clone()]),
            ),
        }
    }
    for item in assignment.choices.keys() {
        if !index.contains_item(item) {
            failures.push(
                CheckFailure::new(
                    target,
                    CheckFailureKind::UnknownAssignmentEntity,
                    CheckInvariant::KnownAssignmentEntity,
                    format!("assignment contains unknown item {item}"),
                )
                .with_entities(vec![item.clone()]),
            );
        }
    }
}

fn push_public_candidate_assignment_failures(
    problem: &CandidateSelectionProblem,
    assignment: &CandidateSelectionAssignment,
    target: &CheckTarget,
    failures: &mut Vec<CheckFailure>,
) {
    for item in &problem.items {
        match assignment.get(&item.id) {
            Some(candidate)
                if !item
                    .candidates
                    .iter()
                    .any(|known_candidate| known_candidate.id == *candidate) =>
            {
                failures.push(
                    CheckFailure::new(
                        target,
                        CheckFailureKind::InvalidAssignedValue,
                        CheckInvariant::KnownCandidateChoice,
                        format!("item {} selects unknown candidate {candidate}", item.id),
                    )
                    .with_entities(vec![item.id.clone()])
                    .with_candidate_refs(vec![CandidateRef::new(
                        item.id.clone(),
                        candidate.clone(),
                    )]),
                );
            }
            Some(_) => {}
            None => failures.push(
                CheckFailure::new(
                    target,
                    CheckFailureKind::MissingAssignment,
                    CheckInvariant::CompleteAssignment,
                    format!("item {} is missing from assignment", item.id),
                )
                .with_entities(vec![item.id.clone()]),
            ),
        }
    }
    for item in assignment.choices.keys() {
        if !problem
            .items
            .iter()
            .any(|known_item| known_item.id == *item)
        {
            failures.push(
                CheckFailure::new(
                    target,
                    CheckFailureKind::UnknownAssignmentEntity,
                    CheckInvariant::KnownAssignmentEntity,
                    format!("assignment contains unknown item {item}"),
                )
                .with_entities(vec![item.clone()]),
            );
        }
    }
}

fn push_candidate_conflict_failures(
    index: &CandidateSelectionIndex,
    assignment: &CandidateSelectionAssignment,
    target: &CheckTarget,
    failures: &mut Vec<CheckFailure>,
) {
    for conflict in index.violated_conflicts_for_assignment(assignment) {
        failures.push(
            CheckFailure::new(
                target,
                CheckFailureKind::ConstraintViolation,
                CheckInvariant::CandidateConflict,
                "selected candidates violate a hard conflict",
            )
            .with_candidate_refs(vec![
                index.candidate_ref(conflict.left()),
                index.candidate_ref(conflict.right()),
            ]),
        );
    }
}

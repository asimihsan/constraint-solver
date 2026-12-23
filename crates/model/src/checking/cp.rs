// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent finite-domain CP assignment checker.

use std::collections::{BTreeMap, BTreeSet};

use crate::{CpAssignment, CpConstraint, CpModel, EntityId, EvaluationStatus};

use super::{
    AssignmentCheckReport, AssignmentId, CheckFailure, CheckFailureKind, CheckInvariant,
    CheckTarget,
};

/// Independently checks a finite-domain CP assignment.
#[must_use]
pub fn check_cp_assignment(
    model: &CpModel,
    assignment: &CpAssignment,
    assignment_id: impl Into<AssignmentId>,
) -> AssignmentCheckReport {
    let target = CheckTarget::cp(model, assignment_id.into());
    let variables = cp_variable_domains(model);
    let mut failures = Vec::new();
    if let Err(error) = model.validate() {
        failures.push(CheckFailure::new(
            &target,
            CheckFailureKind::InvalidProblem,
            CheckInvariant::ProblemValid,
            error.to_string(),
        ));
    }
    push_cp_assignment_failures(model, assignment, &target, &variables, &mut failures);
    push_cp_constraint_failures(model, assignment, &target, &mut failures);
    let score = if failures.is_empty() {
        match model.score_assignment(assignment) {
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
    } else {
        None
    };
    AssignmentCheckReport::new(target, score, failures)
}

/// Borrows each variable's id and raw domain slice; membership checks scan
/// the slice directly instead of re-collecting every domain into an owned
/// set per checked assignment.
fn cp_variable_domains(model: &CpModel) -> BTreeMap<&EntityId, &[i64]> {
    model
        .variables
        .iter()
        .map(|variable| (&variable.id, variable.domain.as_slice()))
        .collect()
}

fn push_cp_assignment_failures(
    model: &CpModel,
    assignment: &CpAssignment,
    target: &CheckTarget,
    domains: &BTreeMap<&EntityId, &[i64]>,
    failures: &mut Vec<CheckFailure>,
) {
    for variable in &model.variables {
        let Some(domain) = domains.get(&variable.id) else {
            continue;
        };
        match assignment.get(&variable.id) {
            Some(value) if !domain.contains(&value) => {
                failures.push(
                    CheckFailure::new(
                        target,
                        CheckFailureKind::InvalidAssignedValue,
                        CheckInvariant::DomainMembership,
                        format!(
                            "variable {} assigned value {value} outside domain",
                            variable.id
                        ),
                    )
                    .with_entities(vec![variable.id.clone()]),
                );
            }
            Some(_) => {}
            None => failures.push(
                CheckFailure::new(
                    target,
                    CheckFailureKind::MissingAssignment,
                    CheckInvariant::CompleteAssignment,
                    format!("variable {} is missing from assignment", variable.id),
                )
                .with_entities(vec![variable.id.clone()]),
            ),
        }
    }
    for variable in assignment.values.keys() {
        if !domains.contains_key(variable) {
            failures.push(
                CheckFailure::new(
                    target,
                    CheckFailureKind::UnknownAssignmentEntity,
                    CheckInvariant::KnownAssignmentEntity,
                    format!("assignment contains unknown variable {variable}"),
                )
                .with_entities(vec![variable.clone()]),
            );
        }
    }
}

fn push_cp_constraint_failures(
    model: &CpModel,
    assignment: &CpAssignment,
    target: &CheckTarget,
    failures: &mut Vec<CheckFailure>,
) {
    for constraint in &model.constraints {
        match constraint {
            CpConstraint::AllDifferent { variables } => {
                let mut seen = BTreeSet::new();
                if variables.iter().any(|variable| {
                    assignment
                        .get(variable)
                        .is_none_or(|value| !seen.insert(value))
                }) {
                    failures.push(
                        CheckFailure::new(
                            target,
                            CheckFailureKind::ConstraintViolation,
                            CheckInvariant::AllDifferent,
                            "all-different constraint is violated",
                        )
                        .with_entities(variables.clone()),
                    );
                }
            }
            CpConstraint::EqualsConstant { variable, value } => {
                if assignment.get(variable) != Some(*value) {
                    failures.push(
                        CheckFailure::new(
                            target,
                            CheckFailureKind::ConstraintViolation,
                            CheckInvariant::EqualsConstant,
                            format!("variable {variable} does not equal required value {value}"),
                        )
                        .with_entities(vec![variable.clone()]),
                    );
                }
            }
            CpConstraint::NotEqual { left, right } => {
                if assignment
                    .get(left)
                    .zip(assignment.get(right))
                    .is_none_or(|(left_value, right_value)| left_value == right_value)
                {
                    failures.push(
                        CheckFailure::new(
                            target,
                            CheckFailureKind::ConstraintViolation,
                            CheckInvariant::NotEqual,
                            format!("variables {left} and {right} are not distinct"),
                        )
                        .with_entities(vec![left.clone(), right.clone()]),
                    );
                }
            }
        }
    }
}

// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::collections::BTreeSet;

use super::{CpAssignment, CpConstraint, CpModel, CpModelValidationError, CpObjectiveTerm};
use crate::{EntityId, MultiLevelScore, ScoreSchema};

pub(in crate::exact) fn validate_model(model: &CpModel) -> Result<(), CpModelValidationError> {
    let mut variable_ids = BTreeSet::new();
    for variable in &model.variables {
        if !variable_ids.insert(variable.id.clone()) {
            return Err(CpModelValidationError::new(format!(
                "duplicate variable {}",
                variable.id
            )));
        }
        if variable.domain.is_empty() {
            return Err(CpModelValidationError::new(format!(
                "variable {} has an empty domain",
                variable.id
            )));
        }
    }
    for constraint in &model.constraints {
        if let Some(missing) = missing_constraint_variable(constraint, &variable_ids) {
            return Err(CpModelValidationError::new(format!(
                "constraint references missing variable {missing}"
            )));
        }
    }
    for objective_term in &model.objective_terms {
        if let Some(error) = objective_term_error(objective_term, &variable_ids) {
            return Err(CpModelValidationError::new(error));
        }
    }
    Ok(())
}

pub(in crate::exact) fn constraints_hold(model: &CpModel, assignment: &CpAssignment) -> bool {
    model
        .constraints
        .iter()
        .all(|constraint| constraint_holds(constraint, assignment))
}

pub(in crate::exact) fn objective_schema() -> Result<ScoreSchema, CpModelValidationError> {
    ScoreSchema::new(
        "constraint-solver:finite-domain-objective",
        1,
        ["violations", "objective"],
    )
    .map_err(|error| CpModelValidationError::new(error.to_string()))
}

pub(in crate::exact) fn objective_score(
    model: &CpModel,
    assignment: &CpAssignment,
    schema: ScoreSchema,
) -> Result<MultiLevelScore, CpModelValidationError> {
    let mut objective = 0_i64;
    for term in &model.objective_terms {
        if let Some(contribution) = objective_score_term(term, assignment)? {
            objective = objective.checked_add(contribution).ok_or_else(|| {
                CpModelValidationError::new("CP objective overflows i64".to_owned())
            })?;
        }
    }
    MultiLevelScore::from_values(schema, [0, objective])
        .map_err(|error| CpModelValidationError::new(error.to_string()))
}

fn objective_term_error(
    objective_term: &CpObjectiveTerm,
    variable_ids: &BTreeSet<EntityId>,
) -> Option<String> {
    match objective_term {
        CpObjectiveTerm::MinimizeAbs {
            variable,
            weight,
            feature,
            ..
        } => {
            if variable_ids.contains(variable) {
                (*weight < 0).then_some(format!(
                    "objective term {feature} has negative weight {weight}"
                ))
            } else {
                Some(format!("objective references missing variable {variable}"))
            }
        }
    }
}

fn missing_constraint_variable(
    constraint: &CpConstraint,
    variable_ids: &BTreeSet<EntityId>,
) -> Option<EntityId> {
    match constraint {
        CpConstraint::AllDifferent { variables } => variables
            .iter()
            .find(|variable| !variable_ids.contains(*variable))
            .cloned(),
        CpConstraint::EqualsConstant { variable, .. } => {
            (!variable_ids.contains(variable)).then_some(variable.clone())
        }
        CpConstraint::NotEqual { left, right } => {
            if variable_ids.contains(left) {
                (!variable_ids.contains(right)).then_some(right.clone())
            } else {
                Some(left.clone())
            }
        }
    }
}

fn constraint_holds(constraint: &CpConstraint, assignment: &CpAssignment) -> bool {
    match constraint {
        CpConstraint::AllDifferent { variables } => all_different(variables, assignment),
        CpConstraint::EqualsConstant { variable, value } => assignment
            .get(variable)
            .is_some_and(|assigned_value| assigned_value == *value),
        CpConstraint::NotEqual { left, right } => assignment
            .get(left)
            .zip(assignment.get(right))
            .is_some_and(|(left_value, right_value)| left_value != right_value),
    }
}

fn all_different(variables: &[EntityId], assignment: &CpAssignment) -> bool {
    let mut seen = BTreeSet::new();
    for variable in variables {
        let Some(value) = assignment.get(variable) else {
            return false;
        };
        if !seen.insert(value) {
            return false;
        }
    }
    true
}

fn objective_score_term(
    term: &CpObjectiveTerm,
    assignment: &CpAssignment,
) -> Result<Option<i64>, CpModelValidationError> {
    match term {
        CpObjectiveTerm::MinimizeAbs {
            variable,
            target,
            weight,
            feature,
        } => assignment
            .get(variable)
            .map(|value| {
                let distance = abs_diff_i64(value, *target)?;
                weight.checked_mul(distance).ok_or_else(|| {
                    CpModelValidationError::new(format!("objective term {feature} overflows i64"))
                })
            })
            .transpose(),
    }
}

fn abs_diff_i64(left: i64, right: i64) -> Result<i64, CpModelValidationError> {
    crate::model::objective_support::checked_abs_distance(left, right).ok_or_else(|| {
        CpModelValidationError::new("absolute objective distance exceeds i64".to_owned())
    })
}

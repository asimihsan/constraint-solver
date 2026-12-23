// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exact finite-domain model translation for the Pumpkin backend.

#![allow(
    clippy::field_scoped_visibility_modifiers,
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "rustfmt rewrites pub(in crate) to pub(crate), while plain pub would leak private-module helpers"
)]

use std::collections::BTreeMap;

use constraint_solver_core::{
    BackendEncodingKind, BackendEncodingMetric, BackendEvidence, CpAssignment, CpConstraint,
    CpModel, EntityId,
};
use pumpkin_constraints::{absolute, all_different, binary_not_equals, equals, negative_table};
use pumpkin_core::{
    Solver,
    proof::ConstraintTag,
    results::ProblemSolution,
    variables::{DomainId, TransformableVariable as _},
};

use crate::candidate_selection::BACKEND_SLOT;
use crate::exact_encoding;
use crate::exact_encoding::{
    ExactValueEncodingKind, ExactVariableEncoding, analyze_exact_domain_encodings,
    analyze_exact_objective_limits, native_objective_domains,
};
use crate::runtime::{TranslationFailure, i32_value, new_solver, post};

pub(crate) type VariableMap = BTreeMap<EntityId, DomainId>;
pub(crate) type DomainEncodingMap = BTreeMap<EntityId, ExactVariableEncoding>;

#[derive(Debug)]
pub(crate) struct PumpkinModel {
    pub(crate) solver: Solver,
    pub(crate) objective: Option<DomainId>,
    pub(crate) evidence: Vec<BackendEvidence>,
    pub(crate) variables: VariableMap,
    pub(crate) domain_encodings: DomainEncodingMap,
}

impl PumpkinModel {
    pub(crate) fn translate(model: &CpModel) -> Result<Self, TranslationFailure> {
        model
            .validate()
            .map_err(|error| TranslationFailure::unsupported(error.to_string()))?;
        Self::translate_validated(model)
    }

    pub(crate) fn translate_validated(model: &CpModel) -> Result<Self, TranslationFailure> {
        let mut solver = new_solver();
        let domain_analysis = analyze_exact_domain_encodings(model);
        if let Some(issue) = domain_analysis.issues.first() {
            return Err(TranslationFailure::unsupported(issue.message()));
        }
        let uses_dense_value_codes = domain_analysis.uses_dense_value_codes;
        let domain_encodings = domain_analysis.variables;
        let variables = add_variables(&mut solver, &domain_encodings)?;
        add_constraints(&mut solver, model, &variables, &domain_encodings)?;
        let objective_encoding = add_objective(&mut solver, model, &variables, &domain_encodings)?;
        let objective = objective_encoding.objective;
        let mut evidence = vec![
            BackendEvidence::EncodingMetric {
                backend: BACKEND_SLOT,
                metric: BackendEncodingMetric::Variables,
                count: variables.len(),
            },
            BackendEvidence::EncodingMetric {
                backend: BACKEND_SLOT,
                metric: BackendEncodingMetric::Constraints,
                count: model.constraints.len(),
            },
            BackendEvidence::ObjectivePresence {
                backend: BACKEND_SLOT,
                present: objective.is_some(),
            },
            BackendEvidence::EncodingKind {
                backend: BACKEND_SLOT,
                kind: if uses_dense_value_codes {
                    BackendEncodingKind::DenseValueCodes
                } else {
                    BackendEncodingKind::NativeI32
                },
            },
            BackendEvidence::AssignmentsVisitedUnavailable {
                backend: BACKEND_SLOT,
            },
        ];
        if let Some(quantization) = objective_encoding.quantization {
            evidence.push(quantization);
        }
        Ok(Self {
            solver,
            objective,
            evidence,
            variables,
            domain_encodings,
        })
    }
}

pub(crate) fn assignment_from_solution(
    solution: impl ProblemSolution,
    variables: &VariableMap,
    domain_encodings: &DomainEncodingMap,
) -> Result<CpAssignment, TranslationFailure> {
    let mut assignment = CpAssignment::default();
    for (id, variable) in variables {
        let solver_value = solution.get_integer_value(*variable);
        let Some(encoding) = domain_encodings.get(id) else {
            return Err(TranslationFailure::unsupported(format!(
                "missing domain encoding for Pumpkin variable {id}"
            )));
        };
        let Some(public_value) = encoding.public_value_for_solver_value(solver_value) else {
            return Err(TranslationFailure::unsupported(format!(
                "Pumpkin returned solver value {solver_value} outside encoded domain for {id}"
            )));
        };
        assignment.insert(id.clone(), public_value);
    }
    Ok(assignment)
}

fn add_variables(
    solver: &mut Solver,
    domain_encodings: &DomainEncodingMap,
) -> Result<VariableMap, TranslationFailure> {
    let mut variables = BTreeMap::new();
    for (id, encoding) in domain_encodings {
        let values = &encoding.solver_values;
        let Some((&lower, &upper)) = values.first().zip(values.last()) else {
            return Err(TranslationFailure::unsupported(format!(
                "variable {id} has no Pumpkin domain values"
            )));
        };
        let pumpkin_variable = if encoding.kind == ExactValueEncodingKind::NativeI32
            && exact_encoding::is_contiguous_domain(values)
        {
            solver.new_named_bounded_integer(lower, upper, id.as_str())
        } else {
            solver.new_named_sparse_integer(values.clone(), id.as_str())
        };
        variables.insert(id.clone(), pumpkin_variable);
    }
    Ok(variables)
}

fn add_constraints(
    solver: &mut Solver,
    model: &CpModel,
    variables: &VariableMap,
    domain_encodings: &DomainEncodingMap,
) -> Result<(), TranslationFailure> {
    for constraint in &model.constraints {
        match constraint {
            CpConstraint::AllDifferent { variables: ids } => {
                if ids.len() > 1 {
                    add_all_different(solver, ids, variables, domain_encodings)?;
                }
            }
            CpConstraint::EqualsConstant {
                variable: id,
                value,
            } => {
                let tag = solver.new_constraint_tag();
                post(
                    solver,
                    equals(
                        [variable(variables, id)?],
                        solver_value_for_public_value(domain_encodings, id, *value)?,
                        tag,
                    ),
                    "equals-constant",
                )?;
            }
            CpConstraint::NotEqual { left, right } => {
                let tag = solver.new_constraint_tag();
                post_public_not_equal(solver, left, right, variables, domain_encodings, tag)?;
            }
        }
    }
    Ok(())
}

fn add_all_different(
    solver: &mut Solver,
    ids: &[EntityId],
    variables: &VariableMap,
    domain_encodings: &DomainEncodingMap,
) -> Result<(), TranslationFailure> {
    let tag = solver.new_constraint_tag();
    if ids.iter().all(|id| {
        encoding(domain_encodings, id)
            .is_ok_and(|encoding| encoding.kind == ExactValueEncodingKind::NativeI32)
    }) {
        let pumpkin_variables = ids
            .iter()
            .map(|id| variable(variables, id))
            .collect::<Result<Vec<_>, _>>()?;
        post(
            solver,
            all_different(pumpkin_variables, tag),
            "all-different",
        )?;
    } else {
        post_pairwise_public_not_equal(solver, ids, variables, domain_encodings)?;
    }
    Ok(())
}

/// The encoded objective variable together with any declared approximation.
struct ObjectiveEncoding {
    objective: Option<DomainId>,
    quantization: Option<BackendEvidence>,
}

fn add_objective(
    solver: &mut Solver,
    model: &CpModel,
    variables: &VariableMap,
    domain_encodings: &DomainEncodingMap,
) -> Result<ObjectiveEncoding, TranslationFailure> {
    let mut weighted_terms = Vec::new();
    let objective_limits =
        analyze_exact_objective_limits(model, &native_objective_domains(domain_encodings));
    if let Some(issue) = objective_limits.issues.first() {
        return Err(TranslationFailure::unsupported(issue.message()));
    }
    for term in &objective_limits.terms {
        let id = &term.variable;
        let variable = variable(variables, id)?;
        let Some(offset) = term.target_i32.checked_neg() else {
            return Err(TranslationFailure::unsupported(format!(
                "objective target for {} cannot be i32::MIN",
                term.feature
            )));
        };
        let abs_var =
            solver.new_named_bounded_integer(0, term.abs_upper, format!("abs:{}", term.feature));
        let tag = solver.new_constraint_tag();
        post(
            solver,
            absolute(variable.offset(offset), abs_var, tag),
            "objective-absolute",
        )?;
        weighted_terms.push(abs_var.scaled(term.weight_i32));
    }
    if weighted_terms.is_empty() {
        return Ok(ObjectiveEncoding {
            objective: None,
            quantization: None,
        });
    }

    let total_bound_i32 = i32_value(objective_limits.total_bound, "objective upper bound")?;
    let objective = solver.new_named_bounded_integer(0, total_bound_i32, "objective:total");
    weighted_terms.push(objective.scaled(-1));
    let tag = solver.new_constraint_tag();
    post(solver, equals(weighted_terms, 0, tag), "objective-total")?;
    let quantization = (objective_limits.weight_quantum > 1).then(|| {
        BackendEvidence::ObjectiveWeightQuantization {
            backend: BACKEND_SLOT,
            weight_quantum: objective_limits.weight_quantum,
            absolute_error_bound: objective_limits.absolute_error_bound(),
        }
    });
    Ok(ObjectiveEncoding {
        objective: Some(objective),
        quantization,
    })
}

fn variable(variables: &VariableMap, id: &EntityId) -> Result<DomainId, TranslationFailure> {
    variables
        .get(id)
        .copied()
        .ok_or_else(|| TranslationFailure::unsupported(format!("missing variable {id}")))
}

fn encoding<'encoding>(
    domain_encodings: &'encoding DomainEncodingMap,
    id: &EntityId,
) -> Result<&'encoding ExactVariableEncoding, TranslationFailure> {
    domain_encodings
        .get(id)
        .ok_or_else(|| TranslationFailure::unsupported(format!("missing domain encoding {id}")))
}

fn solver_value_for_public_value(
    domain_encodings: &DomainEncodingMap,
    id: &EntityId,
    value: i64,
) -> Result<i32, TranslationFailure> {
    encoding(domain_encodings, id)?
        .solver_value_for_public_value(value)
        .ok_or_else(|| {
            TranslationFailure::infeasible(format!("constant {value} is outside domain for {id}"))
        })
}

fn post_pairwise_public_not_equal(
    solver: &mut Solver,
    ids: &[EntityId],
    variables: &VariableMap,
    domain_encodings: &DomainEncodingMap,
) -> Result<(), TranslationFailure> {
    for left_index in 0..ids.len() {
        for right_index in (left_index + 1)..ids.len() {
            let tag = solver.new_constraint_tag();
            post_public_not_equal(
                solver,
                &ids[left_index],
                &ids[right_index],
                variables,
                domain_encodings,
                tag,
            )?;
        }
    }
    Ok(())
}

fn post_public_not_equal(
    solver: &mut Solver,
    left: &EntityId,
    right: &EntityId,
    variables: &VariableMap,
    domain_encodings: &DomainEncodingMap,
    tag: ConstraintTag,
) -> Result<(), TranslationFailure> {
    let left_encoding = encoding(domain_encodings, left)?;
    let right_encoding = encoding(domain_encodings, right)?;
    if left_encoding.kind == ExactValueEncodingKind::NativeI32
        && right_encoding.kind == ExactValueEncodingKind::NativeI32
    {
        post(
            solver,
            binary_not_equals(variable(variables, left)?, variable(variables, right)?, tag),
            "not-equal",
        )?;
        return Ok(());
    }
    let conflicts = left_encoding.public_equal_conflicts(right_encoding);
    if conflicts.is_empty() {
        return Ok(());
    }
    post(
        solver,
        negative_table(
            [variable(variables, left)?, variable(variables, right)?],
            conflicts,
            tag,
        ),
        "not-equal",
    )
}

#[cfg(test)]
mod tests {
    use constraint_solver_core::{CpModel, CpVariable};
    use pumpkin_core::variables::{IntegerVariable, Literal};

    use super::*;

    #[derive(Clone, Copy, Debug)]
    struct FakeSolution {
        value: i32,
    }

    impl ProblemSolution for FakeSolution {
        fn num_domains(&self) -> usize {
            1
        }

        fn get_integer_value<Var: IntegerVariable>(&self, _variable: Var) -> i32 {
            self.value
        }

        fn get_literal_value(&self, _literal: Literal) -> bool {
            false
        }
    }

    #[test]
    fn assignment_decode_rejects_unmapped_solver_values() {
        let model = CpModel::new("decode-miss").with_variable(CpVariable::new("x", vec![100, 200]));
        let Ok(translated) = PumpkinModel::translate_validated(&model) else {
            panic!("valid tiny model should translate");
        };

        let error = assignment_from_solution(
            FakeSolution { value: 99 },
            &translated.variables,
            &translated.domain_encodings,
        )
        .expect_err("unmapped backend values should fail closed");

        let TranslationFailure::Unsupported(reason) = error else {
            panic!("decode misses should be unsupported diagnostics");
        };
        assert!(
            reason.contains("outside encoded domain"),
            "decode miss diagnostic should explain unmapped backend value"
        );
    }
}

// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Lowering from normalized model IR into existing backend-facing contracts.

use crate::{
    CandidateConflict, CandidateCost, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem, CandidateTupleCost, CpConstraint, CpModel, CpObjectiveTerm,
    CpVariable, EntityId,
};

use super::diagnostic::{ModelDiagnostic, ModelValidationError};
use super::ir::{ConstraintDecl, ModelIr, VariableDecl};
use super::lowering_types::{
    CandidateSelectionLowering, CandidateSelectionLoweringReport, CpLowering, CpLoweringReport,
    LoweringDiagnostic, LoweringDiagnosticKind, LoweringEvidence, LoweringTarget,
    UnsupportedLowering,
};
use super::maps::ModelSourceId;
use super::objective::ObjectiveDecl;
use super::objective_support::candidate_tuple_entity_ids;

const MAX_MATERIALIZED_DOMAIN_VALUES: i128 = 100_000;

#[expect(
    clippy::multiple_inherent_impl,
    reason = "Lowering methods live with lowering implementation rather than the core IR declarations."
)]
impl ModelIr {
    /// Lowers supported finite-domain declarations into the existing `CpModel`.
    pub fn lower_to_cp_model(&self) -> Result<CpLowering, UnsupportedLowering> {
        validate_for_lowering(self, LoweringTarget::FiniteDomainCp)?;
        self.lower_validated_to_cp_model()
    }

    pub(crate) fn lower_validated_to_cp_model(&self) -> Result<CpLowering, UnsupportedLowering> {
        let mut diagnostics = Vec::new();
        let mut model = CpModel::new(self.name.clone());

        if !self.choice_items.is_empty() {
            push_diagnostic(
                self,
                &mut diagnostics,
                mixed_kind(self),
                "choice items cannot lower to finite-domain CP in this slice",
                self.choice_items
                    .iter()
                    .map(|item| item.id.clone())
                    .collect(),
            );
        }

        for variable in &self.variables {
            if let Some(cp_variable) = lower_variable(self, variable, &mut diagnostics) {
                model = model.with_variable(cp_variable);
            }
        }
        for constraint in &self.constraints {
            collect_cp_constraint(self, constraint, &mut model, &mut diagnostics);
        }
        for objective in &self.objective_terms {
            collect_cp_objective(self, objective, &mut model, &mut diagnostics);
        }
        fail_if_diagnostics(self, LoweringTarget::FiniteDomainCp, diagnostics)?;
        Ok(CpLowering {
            report: CpLoweringReport {
                source_model: self.name.clone(),
                target: LoweringTarget::FiniteDomainCp,
                variable_count: model.variables.len(),
                constraint_count: model.constraints.len(),
                objective_term_count: model.objective_terms.len(),
                evidence: lowering_evidence(self, LoweringTarget::FiniteDomainCp),
            },
            model,
        })
    }

    /// Lowers supported choice declarations into `CandidateSelectionProblem`.
    pub fn lower_to_candidate_selection_problem(
        &self,
    ) -> Result<CandidateSelectionLowering, UnsupportedLowering> {
        validate_for_lowering(self, LoweringTarget::CandidateSelection)?;
        self.lower_validated_to_candidate_selection_problem()
    }

    pub(crate) fn lower_validated_to_candidate_selection_problem(
        &self,
    ) -> Result<CandidateSelectionLowering, UnsupportedLowering> {
        let mut diagnostics = Vec::new();
        let mut problem = CandidateSelectionProblem::new(self.name.clone());

        if !self.variables.is_empty() {
            push_diagnostic(
                self,
                &mut diagnostics,
                mixed_kind(self),
                "finite-domain variables cannot lower to candidate selection",
                self.variables
                    .iter()
                    .map(|variable| variable.id().clone())
                    .collect(),
            );
        }

        for item in &self.choice_items {
            let candidates = item
                .candidates
                .iter()
                .map(|candidate| CandidateSelectionCandidate::new(candidate.id.clone()))
                .collect();
            problem = problem.with_item(CandidateSelectionItem::new(item.id.clone(), candidates));
        }
        for constraint in &self.constraints {
            collect_candidate_constraint(self, constraint, &mut problem, &mut diagnostics);
        }
        for objective in &self.objective_terms {
            collect_candidate_objective(self, objective, &mut problem, &mut diagnostics);
        }
        fail_if_diagnostics(self, LoweringTarget::CandidateSelection, diagnostics)?;
        Ok(CandidateSelectionLowering {
            report: CandidateSelectionLoweringReport {
                source_model: self.name.clone(),
                target: LoweringTarget::CandidateSelection,
                item_count: problem.items.len(),
                conflict_count: problem.conflicts.len(),
                cost_count: problem.costs.len(),
                tuple_cost_count: problem.tuple_costs.len(),
                evidence: lowering_evidence(self, LoweringTarget::CandidateSelection),
            },
            problem,
        })
    }
}

fn validate_for_lowering(
    model: &ModelIr,
    target: LoweringTarget,
) -> Result<(), UnsupportedLowering> {
    match model.validate() {
        Ok(()) => Ok(()),
        Err(error) => Err(invalid_model_error(model, target, error)),
    }
}

fn invalid_model_error(
    model: &ModelIr,
    target: LoweringTarget,
    error: ModelValidationError,
) -> UnsupportedLowering {
    let diagnostics = error
        .into_diagnostics()
        .into_iter()
        .map(model_diagnostic_to_lowering)
        .collect();
    UnsupportedLowering {
        model: model.name.clone(),
        target,
        diagnostics,
    }
}

fn model_diagnostic_to_lowering(diagnostic: ModelDiagnostic) -> LoweringDiagnostic {
    LoweringDiagnostic::new(
        LoweringDiagnosticKind::InvalidModel,
        diagnostic.message,
        diagnostic.source_ids,
        diagnostic.entity_ids,
    )
}

fn lower_variable(
    model: &ModelIr,
    variable: &VariableDecl,
    diagnostics: &mut Vec<LoweringDiagnostic>,
) -> Option<CpVariable> {
    let id = variable.id().clone();
    match variable {
        VariableDecl::Bool { .. } => Some(CpVariable::new(id, vec![0, 1])),
        VariableDecl::BoundedInteger { lower, upper, .. } => {
            if let Some(domain) = materialize_bounded_domain(*lower, *upper) {
                Some(CpVariable::new(id, domain))
            } else {
                push_diagnostic(
                    model,
                    diagnostics,
                    LoweringDiagnosticKind::UnsafeDomainMaterialization,
                    format!("variable {id} bounded domain is too large to materialize"),
                    vec![id],
                );
                None
            }
        }
        VariableDecl::EnumeratedInteger { values, .. } => Some(CpVariable::new(id, values.clone())),
    }
}

fn collect_cp_constraint(
    model: &ModelIr,
    constraint: &ConstraintDecl,
    cp_model: &mut CpModel,
    diagnostics: &mut Vec<LoweringDiagnostic>,
) {
    match constraint {
        ConstraintDecl::AllDifferent { variables } => {
            cp_model.constraints.push(CpConstraint::AllDifferent {
                variables: variables.clone(),
            });
        }
        ConstraintDecl::EqualsConstant { variable, value } => {
            cp_model.constraints.push(CpConstraint::EqualsConstant {
                variable: variable.clone(),
                value: *value,
            });
        }
        ConstraintDecl::NotEqual { left, right } => {
            cp_model.constraints.push(CpConstraint::NotEqual {
                left: left.clone(),
                right: right.clone(),
            });
        }
        ConstraintDecl::HardGroup { constraints, .. } => {
            for child in constraints {
                collect_cp_constraint(model, child, cp_model, diagnostics);
            }
        }
        ConstraintDecl::ExactOne { item } => push_diagnostic(
            model,
            diagnostics,
            LoweringDiagnosticKind::UnsupportedFeature,
            format!("exact-one choice {item} is unsupported by finite-domain CP lowering"),
            vec![item.clone()],
        ),
        ConstraintDecl::ForbiddenPair { left, right } => push_diagnostic(
            model,
            diagnostics,
            LoweringDiagnosticKind::UnsupportedFeature,
            format!(
                "forbidden pair {left:?} / {right:?} is unsupported by finite-domain CP lowering"
            ),
            vec![
                left.item.clone(),
                left.candidate.clone(),
                right.item.clone(),
                right.candidate.clone(),
            ],
        ),
    }
}

fn collect_cp_objective(
    model: &ModelIr,
    objective: &ObjectiveDecl,
    cp_model: &mut CpModel,
    diagnostics: &mut Vec<LoweringDiagnostic>,
) {
    match objective {
        ObjectiveDecl::MinimizeAbs {
            variable,
            target,
            weight,
            feature,
            ..
        } => {
            cp_model.objective_terms.push(CpObjectiveTerm::MinimizeAbs {
                variable: variable.clone(),
                target: *target,
                weight: *weight,
                feature: feature.clone(),
            });
        }
        ObjectiveDecl::CandidateCost { candidate, .. } => push_diagnostic(
            model,
            diagnostics,
            LoweringDiagnosticKind::UnsupportedFeature,
            format!(
                "candidate cost {}:{} is unsupported by finite-domain CP lowering",
                candidate.item, candidate.candidate
            ),
            vec![candidate.item.clone(), candidate.candidate.clone()],
        ),
        ObjectiveDecl::CandidateTupleCost { candidates, .. } => push_diagnostic(
            model,
            diagnostics,
            LoweringDiagnosticKind::UnsupportedFeature,
            "candidate tuple cost is unsupported by finite-domain CP lowering",
            candidate_tuple_entity_ids(candidates),
        ),
        ObjectiveDecl::Unsupported { feature, reason } => push_diagnostic(
            model,
            diagnostics,
            LoweringDiagnosticKind::UnsupportedFeature,
            format!("unsupported objective {feature}: {reason}"),
            Vec::new(),
        ),
    }
}

fn collect_candidate_constraint(
    model: &ModelIr,
    constraint: &ConstraintDecl,
    problem: &mut CandidateSelectionProblem,
    diagnostics: &mut Vec<LoweringDiagnostic>,
) {
    match constraint {
        ConstraintDecl::ExactOne { .. } => {}
        ConstraintDecl::ForbiddenPair { left, right } => {
            problem
                .conflicts
                .push(CandidateConflict::new(left.clone(), right.clone()));
        }
        ConstraintDecl::HardGroup { constraints, .. } => {
            for child in constraints {
                collect_candidate_constraint(model, child, problem, diagnostics);
            }
        }
        ConstraintDecl::AllDifferent { variables } => push_diagnostic(
            model,
            diagnostics,
            LoweringDiagnosticKind::UnsupportedFeature,
            "all-different is unsupported by candidate-selection lowering",
            variables.clone(),
        ),
        ConstraintDecl::EqualsConstant { variable, .. } => push_diagnostic(
            model,
            diagnostics,
            LoweringDiagnosticKind::UnsupportedFeature,
            format!(
                "equals-constant constraint on {variable} is unsupported by candidate-selection lowering"
            ),
            vec![variable.clone()],
        ),
        ConstraintDecl::NotEqual { left, right } => push_diagnostic(
            model,
            diagnostics,
            LoweringDiagnosticKind::UnsupportedFeature,
            format!(
                "not-equal constraint {left}/{right} is unsupported by candidate-selection lowering"
            ),
            vec![left.clone(), right.clone()],
        ),
    }
}

fn collect_candidate_objective(
    model: &ModelIr,
    objective: &ObjectiveDecl,
    problem: &mut CandidateSelectionProblem,
    diagnostics: &mut Vec<LoweringDiagnostic>,
) {
    match objective {
        ObjectiveDecl::CandidateCost {
            candidate,
            feature,
            weight,
            value,
            description,
            sources,
        } => {
            problem.costs.push(
                CandidateCost::new(
                    candidate.clone(),
                    feature.clone(),
                    *weight,
                    *value,
                    description.clone(),
                )
                .with_sources(sources.clone()),
            );
        }
        ObjectiveDecl::CandidateTupleCost {
            candidates,
            feature,
            weight,
            value,
            description,
            sources,
        } => {
            problem.tuple_costs.push(
                CandidateTupleCost::builder()
                    .candidates(candidates.clone())
                    .feature(feature.clone())
                    .weight(*weight)
                    .value(*value)
                    .description(description.clone())
                    .sources(sources.clone())
                    .build(),
            );
        }
        ObjectiveDecl::MinimizeAbs { variable, .. } => push_diagnostic(
            model,
            diagnostics,
            LoweringDiagnosticKind::UnsupportedFeature,
            format!(
                "minimize-abs objective on {variable} is unsupported by candidate-selection lowering"
            ),
            vec![variable.clone()],
        ),
        ObjectiveDecl::Unsupported { feature, reason } => push_diagnostic(
            model,
            diagnostics,
            LoweringDiagnosticKind::UnsupportedFeature,
            format!("unsupported objective {feature}: {reason}"),
            Vec::new(),
        ),
    }
}

fn materialize_bounded_domain(lower: i64, upper: i64) -> Option<Vec<i64>> {
    let len = i128::from(upper) - i128::from(lower) + 1;
    if !(1..=MAX_MATERIALIZED_DOMAIN_VALUES).contains(&len) {
        return None;
    }
    let mut values = Vec::with_capacity(usize::try_from(len).ok()?);
    values.extend(lower..=upper);
    Some(values)
}

fn fail_if_diagnostics(
    model: &ModelIr,
    target: LoweringTarget,
    mut diagnostics: Vec<LoweringDiagnostic>,
) -> Result<(), UnsupportedLowering> {
    diagnostics.sort();
    diagnostics.dedup();
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(UnsupportedLowering {
            model: model.name.clone(),
            target,
            diagnostics,
        })
    }
}

const fn mixed_kind(model: &ModelIr) -> LoweringDiagnosticKind {
    if model.variables.is_empty() || model.choice_items.is_empty() {
        LoweringDiagnosticKind::UnsupportedFeature
    } else {
        LoweringDiagnosticKind::UnsupportedMixedModel
    }
}

fn push_diagnostic(
    model: &ModelIr,
    diagnostics: &mut Vec<LoweringDiagnostic>,
    kind: LoweringDiagnosticKind,
    message: impl Into<String>,
    entity_ids: Vec<EntityId>,
) {
    diagnostics.push(LoweringDiagnostic::new(
        kind,
        message,
        source_ids_for(model, &entity_ids),
        entity_ids,
    ));
}

fn source_ids_for(model: &ModelIr, entity_ids: &[EntityId]) -> Vec<ModelSourceId> {
    model.source_map.source_ids_for_entities(entity_ids)
}

fn lowering_evidence(model: &ModelIr, target: LoweringTarget) -> Vec<LoweringEvidence> {
    let mut evidence = vec![LoweringEvidence::Lowered { target }];
    evidence.extend(
        model
            .numeric_evidence
            .iter()
            .cloned()
            .map(|numeric| LoweringEvidence::NumericEncoded { evidence: numeric }),
    );
    evidence
}

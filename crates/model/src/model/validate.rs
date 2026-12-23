// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Structured validation for normalized models.

#[path = "validate/objectives.rs"]
mod objectives;

use std::collections::{BTreeMap, BTreeSet};

use crate::{CandidateRef, EntityId, FeatureKey};

use super::diagnostic::{ModelDiagnostic, ModelDiagnosticKind, ModelValidationError};
use super::ir::{ChoiceItemDecl, ConstraintDecl, ModelIr, VariableDecl};
use super::maps::{ModelEntityRef, ModelSourceId};
use super::objective_bounds::validate_aggregate_objective_overflow;
use super::objective_support::{checked_abs_distance, domain_representatives};

pub(in crate::model) fn validate_model_ir(model: &ModelIr) -> Result<(), ModelValidationError> {
    let mut diagnostics = Vec::new();
    let mut context = ValidationContext::new(model);
    context.collect_declarations(&mut diagnostics);
    context.validate_constraints(&mut diagnostics);
    context.validate_objectives(&mut diagnostics);
    context.validate_maps(&mut diagnostics);
    diagnostics.sort();
    diagnostics.dedup();
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(ModelValidationError::new(diagnostics))
    }
}

struct ValidationContext<'model> {
    model: &'model ModelIr,
    variables: BTreeMap<EntityId, &'model VariableDecl>,
    choices: BTreeMap<EntityId, BTreeSet<EntityId>>,
    entity_ids: BTreeSet<EntityId>,
}

impl<'model> ValidationContext<'model> {
    const fn new(model: &'model ModelIr) -> Self {
        Self {
            model,
            variables: BTreeMap::new(),
            choices: BTreeMap::new(),
            entity_ids: BTreeSet::new(),
        }
    }

    fn collect_declarations(&mut self, diagnostics: &mut Vec<ModelDiagnostic>) {
        for variable in &self.model.variables {
            let id = variable.id().clone();
            self.insert_entity(id.clone(), diagnostics);
            if self.variables.insert(id.clone(), variable).is_some() {
                self.push(
                    diagnostics,
                    ModelDiagnosticKind::DuplicateId,
                    format!("duplicate variable {id}"),
                    vec![id],
                );
            }
            self.validate_variable(variable, diagnostics);
        }

        for item in &self.model.choice_items {
            self.collect_choice_item(item, diagnostics);
        }
    }

    fn collect_choice_item(
        &mut self,
        item: &'model ChoiceItemDecl,
        diagnostics: &mut Vec<ModelDiagnostic>,
    ) {
        self.insert_entity(item.id.clone(), diagnostics);
        if item.candidates.is_empty() {
            self.push(
                diagnostics,
                ModelDiagnosticKind::EmptyChoiceItem,
                format!("choice item {} has no candidates", item.id),
                vec![item.id.clone()],
            );
        }
        let mut candidates = BTreeSet::new();
        for candidate in &item.candidates {
            if !candidates.insert(candidate.id.clone()) {
                self.push(
                    diagnostics,
                    ModelDiagnosticKind::DuplicateCandidateId,
                    format!(
                        "choice item {} has duplicate candidate {}",
                        item.id, candidate.id
                    ),
                    vec![item.id.clone(), candidate.id.clone()],
                );
            }
        }
        if self.choices.insert(item.id.clone(), candidates).is_some() {
            self.push(
                diagnostics,
                ModelDiagnosticKind::DuplicateId,
                format!("duplicate choice item {}", item.id),
                vec![item.id.clone()],
            );
        }
    }

    fn insert_entity(&mut self, id: EntityId, diagnostics: &mut Vec<ModelDiagnostic>) {
        if !self.entity_ids.insert(id.clone()) {
            self.push(
                diagnostics,
                ModelDiagnosticKind::DuplicateId,
                format!("duplicate model entity {id}"),
                vec![id],
            );
        }
    }

    fn validate_variable(&self, variable: &VariableDecl, diagnostics: &mut Vec<ModelDiagnostic>) {
        match variable {
            VariableDecl::BoundedInteger { id, lower, upper } if lower > upper => {
                self.push(
                    diagnostics,
                    ModelDiagnosticKind::ImpossibleBounds,
                    format!("variable {id} has lower bound {lower} greater than upper {upper}"),
                    vec![id.clone()],
                );
            }
            VariableDecl::EnumeratedInteger { id, values } if values.is_empty() => {
                self.push(
                    diagnostics,
                    ModelDiagnosticKind::EmptyDomain,
                    format!("variable {id} has an empty domain"),
                    vec![id.clone()],
                );
            }
            VariableDecl::Bool { .. }
            | VariableDecl::BoundedInteger { .. }
            | VariableDecl::EnumeratedInteger { .. } => {}
        }
    }

    fn validate_constraints(&self, diagnostics: &mut Vec<ModelDiagnostic>) {
        for constraint in &self.model.constraints {
            self.validate_constraint(constraint, diagnostics);
        }
    }

    fn validate_constraint(
        &self,
        constraint: &ConstraintDecl,
        diagnostics: &mut Vec<ModelDiagnostic>,
    ) {
        match constraint {
            ConstraintDecl::AllDifferent { variables } => {
                for variable in variables {
                    self.validate_variable_ref(variable, diagnostics);
                }
            }
            ConstraintDecl::EqualsConstant { variable, .. } => {
                self.validate_variable_ref(variable, diagnostics);
            }
            ConstraintDecl::NotEqual { left, right } => {
                self.validate_variable_ref(left, diagnostics);
                self.validate_variable_ref(right, diagnostics);
            }
            ConstraintDecl::ExactOne { item } => {
                self.validate_choice_item_ref(item, diagnostics);
            }
            ConstraintDecl::ForbiddenPair { left, right } => {
                self.validate_candidate_ref(left, diagnostics);
                self.validate_candidate_ref(right, diagnostics);
            }
            ConstraintDecl::HardGroup { name, constraints } => {
                if name.trim().is_empty() || constraints.is_empty() {
                    self.push(
                        diagnostics,
                        ModelDiagnosticKind::EmptyHardGroup,
                        "hard constraint group must have a name and child constraints",
                        Vec::new(),
                    );
                }
                for child in constraints {
                    self.validate_constraint(child, diagnostics);
                }
            }
        }
    }

    fn validate_objectives(&self, diagnostics: &mut Vec<ModelDiagnostic>) {
        objectives::validate_objectives(self, diagnostics);
        validate_aggregate_objective_overflow(
            self.model,
            &self.variables,
            &self.choices,
            diagnostics,
        );
    }

    fn validate_maps(&self, diagnostics: &mut Vec<ModelDiagnostic>) {
        for entry in &self.model.source_map.entries {
            if !self.entity_ref_exists(&entry.target) {
                diagnostics.push(ModelDiagnostic::new(
                    ModelDiagnosticKind::DanglingMapReference,
                    format!(
                        "source {} references missing target {}",
                        entry.source, entry.target
                    ),
                    vec![entry.source.clone()],
                    entry.target.entity_ids(),
                ));
            }
        }

        let mut output_ids = BTreeSet::new();
        for entry in &self.model.output_map.entries {
            if !output_ids.insert(entry.public_id.clone()) {
                diagnostics.push(ModelDiagnostic::new(
                    ModelDiagnosticKind::DuplicateId,
                    format!("duplicate output public id {}", entry.public_id),
                    Vec::new(),
                    vec![entry.public_id.clone()],
                ));
            }
            if !self.entity_ref_exists(&entry.normalized_id) {
                let entity_ids = entry.normalized_id.entity_ids();
                let source_ids = self.source_ids_for_all(&entity_ids);
                diagnostics.push(ModelDiagnostic::new(
                    ModelDiagnosticKind::DanglingMapReference,
                    format!(
                        "output {} references missing normalized id {}",
                        entry.public_id, entry.normalized_id
                    ),
                    source_ids,
                    entity_ids,
                ));
            }
        }
    }

    fn validate_variable_ref(&self, variable: &EntityId, diagnostics: &mut Vec<ModelDiagnostic>) {
        if !self.variables.contains_key(variable) {
            self.push(
                diagnostics,
                ModelDiagnosticKind::DanglingVariableReference,
                format!("reference to missing variable {variable}"),
                vec![variable.clone()],
            );
        }
    }

    fn validate_choice_item_ref(&self, item: &EntityId, diagnostics: &mut Vec<ModelDiagnostic>) {
        if !self.choices.contains_key(item) {
            self.push(
                diagnostics,
                ModelDiagnosticKind::DanglingChoiceReference,
                format!("reference to missing choice item {item}"),
                vec![item.clone()],
            );
        }
    }

    fn validate_candidate_ref(
        &self,
        candidate: &CandidateRef,
        diagnostics: &mut Vec<ModelDiagnostic>,
    ) {
        match self.choices.get(&candidate.item) {
            Some(candidates) if candidates.contains(&candidate.candidate) => {}
            Some(_) => self.push(
                diagnostics,
                ModelDiagnosticKind::DanglingChoiceReference,
                format!(
                    "reference to missing candidate {}:{}",
                    candidate.item, candidate.candidate
                ),
                vec![candidate.item.clone(), candidate.candidate.clone()],
            ),
            None => self.push(
                diagnostics,
                ModelDiagnosticKind::DanglingChoiceReference,
                format!("reference to missing choice item {}", candidate.item),
                vec![candidate.item.clone()],
            ),
        }
    }

    fn validate_weight(
        &self,
        weight: i64,
        feature: &FeatureKey,
        entity_ids: Vec<EntityId>,
        diagnostics: &mut Vec<ModelDiagnostic>,
    ) {
        if weight < 0 {
            self.push(
                diagnostics,
                ModelDiagnosticKind::NegativeObjectiveWeight,
                format!("objective {feature} has negative weight {weight}"),
                entity_ids,
            );
        }
    }

    fn validate_minimize_abs_overflow(
        &self,
        variable: &EntityId,
        target: i64,
        weight: i64,
        feature: &FeatureKey,
        diagnostics: &mut Vec<ModelDiagnostic>,
    ) {
        if weight < 0 {
            return;
        }
        let Some(variable_decl) = self.variables.get(variable) else {
            return;
        };
        for value in domain_representatives(variable_decl) {
            let Some(distance) = checked_abs_distance(value, target) else {
                self.push(
                    diagnostics,
                    ModelDiagnosticKind::ObjectiveOverflow,
                    format!("objective {feature} absolute distance overflows for {variable}"),
                    vec![variable.clone()],
                );
                return;
            };
            self.validate_product_overflow(
                weight,
                distance,
                feature,
                vec![variable.clone()],
                diagnostics,
            );
        }
    }

    fn validate_product_overflow(
        &self,
        weight: i64,
        value: i64,
        feature: &FeatureKey,
        entity_ids: Vec<EntityId>,
        diagnostics: &mut Vec<ModelDiagnostic>,
    ) {
        if weight.checked_mul(value).is_none() {
            let source_ids = self.source_ids_for_all(&entity_ids);
            diagnostics.push(ModelDiagnostic::new(
                ModelDiagnosticKind::ObjectiveOverflow,
                format!("objective {feature} contribution overflows i64"),
                source_ids,
                entity_ids,
            ));
        }
    }

    fn push(
        &self,
        diagnostics: &mut Vec<ModelDiagnostic>,
        kind: ModelDiagnosticKind,
        message: impl Into<String>,
        entity_ids: Vec<EntityId>,
    ) {
        let source_ids = self.source_ids_for_all(&entity_ids);
        diagnostics.push(ModelDiagnostic::new(kind, message, source_ids, entity_ids));
    }

    fn source_ids_for_all(&self, entity_ids: &[EntityId]) -> Vec<ModelSourceId> {
        self.model.source_map.source_ids_for_entities(entity_ids)
    }

    fn entity_ref_exists(&self, entity: &ModelEntityRef) -> bool {
        match entity {
            ModelEntityRef::Entity(id) => self.entity_ids.contains(id),
            ModelEntityRef::ChoiceCandidate(candidate) => self
                .choices
                .get(&candidate.item)
                .is_some_and(|candidates| candidates.contains(&candidate.candidate)),
        }
    }
}

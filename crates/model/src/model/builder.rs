// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Mutable construction surface for normalized models.

use crate::{CandidateRef, CandidateTupleCost, EntityId, FeatureKey};

use super::diagnostic::ModelValidationError;
use super::ir::{ChoiceCandidateDecl, ChoiceItemDecl, ConstraintDecl, ModelIr, VariableDecl};
use super::maps::{ModelEntityRef, ModelSourceId, OutputMapEntry, SourceMapEntry};
use super::numeric::{EncodedMeasurement, NumericEncodingEvidence};
use super::objective::ObjectiveDecl;

/// Mutable builder for typed domain models.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelBuilder {
    model: ModelIr,
}

impl ModelBuilder {
    /// Creates an empty model builder.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            model: ModelIr::new(name),
        }
    }

    /// Adds a variable declaration.
    pub fn add_variable(&mut self, variable: VariableDecl) -> &mut Self {
        self.model.variables.push(variable);
        self
    }

    /// Adds a variable declaration and returns the builder.
    #[must_use]
    pub fn with_variable(mut self, variable: VariableDecl) -> Self {
        self.add_variable(variable);
        self
    }

    /// Adds a boolean variable declaration.
    pub fn add_bool_variable(&mut self, id: impl Into<EntityId>) -> &mut Self {
        self.add_variable(VariableDecl::bool(id))
    }

    /// Adds a bounded integer variable declaration.
    pub fn add_bounded_integer(
        &mut self,
        id: impl Into<EntityId>,
        lower: i64,
        upper: i64,
    ) -> &mut Self {
        self.add_variable(VariableDecl::bounded_integer(id, lower, upper))
    }

    /// Adds an enumerated integer variable declaration.
    pub fn add_enumerated_integer(
        &mut self,
        id: impl Into<EntityId>,
        values: Vec<i64>,
    ) -> &mut Self {
        self.add_variable(VariableDecl::enumerated_integer(id, values))
    }

    /// Adds a choice item declaration.
    pub fn add_choice_item<I, C>(&mut self, id: impl Into<EntityId>, candidates: I) -> &mut Self
    where
        I: IntoIterator<Item = C>,
        C: Into<EntityId>,
    {
        let candidate_declarations = candidates
            .into_iter()
            .map(|candidate| ChoiceCandidateDecl::new(candidate.into()))
            .collect();
        self.model
            .choice_items
            .push(ChoiceItemDecl::new(id, candidate_declarations));
        self
    }

    /// Adds a hard constraint declaration.
    pub fn add_constraint(&mut self, constraint: ConstraintDecl) -> &mut Self {
        self.model.constraints.push(constraint);
        self
    }

    /// Adds a hard constraint declaration and returns the builder.
    #[must_use]
    pub fn with_constraint(mut self, constraint: ConstraintDecl) -> Self {
        self.add_constraint(constraint);
        self
    }

    /// Adds an all-different constraint.
    pub fn add_all_different<I, V>(&mut self, variables: I) -> &mut Self
    where
        I: IntoIterator<Item = V>,
        V: Into<EntityId>,
    {
        let variable_ids = variables.into_iter().map(Into::into).collect();
        self.add_constraint(ConstraintDecl::all_different(variable_ids))
    }

    /// Adds an equality-to-constant constraint.
    pub fn add_equals_constant(&mut self, variable: impl Into<EntityId>, value: i64) -> &mut Self {
        self.add_constraint(ConstraintDecl::equals_constant(variable, value))
    }

    /// Adds a not-equal constraint.
    pub fn add_not_equal(
        &mut self,
        left: impl Into<EntityId>,
        right: impl Into<EntityId>,
    ) -> &mut Self {
        self.add_constraint(ConstraintDecl::not_equal(left, right))
    }

    /// Adds an exact-one choice constraint.
    pub fn add_exact_one(&mut self, item: impl Into<EntityId>) -> &mut Self {
        self.add_constraint(ConstraintDecl::exact_one(item))
    }

    /// Adds a forbidden pair constraint.
    pub fn add_forbidden_pair(&mut self, left: CandidateRef, right: CandidateRef) -> &mut Self {
        self.add_constraint(ConstraintDecl::forbidden_pair(left, right))
    }

    /// Adds a named hard constraint group.
    pub fn add_hard_group(
        &mut self,
        name: impl Into<String>,
        constraints: Vec<ConstraintDecl>,
    ) -> &mut Self {
        self.add_constraint(ConstraintDecl::hard_group(name, constraints))
    }

    /// Adds a soft objective declaration.
    pub fn add_objective(&mut self, objective: ObjectiveDecl) -> &mut Self {
        self.model.objective_terms.push(objective);
        self
    }

    /// Adds a soft objective declaration and returns the builder.
    #[must_use]
    pub fn with_objective(mut self, objective: ObjectiveDecl) -> Self {
        self.add_objective(objective);
        self
    }

    /// Adds a weighted absolute-distance objective term.
    pub fn add_minimize_abs(
        &mut self,
        variable: impl Into<EntityId>,
        target: i64,
        weight: i64,
        feature: impl Into<FeatureKey>,
        description: impl Into<String>,
    ) -> &mut Self {
        self.add_objective(ObjectiveDecl::MinimizeAbs {
            variable: variable.into(),
            target,
            weight,
            feature: feature.into(),
            description: description.into(),
        })
    }

    /// Adds a weighted candidate-selection cost term.
    pub fn add_candidate_cost(
        &mut self,
        candidate: CandidateRef,
        feature: impl Into<FeatureKey>,
        weight: i64,
        value: i64,
        description: impl Into<String>,
    ) -> &mut Self {
        self.add_objective(ObjectiveDecl::CandidateCost {
            candidate,
            feature: feature.into(),
            weight,
            value,
            description: description.into(),
            sources: Vec::new(),
        })
    }

    /// Adds a weighted candidate-tuple cost term.
    pub fn add_candidate_tuple_cost(&mut self, cost: CandidateTupleCost) -> &mut Self {
        self.add_objective(ObjectiveDecl::candidate_tuple_cost(cost))
    }

    /// Adds a weighted absolute-distance objective from an encoded measurement.
    pub fn add_encoded_minimize_abs(
        &mut self,
        variable: impl Into<EntityId>,
        target: EncodedMeasurement,
        weight: i64,
        description: impl Into<String>,
    ) -> &mut Self {
        let value = target.value();
        let feature = target.evidence().encoding.clone();
        self.model.numeric_evidence.push(target.into_evidence());
        self.add_minimize_abs(variable, value, weight, feature, description)
    }

    /// Adds a weighted candidate cost from an encoded measurement.
    pub fn add_encoded_candidate_cost(
        &mut self,
        candidate: CandidateRef,
        value: EncodedMeasurement,
        weight: i64,
        description: impl Into<String>,
    ) -> &mut Self {
        let encoded = value.value();
        let feature = value.evidence().encoding.clone();
        self.model.numeric_evidence.push(value.into_evidence());
        self.add_candidate_cost(candidate, feature, weight, encoded, description)
    }

    /// Adds numeric encoding evidence produced outside the builder.
    pub fn add_numeric_evidence(&mut self, evidence: NumericEncodingEvidence) -> &mut Self {
        self.model.numeric_evidence.push(evidence);
        self
    }

    /// Adds a source-map entry.
    pub fn add_source(
        &mut self,
        source: impl Into<ModelSourceId>,
        target: impl Into<ModelEntityRef>,
        label: impl Into<String>,
    ) -> &mut Self {
        self.model
            .source_map
            .push(SourceMapEntry::new(source, target, label));
        self
    }

    /// Adds an output-map entry.
    pub fn add_output(
        &mut self,
        public_id: impl Into<EntityId>,
        normalized_id: impl Into<ModelEntityRef>,
    ) -> &mut Self {
        self.model
            .output_map
            .push(OutputMapEntry::new(public_id, normalized_id));
        self
    }

    /// Builds, normalizes, and validates the immutable model IR.
    pub fn finish(self) -> Result<ModelIr, ModelValidationError> {
        let model = self.model.normalized();
        model.validate()?;
        Ok(model)
    }
}

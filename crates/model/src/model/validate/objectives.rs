// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Objective-specific model validation.

use std::collections::BTreeSet;

use crate::CandidateRef;

use super::super::diagnostic::{ModelDiagnostic, ModelDiagnosticKind};
use super::super::objective::ObjectiveDecl;
use super::super::objective_support::candidate_tuple_entity_ids;
use super::ValidationContext;

pub(super) fn validate_objectives(
    context: &ValidationContext<'_>,
    diagnostics: &mut Vec<ModelDiagnostic>,
) {
    let mut tuple_cost_terms = BTreeSet::new();
    for objective in &context.model.objective_terms {
        match objective {
            ObjectiveDecl::MinimizeAbs {
                variable,
                target,
                weight,
                feature,
                ..
            } => {
                context.validate_variable_ref(variable, diagnostics);
                context.validate_weight(*weight, feature, vec![variable.clone()], diagnostics);
                context.validate_minimize_abs_overflow(
                    variable,
                    *target,
                    *weight,
                    feature,
                    diagnostics,
                );
            }
            ObjectiveDecl::CandidateCost {
                candidate,
                feature,
                weight,
                value,
                ..
            } => {
                context.validate_candidate_ref(candidate, diagnostics);
                context.validate_weight(
                    *weight,
                    feature,
                    vec![candidate.item.clone(), candidate.candidate.clone()],
                    diagnostics,
                );
                context.validate_product_overflow(
                    *weight,
                    *value,
                    feature,
                    vec![candidate.item.clone(), candidate.candidate.clone()],
                    diagnostics,
                );
            }
            ObjectiveDecl::CandidateTupleCost {
                candidates,
                feature,
                weight,
                value,
                sources,
                ..
            } => {
                validate_tuple_cost(
                    context,
                    diagnostics,
                    TupleCostValidationInput {
                        candidates,
                        feature,
                        weight: *weight,
                        value: *value,
                        has_sources: !sources.is_empty(),
                    },
                    &mut tuple_cost_terms,
                );
            }
            ObjectiveDecl::Unsupported { feature, reason } => {
                context.push(
                    diagnostics,
                    ModelDiagnosticKind::UnsupportedObjective,
                    format!("objective {feature} is unsupported: {reason}"),
                    Vec::new(),
                );
            }
        }
    }
}

struct TupleCostValidationInput<'objective> {
    candidates: &'objective [CandidateRef],
    feature: &'objective crate::FeatureKey,
    weight: i64,
    value: i64,
    has_sources: bool,
}

fn validate_tuple_cost(
    context: &ValidationContext<'_>,
    diagnostics: &mut Vec<ModelDiagnostic>,
    input: TupleCostValidationInput<'_>,
    seen_terms: &mut BTreeSet<(Vec<CandidateRef>, crate::FeatureKey)>,
) {
    let entity_ids = candidate_tuple_entity_ids(input.candidates);
    for candidate in input.candidates {
        context.validate_candidate_ref(candidate, diagnostics);
    }
    context.validate_weight(input.weight, input.feature, entity_ids.clone(), diagnostics);
    context.validate_product_overflow(
        input.weight,
        input.value,
        input.feature,
        entity_ids.clone(),
        diagnostics,
    );
    if input.candidates.len() < 2 {
        context.push(
            diagnostics,
            ModelDiagnosticKind::UnsupportedObjective,
            format!(
                "candidate tuple cost {} references fewer than two candidates",
                input.feature
            ),
            entity_ids.clone(),
        );
    }
    if has_duplicate_candidate(input.candidates) {
        context.push(
            diagnostics,
            ModelDiagnosticKind::UnsupportedObjective,
            format!(
                "candidate tuple cost {} references the same candidate twice",
                input.feature
            ),
            entity_ids.clone(),
        );
    }
    if has_duplicate_item(input.candidates) {
        context.push(
            diagnostics,
            ModelDiagnosticKind::UnsupportedObjective,
            format!(
                "candidate tuple cost {} references multiple candidates on the same item",
                input.feature
            ),
            entity_ids.clone(),
        );
    }
    if !input.has_sources {
        context.push(
            diagnostics,
            ModelDiagnosticKind::MissingObjectiveProvenance,
            format!(
                "candidate tuple cost {} has no source provenance",
                input.feature
            ),
            entity_ids.clone(),
        );
    }
    let mut canonical_candidates = input.candidates.to_vec();
    canonical_candidates.sort();
    if !seen_terms.insert((canonical_candidates, input.feature.clone())) {
        context.push(
            diagnostics,
            ModelDiagnosticKind::DuplicateObjectiveTerm,
            format!("duplicate candidate tuple cost {}", input.feature),
            entity_ids,
        );
    }
}

fn has_duplicate_candidate(candidates: &[CandidateRef]) -> bool {
    let mut seen = BTreeSet::new();
    candidates.iter().any(|candidate| !seen.insert(candidate))
}

fn has_duplicate_item(candidates: &[CandidateRef]) -> bool {
    let mut seen = BTreeSet::new();
    candidates
        .iter()
        .any(|candidate| !seen.insert(&candidate.item))
}

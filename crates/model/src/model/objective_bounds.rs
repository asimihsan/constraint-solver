// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Conservative objective score bounds for model validation.

use std::collections::{BTreeMap, BTreeSet};

use crate::{EntityId, FeatureKey};

use super::diagnostic::{ModelDiagnostic, ModelDiagnosticKind};
use super::ir::{ModelIr, VariableDecl};
use super::objective::ObjectiveDecl;
use super::objective_support::{
    candidate_tuple_entity_ids, checked_abs_distance, domain_representatives,
};

pub(in crate::model) fn validate_aggregate_objective_overflow(
    model: &ModelIr,
    variables: &BTreeMap<EntityId, &VariableDecl>,
    choices: &BTreeMap<EntityId, BTreeSet<EntityId>>,
    diagnostics: &mut Vec<ModelDiagnostic>,
) {
    let mut ranges = Vec::new();
    collect_minimize_abs_ranges(model, variables, &mut ranges);
    collect_candidate_cost_ranges(model, choices, diagnostics, &mut ranges);
    collect_candidate_tuple_cost_ranges(model, choices, &mut ranges);

    let mut lower_total: i64 = 0;
    let mut upper_total: i64 = 0;
    for range in ranges {
        let Some(next_lower) = lower_total.checked_add(range.lower.value) else {
            push_overflow(
                model,
                diagnostics,
                &range.lower.feature,
                overflow_direction(lower_total, range.lower.value),
                range.lower.entity_ids,
            );
            return;
        };
        let Some(next_upper) = upper_total.checked_add(range.upper.value) else {
            push_overflow(
                model,
                diagnostics,
                &range.upper.feature,
                overflow_direction(upper_total, range.upper.value),
                range.upper.entity_ids,
            );
            return;
        };
        lower_total = next_lower;
        upper_total = next_upper;
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ContributionRange {
    lower: CandidateContribution,
    upper: CandidateContribution,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct CandidateContribution {
    value: i64,
    feature: FeatureKey,
    entity_ids: Vec<EntityId>,
}

fn collect_minimize_abs_ranges(
    model: &ModelIr,
    variables: &BTreeMap<EntityId, &VariableDecl>,
    ranges: &mut Vec<ContributionRange>,
) {
    for objective in &model.objective_terms {
        let ObjectiveDecl::MinimizeAbs {
            variable,
            target,
            weight,
            feature,
            ..
        } = objective
        else {
            continue;
        };
        if *weight < 0 {
            continue;
        }
        let Some(variable_decl) = variables.get(variable) else {
            continue;
        };
        let Some(max_distance) = domain_representatives(variable_decl)
            .into_iter()
            .filter_map(|value| checked_abs_distance(value, *target))
            .max()
        else {
            continue;
        };
        if let Some(upper) = weight.checked_mul(max_distance) {
            let entity_ids = vec![variable.clone()];
            ranges.push(ContributionRange {
                lower: CandidateContribution {
                    value: 0,
                    feature: feature.clone(),
                    entity_ids: entity_ids.clone(),
                },
                upper: CandidateContribution {
                    value: upper,
                    feature: feature.clone(),
                    entity_ids,
                },
            });
        }
    }
}

fn collect_candidate_tuple_cost_ranges(
    model: &ModelIr,
    choices: &BTreeMap<EntityId, BTreeSet<EntityId>>,
    ranges: &mut Vec<ContributionRange>,
) {
    for objective in &model.objective_terms {
        let ObjectiveDecl::CandidateTupleCost {
            candidates,
            feature,
            weight,
            value,
            ..
        } = objective
        else {
            continue;
        };
        let all_known = candidates.iter().all(|candidate| {
            choices
                .get(&candidate.item)
                .is_some_and(|choice_candidates| choice_candidates.contains(&candidate.candidate))
        });
        if *weight < 0 || !all_known {
            continue;
        }
        let Some(contribution) = weight.checked_mul(*value) else {
            continue;
        };
        let zero = CandidateContribution {
            value: 0,
            feature: feature.clone(),
            entity_ids: candidate_tuple_entity_ids(candidates),
        };
        let selected = CandidateContribution {
            value: contribution,
            feature: feature.clone(),
            entity_ids: candidate_tuple_entity_ids(candidates),
        };
        ranges.push(ContributionRange {
            lower: if contribution < 0 {
                selected.clone()
            } else {
                zero.clone()
            },
            upper: if contribution < 0 { zero } else { selected },
        });
    }
}

fn collect_candidate_cost_ranges(
    model: &ModelIr,
    choices: &BTreeMap<EntityId, BTreeSet<EntityId>>,
    diagnostics: &mut Vec<ModelDiagnostic>,
    ranges: &mut Vec<ContributionRange>,
) {
    let mut contributions: BTreeMap<EntityId, BTreeMap<EntityId, CandidateContribution>> =
        BTreeMap::new();
    for objective in &model.objective_terms {
        let ObjectiveDecl::CandidateCost {
            candidate,
            feature,
            weight,
            value,
            ..
        } = objective
        else {
            continue;
        };
        let Some(choice_candidates) = choices.get(&candidate.item) else {
            continue;
        };
        if *weight < 0 || !choice_candidates.contains(&candidate.candidate) {
            continue;
        }
        let Some(contribution) = weight.checked_mul(*value) else {
            continue;
        };
        let entry = contributions
            .entry(candidate.item.clone())
            .or_default()
            .entry(candidate.candidate.clone())
            .or_insert_with(|| zero_candidate_contribution(&candidate.item, &candidate.candidate));
        let Some(next_value) = entry.value.checked_add(contribution) else {
            push_overflow(
                model,
                diagnostics,
                feature,
                overflow_direction(entry.value, contribution),
                vec![candidate.item.clone(), candidate.candidate.clone()],
            );
            continue;
        };
        entry.value = next_value;
        entry.feature = feature.clone();
    }

    for (item, item_contributions) in contributions {
        let Some(choice_candidates) = choices.get(&item) else {
            continue;
        };
        let Some((minimum, maximum)) =
            candidate_range_for_item(&item, choice_candidates, &item_contributions)
        else {
            continue;
        };
        ranges.push(ContributionRange {
            lower: minimum,
            upper: maximum,
        });
    }
}

fn candidate_range_for_item(
    item: &EntityId,
    candidates: &BTreeSet<EntityId>,
    contributions: &BTreeMap<EntityId, CandidateContribution>,
) -> Option<(CandidateContribution, CandidateContribution)> {
    let mut minimum = None;
    let mut maximum = None;
    for candidate in candidates {
        let contribution = contributions
            .get(candidate)
            .cloned()
            .unwrap_or_else(|| zero_candidate_contribution(item, candidate));
        if minimum
            .as_ref()
            .is_none_or(|current: &CandidateContribution| contribution.value < current.value)
        {
            minimum = Some(contribution.clone());
        }
        if maximum
            .as_ref()
            .is_none_or(|current: &CandidateContribution| contribution.value > current.value)
        {
            maximum = Some(contribution);
        }
    }
    minimum.zip(maximum)
}

fn zero_candidate_contribution(item: &EntityId, candidate: &EntityId) -> CandidateContribution {
    CandidateContribution {
        value: 0,
        feature: FeatureKey::new(format!("candidate-selection:{item}:{candidate}")),
        entity_ids: vec![item.clone(), candidate.clone()],
    }
}

fn push_overflow(
    model: &ModelIr,
    diagnostics: &mut Vec<ModelDiagnostic>,
    feature: &FeatureKey,
    direction: &str,
    entity_ids: Vec<EntityId>,
) {
    diagnostics.push(ModelDiagnostic::new(
        ModelDiagnosticKind::ObjectiveOverflow,
        format!("aggregate objective {feature} {direction} i64 soft score"),
        source_ids_for(model, &entity_ids),
        entity_ids,
    ));
}

const fn overflow_direction(total: i64, contribution: i64) -> &'static str {
    if total.is_negative() && contribution.is_negative() {
        "underflows"
    } else {
        "overflows"
    }
}

fn source_ids_for(model: &ModelIr, entity_ids: &[EntityId]) -> Vec<super::maps::ModelSourceId> {
    model.source_map.source_ids_for_entities(entity_ids)
}

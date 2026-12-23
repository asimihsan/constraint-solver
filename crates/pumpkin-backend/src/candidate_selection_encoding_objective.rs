// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate objective-table translation for the Pumpkin encoding.

use constraint_solver_core::candidate_selection::backend_index::CandidateSelectionIndex;
use pumpkin_constraints::{equals, table};
use pumpkin_core::{Solver, variables::TransformableVariable as _};

use crate::objective_fit::{ObjectiveFit, TermCount};
use crate::runtime::{TranslationFailure, post};

use super::super::objective::{CandidateTupleCostAnalysis, analyze_candidate_objective_limits};
use super::{ChoiceVariables, choice_variable, i32_ordinal};

/// A candidate objective and the fit that made it encodable.
pub(super) struct CostObjective {
    pub(super) objective: Option<pumpkin_core::variables::DomainId>,
    pub(super) fit: Option<ObjectiveFit>,
}

pub(super) fn add_cost_objective(
    solver: &mut Solver,
    index: &CandidateSelectionIndex,
    choices: &ChoiceVariables,
) -> Result<CostObjective, TranslationFailure> {
    if index.problem().costs.is_empty() && index.problem().tuple_costs.is_empty() {
        return Ok(CostObjective {
            objective: None,
            fit: None,
        });
    }
    let analysis = analyze_candidate_objective_limits(index);
    if let Some(issue) = analysis.issues().first().cloned() {
        return Err(TranslationFailure::candidate_selection(
            constraint_solver_core::CandidateSelectionTerminalCause::ObjectiveEncoding {
                cause: issue.into(),
            },
        ));
    }

    let total_adjusted_upper = analysis.total_adjusted_upper();
    let (item_cost_analyses, tuple_costs) = analysis.into_parts();
    let term_count = TermCount::try_from(item_cost_analyses.len() + tuple_costs.len())
        .map_err(|error| TranslationFailure::unsupported(error.to_string()))?;
    let fit = ObjectiveFit::fit(total_adjusted_upper, term_count);
    let mut objective_terms = Vec::new();
    for item_costs in item_cost_analyses {
        let adjusted_upper_i32 = fit.fit_cost(item_costs.adjusted_upper()).get();
        if adjusted_upper_i32 == 0_i32 {
            continue;
        }
        let item = item_costs.item();
        let min_cost = item_costs.min_cost();
        let choice = choice_variable(choices, item, index)?;
        let cost_var = solver.new_named_bounded_integer(
            0,
            adjusted_upper_i32,
            format!("cost:{}", index.item_id(item)),
        );
        let candidate_costs = item_costs.into_candidate_costs();
        let mut rows = Vec::with_capacity(candidate_costs.len());
        for (candidate, raw_cost) in candidate_costs {
            let ordinal = i32_ordinal(candidate, index)?;
            let adjusted = raw_cost.checked_sub(min_cost).ok_or_else(|| {
                TranslationFailure::unsupported(format!(
                    "candidate cost offset overflow for {}:{}",
                    index.item_id(candidate.item()),
                    index.candidate_id(candidate)
                ))
            })?;
            rows.push(vec![ordinal, fit.fit_cost(adjusted).get()]);
        }
        let tag = solver.new_constraint_tag();
        post(
            solver,
            table([choice.variable, cost_var], rows, tag),
            "candidate-cost-table",
        )?;
        objective_terms.push(cost_var.scaled(1));
    }
    for tuple_cost in tuple_costs {
        let adjusted_upper_i32 = fit.fit_cost(tuple_cost.adjusted_upper()).get();
        if adjusted_upper_i32 == 0_i32 {
            continue;
        }
        let cost_var = solver.new_named_bounded_integer(
            0,
            adjusted_upper_i32,
            tuple_cost_variable_name(index, &tuple_cost),
        );
        let rows = tuple_cost_rows(index, &tuple_cost, &fit)?;
        let mut variables = Vec::with_capacity(tuple_cost.candidates().len() + 1);
        for candidate in tuple_cost.candidates() {
            variables.push(choice_variable(choices, candidate.item(), index)?.variable);
        }
        variables.push(cost_var);
        let tag = solver.new_constraint_tag();
        post(
            solver,
            table(variables, rows, tag),
            "candidate-tuple-cost-table",
        )?;
        objective_terms.push(cost_var.scaled(1));
    }

    if objective_terms.is_empty() {
        return Ok(CostObjective {
            objective: None,
            fit: None,
        });
    }
    let objective_upper = fit.total_bound().get();
    let objective =
        solver.new_named_bounded_integer(0, objective_upper, "objective:candidate-cost");
    let mut terms = objective_terms;
    terms.push(objective.scaled(-1));
    let tag = solver.new_constraint_tag();
    post(solver, equals(terms, 0, tag), "candidate-objective-total")?;
    Ok(CostObjective {
        objective: Some(objective),
        fit: Some(fit),
    })
}

fn tuple_cost_rows(
    index: &CandidateSelectionIndex,
    tuple_cost: &CandidateTupleCostAnalysis,
    fit: &ObjectiveFit,
) -> Result<Vec<Vec<i32>>, TranslationFailure> {
    let candidate_domains = tuple_cost
        .candidates()
        .iter()
        .map(|candidate| {
            index
                .candidate_keys_for_item(candidate.item())
                .iter()
                .map(|domain_candidate| i32_ordinal(*domain_candidate, index))
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    let selected_ordinals = tuple_cost
        .candidates()
        .iter()
        .map(|candidate| i32_ordinal(*candidate, index))
        .collect::<Result<Vec<_>, _>>()?;
    let mut rows = Vec::with_capacity(tuple_cost.table_row_count());
    let mut current = Vec::with_capacity(tuple_cost.candidates().len());
    push_tuple_cost_rows(
        &TupleCostRowContext {
            tuple_cost,
            selected_ordinals: &selected_ordinals,
            candidate_domains: &candidate_domains,
            fit,
        },
        0,
        &mut current,
        &mut rows,
    )?;
    Ok(rows)
}

struct TupleCostRowContext<'context> {
    tuple_cost: &'context CandidateTupleCostAnalysis,
    selected_ordinals: &'context [i32],
    candidate_domains: &'context [Vec<i32>],
    fit: &'context ObjectiveFit,
}

fn push_tuple_cost_rows(
    context: &TupleCostRowContext<'_>,
    depth: usize,
    current: &mut Vec<i32>,
    rows: &mut Vec<Vec<i32>>,
) -> Result<(), TranslationFailure> {
    let TupleCostRowContext {
        tuple_cost,
        selected_ordinals,
        candidate_domains,
        fit,
    } = context;
    if depth == candidate_domains.len() {
        let selected = current.as_slice() == *selected_ordinals;
        let value = if selected {
            tuple_cost.selected_adjusted_cost()
        } else {
            tuple_cost.unselected_adjusted_cost()
        };
        let mut row = Vec::with_capacity(current.len() + 1);
        row.extend_from_slice(current);
        row.push(fit.fit_cost(value).get());
        rows.push(row);
        return Ok(());
    }

    for candidate in &candidate_domains[depth] {
        current.push(*candidate);
        push_tuple_cost_rows(context, depth + 1, current, rows)?;
        current.pop();
    }
    Ok(())
}

fn tuple_cost_variable_name(
    index: &CandidateSelectionIndex,
    tuple_cost: &CandidateTupleCostAnalysis,
) -> String {
    let candidates = tuple_cost
        .candidates()
        .iter()
        .map(|candidate| {
            format!(
                "{}:{}",
                index.item_id(candidate.item()),
                index.candidate_id(*candidate)
            )
        })
        .collect::<Vec<_>>()
        .join("|");
    format!("tuple-cost:{candidates}")
}

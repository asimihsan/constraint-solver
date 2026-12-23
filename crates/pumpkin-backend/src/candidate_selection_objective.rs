// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_core::{
    CandidateRef, EntityId, FeatureKey,
    candidate_selection::backend_index::{CandidateKey, CandidateSelectionIndex, ItemKey},
};

/// Checked candidate-cost analysis shared by preflight and encoding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CandidateObjectiveAnalysis {
    item_costs: Vec<CandidateItemCostAnalysis>,
    tuple_costs: Vec<CandidateTupleCostAnalysis>,
    total_adjusted_upper: i64,
    issues: Vec<CandidateObjectiveIssue>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CandidateItemCostAnalysis {
    item: ItemKey,
    candidate_costs: Vec<(CandidateKey, i64)>,
    min_cost: i64,
    adjusted_upper: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct CandidateCostBounds {
    candidate_costs: Vec<(CandidateKey, i64)>,
    min_cost: i64,
    max_cost: i64,
}

/// Aggregated per-candidate cost contributions stored densely at
/// `CandidateKey::global_index()`; candidates without cost rows keep `0`.
#[derive(Clone, Debug, Eq, PartialEq)]
struct CandidateCostContributions {
    by_global_ordinal: Vec<i64>,
    has_contributions: bool,
}

impl CandidateCostContributions {
    /// Returns whether any cost row produced a non-overflowing contribution.
    const fn has_contributions(&self) -> bool {
        self.has_contributions
    }

    fn cost_for(&self, candidate: CandidateKey) -> i64 {
        self.by_global_ordinal
            .get(candidate.global_index())
            .copied()
            .unwrap_or(0)
    }
}

const MAX_TUPLE_COST_TABLE_ROWS: usize = 100_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CandidateTupleCostAnalysis {
    candidates: Vec<CandidateKey>,
    selected_adjusted_cost: i64,
    unselected_adjusted_cost: i64,
    adjusted_upper: i64,
    table_row_count: usize,
}

/// Candidate objective encoding issue shared by support reports and runtime translation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CandidateObjectiveIssue {
    CostContributionOverflow {
        feature: FeatureKey,
    },
    CostAggregateOverflow {
        candidate: CandidateRef,
    },
    CostRangeOverflow {
        item: EntityId,
    },
    TupleCostRangeOverflow {
        feature: FeatureKey,
    },
    TupleCostTableSizeOverflow {
        feature: FeatureKey,
    },
    TupleCostTableTooLarge {
        feature: FeatureKey,
        row_count: usize,
        limit: usize,
    },
    ObjectiveBoundOverflow,
}

impl From<CandidateObjectiveIssue>
    for constraint_solver_core::CandidateSelectionObjectiveEncodingCause
{
    fn from(issue: CandidateObjectiveIssue) -> Self {
        match issue {
            CandidateObjectiveIssue::CostContributionOverflow { feature } => {
                Self::CostContributionOverflow { feature }
            }
            CandidateObjectiveIssue::CostAggregateOverflow { candidate } => {
                Self::CostAggregateOverflow { candidate }
            }
            CandidateObjectiveIssue::CostRangeOverflow { item } => Self::CostRangeOverflow { item },
            CandidateObjectiveIssue::TupleCostRangeOverflow { feature } => {
                Self::TupleCostRangeOverflow { feature }
            }
            CandidateObjectiveIssue::TupleCostTableSizeOverflow { feature } => {
                Self::TupleCostTableSizeOverflow { feature }
            }
            CandidateObjectiveIssue::TupleCostTableTooLarge {
                feature,
                row_count,
                limit,
            } => Self::TupleCostTableTooLarge {
                feature,
                row_count,
                limit,
            },
            CandidateObjectiveIssue::ObjectiveBoundOverflow => Self::ObjectiveBoundOverflow,
        }
    }
}

impl CandidateObjectiveAnalysis {
    pub(crate) fn issues(&self) -> &[CandidateObjectiveIssue] {
        &self.issues
    }

    pub(super) const fn total_adjusted_upper(&self) -> i64 {
        self.total_adjusted_upper
    }

    pub(super) fn into_parts(
        self,
    ) -> (
        Vec<CandidateItemCostAnalysis>,
        Vec<CandidateTupleCostAnalysis>,
    ) {
        (self.item_costs, self.tuple_costs)
    }
}

impl CandidateItemCostAnalysis {
    pub(super) const fn item(&self) -> ItemKey {
        self.item
    }

    pub(super) const fn min_cost(&self) -> i64 {
        self.min_cost
    }

    pub(super) const fn adjusted_upper(&self) -> i64 {
        self.adjusted_upper
    }

    pub(super) fn into_candidate_costs(self) -> Vec<(CandidateKey, i64)> {
        self.candidate_costs
    }
}

impl CandidateTupleCostAnalysis {
    pub(super) fn candidates(&self) -> &[CandidateKey] {
        &self.candidates
    }

    pub(super) const fn selected_adjusted_cost(&self) -> i64 {
        self.selected_adjusted_cost
    }

    pub(super) const fn unselected_adjusted_cost(&self) -> i64 {
        self.unselected_adjusted_cost
    }

    pub(super) const fn adjusted_upper(&self) -> i64 {
        self.adjusted_upper
    }

    pub(super) const fn table_row_count(&self) -> usize {
        self.table_row_count
    }
}

pub(crate) fn analyze_candidate_objective_limits(
    index: &CandidateSelectionIndex,
) -> CandidateObjectiveAnalysis {
    let mut issues = Vec::new();
    let costs_by_candidate = candidate_cost_contributions(index, &mut issues);
    let mut total_adjusted_upper: i64 = 0;
    let item_costs = analyze_item_costs(
        index,
        &costs_by_candidate,
        &mut total_adjusted_upper,
        &mut issues,
    );
    let tuple_costs = analyze_tuple_costs(index, &mut total_adjusted_upper, &mut issues);

    CandidateObjectiveAnalysis {
        item_costs,
        tuple_costs,
        total_adjusted_upper,
        issues,
    }
}

fn candidate_cost_contributions(
    index: &CandidateSelectionIndex,
    issues: &mut Vec<CandidateObjectiveIssue>,
) -> CandidateCostContributions {
    let mut contributions = CandidateCostContributions {
        by_global_ordinal: vec![0_i64; index.stats().candidate_count],
        has_contributions: false,
    };
    for indexed in index.costs() {
        let cost = indexed.cost();
        let Some(contribution) = cost.weight.checked_mul(cost.value) else {
            issues.push(CandidateObjectiveIssue::CostContributionOverflow {
                feature: cost.feature.clone(),
            });
            continue;
        };
        contributions.has_contributions = true;
        let entry = &mut contributions.by_global_ordinal[indexed.candidate().global_index()];
        if let Some(next) = (*entry).checked_add(contribution) {
            *entry = next;
        } else {
            issues.push(CandidateObjectiveIssue::CostAggregateOverflow {
                candidate: index.candidate_ref(indexed.candidate()),
            });
        }
    }
    contributions
}

fn analyze_item_costs(
    index: &CandidateSelectionIndex,
    costs_by_candidate: &CandidateCostContributions,
    total_adjusted_upper: &mut i64,
    issues: &mut Vec<CandidateObjectiveIssue>,
) -> Vec<CandidateItemCostAnalysis> {
    if !costs_by_candidate.has_contributions() {
        return Vec::new();
    }

    let mut item_costs = Vec::with_capacity(index.stats().item_count);
    for item in index.item_keys() {
        let bounds = candidate_cost_bounds(index, item, costs_by_candidate);
        let Some(adjusted_upper) = bounds.max_cost.checked_sub(bounds.min_cost) else {
            issues.push(CandidateObjectiveIssue::CostRangeOverflow {
                item: index.item_id(item).clone(),
            });
            continue;
        };
        add_adjusted_upper(total_adjusted_upper, adjusted_upper, issues);
        item_costs.push(CandidateItemCostAnalysis {
            item,
            candidate_costs: bounds.candidate_costs,
            min_cost: bounds.min_cost,
            adjusted_upper,
        });
    }
    item_costs
}

fn analyze_tuple_costs(
    index: &CandidateSelectionIndex,
    total_adjusted_upper: &mut i64,
    issues: &mut Vec<CandidateObjectiveIssue>,
) -> Vec<CandidateTupleCostAnalysis> {
    let mut tuple_costs = Vec::with_capacity(index.tuple_costs().len());
    for indexed in index.tuple_costs() {
        let cost = indexed.cost();
        let Some(table_row_count) = tuple_cost_table_row_count(index, indexed.candidates()) else {
            issues.push(CandidateObjectiveIssue::TupleCostTableSizeOverflow {
                feature: cost.feature.clone(),
            });
            continue;
        };
        if table_row_count > MAX_TUPLE_COST_TABLE_ROWS {
            issues.push(CandidateObjectiveIssue::TupleCostTableTooLarge {
                feature: cost.feature.clone(),
                row_count: table_row_count,
                limit: MAX_TUPLE_COST_TABLE_ROWS,
            });
            continue;
        }
        let Some(contribution) = cost.weight.checked_mul(cost.value) else {
            issues.push(CandidateObjectiveIssue::CostContributionOverflow {
                feature: cost.feature.clone(),
            });
            continue;
        };
        let min_cost = contribution.min(0);
        let max_cost = contribution.max(0);
        let Some(adjusted_upper) = max_cost.checked_sub(min_cost) else {
            issues.push(CandidateObjectiveIssue::TupleCostRangeOverflow {
                feature: cost.feature.clone(),
            });
            continue;
        };
        add_adjusted_upper(total_adjusted_upper, adjusted_upper, issues);
        tuple_costs.push(CandidateTupleCostAnalysis {
            candidates: indexed.candidates().to_vec(),
            selected_adjusted_cost: contribution - min_cost,
            unselected_adjusted_cost: -min_cost,
            adjusted_upper,
            table_row_count,
        });
    }
    tuple_costs
}

fn add_adjusted_upper(
    total_adjusted_upper: &mut i64,
    adjusted_upper: i64,
    issues: &mut Vec<CandidateObjectiveIssue>,
) {
    if let Some(next_total) = total_adjusted_upper.checked_add(adjusted_upper) {
        *total_adjusted_upper = next_total;
    } else {
        issues.push(CandidateObjectiveIssue::ObjectiveBoundOverflow);
    }
}

fn tuple_cost_table_row_count(
    index: &CandidateSelectionIndex,
    candidates: &[CandidateKey],
) -> Option<usize> {
    candidates.iter().try_fold(1_usize, |row_count, candidate| {
        row_count.checked_mul(index.candidate_count_for_item(candidate.item()))
    })
}

fn candidate_cost_bounds(
    selection_index: &CandidateSelectionIndex,
    item: ItemKey,
    costs_by_candidate: &CandidateCostContributions,
) -> CandidateCostBounds {
    let candidates = selection_index.candidate_keys_for_item(item);
    let mut candidate_costs = Vec::with_capacity(candidates.len());
    let mut min_cost = 0;
    let mut max_cost = 0;
    for (candidate_position, candidate) in candidates.iter().copied().enumerate() {
        let cost = costs_by_candidate.cost_for(candidate);
        if candidate_position == 0 {
            min_cost = cost;
            max_cost = cost;
        } else {
            min_cost = min_cost.min(cost);
            max_cost = max_cost.max(cost);
        }
        candidate_costs.push((candidate, cost));
    }
    CandidateCostBounds {
        candidate_costs,
        min_cost,
        max_cost,
    }
}

// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exact, direction-aware comparison of portable candidate inventories.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use super::super::{
    CandidateConflict, CandidateCost, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem, CandidateTupleCost,
};
use crate::EntityId;

/// First readable difference between two complete candidate-selection
/// inventories.
///
/// This is deliberately a structural fact rather than a serialized identity.
/// It is used when a portable contradiction proof is checked against the
/// request-owned model, so callers can fix the actual missing or changed fact.
#[derive(
    Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize, thiserror::Error,
)]
pub enum CandidateSelectionStructuralMismatch {
    /// An expected item is absent from the observed inventory.
    #[error("inventory is missing item {item:?}")]
    MissingItem {
        /// Complete missing item fact, including its candidate domain.
        item: Box<CandidateSelectionItem>,
    },
    /// The observed inventory contains an item absent from the expected one.
    #[error("inventory has unexpected item {item:?}")]
    UnexpectedItem {
        /// Complete unexpected item fact, including its candidate domain.
        item: Box<CandidateSelectionItem>,
    },
    /// An expected candidate is absent from its item.
    #[error("inventory is missing candidate {candidate:?} on item {item}")]
    MissingCandidate {
        /// Item owning the missing candidate.
        item: EntityId,
        /// Complete missing candidate fact.
        candidate: Box<CandidateSelectionCandidate>,
    },
    /// The observed inventory contains a candidate absent from its item.
    #[error("inventory has unexpected candidate {candidate:?} on item {item}")]
    UnexpectedCandidate {
        /// Item owning the unexpected candidate.
        item: EntityId,
        /// Complete unexpected candidate fact.
        candidate: Box<CandidateSelectionCandidate>,
    },
    /// Both inventories contain a candidate position with different facts.
    #[error("candidate differs on item {item}: expected {expected:?}, observed {observed:?}")]
    DifferentCandidate {
        /// Item owning the different candidates.
        item: EntityId,
        /// Candidate in the expected inventory.
        expected: Box<CandidateSelectionCandidate>,
        /// Candidate in the observed inventory.
        observed: Box<CandidateSelectionCandidate>,
    },
    /// An expected declared conflict is absent from the observed inventory.
    #[error("inventory is missing conflict {conflict:?}")]
    MissingConflict {
        /// Complete missing conflict fact.
        conflict: Box<CandidateConflict>,
    },
    /// An observed declared conflict is absent from the expected inventory.
    #[error("inventory has unexpected conflict {conflict:?}")]
    UnexpectedConflict {
        /// Complete unexpected conflict fact.
        conflict: Box<CandidateConflict>,
    },
    /// Both inventories contain a conflict position with different facts.
    #[error("conflict differs: expected {expected:?}, observed {observed:?}")]
    DifferentConflict {
        /// Conflict in the expected inventory.
        expected: Box<CandidateConflict>,
        /// Conflict in the observed inventory.
        observed: Box<CandidateConflict>,
    },
    /// An expected scalar cost is absent from the observed inventory.
    #[error("inventory is missing cost {cost:?}")]
    MissingCost {
        /// Complete missing scalar-cost fact.
        cost: Box<CandidateCost>,
    },
    /// An observed scalar cost is absent from the expected inventory.
    #[error("inventory has unexpected cost {cost:?}")]
    UnexpectedCost {
        /// Complete unexpected scalar-cost fact.
        cost: Box<CandidateCost>,
    },
    /// Both inventories contain a scalar cost position with different facts.
    #[error("cost differs: expected {expected:?}, observed {observed:?}")]
    DifferentCost {
        /// Cost in the expected inventory.
        expected: Box<CandidateCost>,
        /// Cost in the observed inventory.
        observed: Box<CandidateCost>,
    },
    /// An expected tuple cost is absent from the observed inventory.
    #[error("inventory is missing tuple cost {cost:?}")]
    MissingTupleCost {
        /// Complete missing tuple-cost fact.
        cost: Box<CandidateTupleCost>,
    },
    /// An observed tuple cost is absent from the expected inventory.
    #[error("inventory has unexpected tuple cost {cost:?}")]
    UnexpectedTupleCost {
        /// Complete unexpected tuple-cost fact.
        cost: Box<CandidateTupleCost>,
    },
    /// Both inventories contain a tuple cost position with different facts.
    #[error("tuple cost differs: expected {expected:?}, observed {observed:?}")]
    DifferentTupleCost {
        /// Tuple cost in the expected inventory.
        expected: Box<CandidateTupleCost>,
        /// Tuple cost in the observed inventory.
        observed: Box<CandidateTupleCost>,
    },
}

pub(super) fn structural_mismatch(
    expected_problem: &CandidateSelectionProblem,
    observed_problem: &CandidateSelectionProblem,
) -> Option<CandidateSelectionStructuralMismatch> {
    let expected_inventory = super::canonical_inventory(expected_problem.clone());
    let observed_inventory = super::canonical_inventory(observed_problem.clone());
    if let Some(mismatch) =
        first_item_mismatch(&expected_inventory.items, &observed_inventory.items)
    {
        return Some(mismatch);
    }
    if let Some(mismatch) =
        first_conflict_mismatch(&expected_inventory.conflicts, &observed_inventory.conflicts)
    {
        return Some(mismatch);
    }
    if let Some(mismatch) =
        first_cost_mismatch(&expected_inventory.costs, &observed_inventory.costs)
    {
        return Some(mismatch);
    }
    first_tuple_cost_mismatch(
        &expected_inventory.tuple_costs,
        &observed_inventory.tuple_costs,
    )
}

fn first_item_mismatch(
    expected: &[CandidateSelectionItem],
    observed: &[CandidateSelectionItem],
) -> Option<CandidateSelectionStructuralMismatch> {
    merge_facts(
        expected,
        observed,
        |left, right| left.id.cmp(&right.id),
        |item| CandidateSelectionStructuralMismatch::MissingItem {
            item: Box::new(item.clone()),
        },
        |item| CandidateSelectionStructuralMismatch::UnexpectedItem {
            item: Box::new(item.clone()),
        },
        |expected_item, observed_item| {
            first_candidate_mismatch(
                &expected_item.id,
                &expected_item.candidates,
                &observed_item.candidates,
            )
        },
    )
}

fn first_candidate_mismatch(
    item: &EntityId,
    expected: &[CandidateSelectionCandidate],
    observed: &[CandidateSelectionCandidate],
) -> Option<CandidateSelectionStructuralMismatch> {
    merge_facts(
        expected,
        observed,
        |left, right| left.id.cmp(&right.id),
        |candidate| CandidateSelectionStructuralMismatch::MissingCandidate {
            item: item.clone(),
            candidate: Box::new(candidate.clone()),
        },
        |candidate| CandidateSelectionStructuralMismatch::UnexpectedCandidate {
            item: item.clone(),
            candidate: Box::new(candidate.clone()),
        },
        |expected_candidate, observed_candidate| {
            if expected_candidate == observed_candidate {
                None
            } else {
                Some(CandidateSelectionStructuralMismatch::DifferentCandidate {
                    item: item.clone(),
                    expected: Box::new(expected_candidate.clone()),
                    observed: Box::new(observed_candidate.clone()),
                })
            }
        },
    )
}

fn first_conflict_mismatch(
    expected: &[CandidateConflict],
    observed: &[CandidateConflict],
) -> Option<CandidateSelectionStructuralMismatch> {
    merge_facts(
        expected,
        observed,
        conflict_key_cmp,
        |conflict| CandidateSelectionStructuralMismatch::MissingConflict {
            conflict: Box::new(conflict.clone()),
        },
        |conflict| CandidateSelectionStructuralMismatch::UnexpectedConflict {
            conflict: Box::new(conflict.clone()),
        },
        |expected_conflict, observed_conflict| {
            if expected_conflict == observed_conflict {
                None
            } else {
                Some(CandidateSelectionStructuralMismatch::DifferentConflict {
                    expected: Box::new(expected_conflict.clone()),
                    observed: Box::new(observed_conflict.clone()),
                })
            }
        },
    )
}

fn first_cost_mismatch(
    expected: &[CandidateCost],
    observed: &[CandidateCost],
) -> Option<CandidateSelectionStructuralMismatch> {
    merge_facts(
        expected,
        observed,
        cost_key_cmp,
        |cost| CandidateSelectionStructuralMismatch::MissingCost {
            cost: Box::new(cost.clone()),
        },
        |cost| CandidateSelectionStructuralMismatch::UnexpectedCost {
            cost: Box::new(cost.clone()),
        },
        |expected_cost, observed_cost| {
            if expected_cost == observed_cost {
                None
            } else {
                Some(CandidateSelectionStructuralMismatch::DifferentCost {
                    expected: Box::new(expected_cost.clone()),
                    observed: Box::new(observed_cost.clone()),
                })
            }
        },
    )
}

fn first_tuple_cost_mismatch(
    expected: &[CandidateTupleCost],
    observed: &[CandidateTupleCost],
) -> Option<CandidateSelectionStructuralMismatch> {
    merge_facts(
        expected,
        observed,
        tuple_cost_key_cmp,
        |cost| CandidateSelectionStructuralMismatch::MissingTupleCost {
            cost: Box::new(cost.clone()),
        },
        |cost| CandidateSelectionStructuralMismatch::UnexpectedTupleCost {
            cost: Box::new(cost.clone()),
        },
        |expected_cost, observed_cost| {
            if expected_cost == observed_cost {
                None
            } else {
                Some(CandidateSelectionStructuralMismatch::DifferentTupleCost {
                    expected: Box::new(expected_cost.clone()),
                    observed: Box::new(observed_cost.clone()),
                })
            }
        },
    )
}

fn merge_facts<T: Ord, M>(
    expected: &[T],
    observed: &[T],
    key_cmp: impl Fn(&T, &T) -> Ordering,
    missing: impl Fn(&T) -> M,
    unexpected: impl Fn(&T) -> M,
    different: impl Fn(&T, &T) -> Option<M>,
) -> Option<M> {
    let mut expected_index = 0;
    let mut observed_index = 0;
    while expected_index < expected.len() && observed_index < observed.len() {
        match key_cmp(&expected[expected_index], &observed[observed_index]) {
            Ordering::Less => return Some(missing(&expected[expected_index])),
            Ordering::Greater => return Some(unexpected(&observed[observed_index])),
            Ordering::Equal => {
                let expected_end = key_run_end(expected, expected_index, &key_cmp);
                let observed_end = key_run_end(observed, observed_index, &key_cmp);
                let mut expected_cursor = expected_index;
                let mut observed_cursor = observed_index;
                let mut first_unmatched_expected = None;
                let mut first_unmatched_observed = None;
                while expected_cursor < expected_end && observed_cursor < observed_end {
                    match expected[expected_cursor].cmp(&observed[observed_cursor]) {
                        Ordering::Less => {
                            first_unmatched_expected.get_or_insert(expected_cursor);
                            expected_cursor += 1;
                        }
                        Ordering::Greater => {
                            first_unmatched_observed.get_or_insert(observed_cursor);
                            observed_cursor += 1;
                        }
                        Ordering::Equal => {
                            expected_cursor += 1;
                            observed_cursor += 1;
                        }
                    }
                }
                if expected_cursor < expected_end {
                    first_unmatched_expected.get_or_insert(expected_cursor);
                }
                if observed_cursor < observed_end {
                    first_unmatched_observed.get_or_insert(observed_cursor);
                }
                match (first_unmatched_expected, first_unmatched_observed) {
                    (Some(expected_offset), Some(observed_offset)) => {
                        if let Some(mismatch) =
                            different(&expected[expected_offset], &observed[observed_offset])
                        {
                            return Some(mismatch);
                        }
                        return Some(missing(&expected[expected_offset]));
                    }
                    (Some(expected_offset), None) => {
                        return Some(missing(&expected[expected_offset]));
                    }
                    (None, Some(observed_offset)) => {
                        return Some(unexpected(&observed[observed_offset]));
                    }
                    (None, None) => {
                        expected_index = expected_end;
                        observed_index = observed_end;
                    }
                }
            }
        }
    }
    expected
        .get(expected_index)
        .map(&missing)
        .or_else(|| observed.get(observed_index).map(&unexpected))
}

fn key_run_end<T>(facts: &[T], start: usize, key_cmp: &impl Fn(&T, &T) -> Ordering) -> usize {
    let mut end = start + 1;
    while end < facts.len() && key_cmp(&facts[start], &facts[end]) == Ordering::Equal {
        end += 1;
    }
    end
}

fn conflict_key_cmp(left: &CandidateConflict, right: &CandidateConflict) -> Ordering {
    left.left
        .cmp(&right.left)
        .then_with(|| left.right.cmp(&right.right))
}

fn cost_key_cmp(left: &CandidateCost, right: &CandidateCost) -> Ordering {
    left.candidate
        .cmp(&right.candidate)
        .then_with(|| left.feature.cmp(&right.feature))
}

fn tuple_cost_key_cmp(left: &CandidateTupleCost, right: &CandidateTupleCost) -> Ordering {
    left.candidates
        .cmp(&right.candidates)
        .then_with(|| left.feature.cmp(&right.feature))
}

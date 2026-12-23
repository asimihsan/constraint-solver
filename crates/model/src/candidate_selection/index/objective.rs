// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Objective indexing and scoring helpers.

#![allow(
    clippy::multiple_inherent_impl,
    reason = "objective operations remain isolated from dense index construction"
)]

use std::collections::BTreeSet;

use crate::{MultiLevelScore, MultiLevelScoreTerm};

use super::super::{
    CandidateSelectionAssignment, CandidateSelectionReferenceUse,
    CandidateSelectionValidationCause, CandidateSelectionValidationError,
};
use super::{CandidateKey, CandidateSelectionIndex};

/// Borrowed dense objective result used to decide whether a leaf enters the
/// bounded ranking pool.
///
/// The selected keys and activation scratch remain borrowed until the caller
/// either drops this value or snapshots it for a retained result. This keeps
/// rejected leaves allocation-free while ensuring a snapshot can only be made
/// from the selection that was actually scored.
pub struct DenseObjectiveScore<'index, 'selection, 'scratch> {
    owner: &'index std::sync::Arc<()>,
    selected: &'selection [CandidateKey],
    active_tuple_indices: &'scratch [usize],
    score: i128,
}

impl DenseObjectiveScore<'_, '_, '_> {
    /// Returns the checked numeric objective used for pool ranking.
    #[must_use]
    pub const fn score(&self) -> i128 {
        self.score
    }

    /// Returns the exact candidate keys used by this score.
    #[must_use]
    pub const fn selected(&self) -> &[CandidateKey] {
        self.selected
    }

    /// Returns the tuple terms active for the selected exact-one assignment.
    #[must_use]
    pub const fn active_tuple_indices(&self) -> &[usize] {
        self.active_tuple_indices
    }

    /// Moves this borrowed result into the heap-owned capability used by
    /// report materialization. Only admitted leaves should call this method.
    #[must_use]
    pub fn snapshot(self) -> EvaluatedSelection {
        EvaluatedSelection {
            owner: std::sync::Arc::clone(self.owner),
            selected: self.selected.to_vec(),
            active_tuple_indices: self.active_tuple_indices.to_vec(),
            score: self.score,
        }
    }
}

/// Heap-owned evaluated selection capability produced by one model index.
///
/// Private ownership and selection fields prevent callers from combining a
/// candidate vector, membership workspace, and objective evaluation from
/// different origins. The index checks the private owner token at the report
/// boundary and returns typed evidence for a mismatch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EvaluatedSelection {
    owner: std::sync::Arc<()>,
    selected: Vec<CandidateKey>,
    active_tuple_indices: Vec<usize>,
    score: i128,
}

impl EvaluatedSelection {
    /// Returns the checked numeric objective used for pool ranking.
    #[must_use]
    pub const fn score(&self) -> i128 {
        self.score
    }

    /// Returns the dense candidate keys in this evaluated assignment.
    #[must_use]
    pub fn selected(&self) -> &[CandidateKey] {
        &self.selected
    }
}

impl CandidateSelectionIndex {
    /// Scores selected candidate keys using the candidate-selection estimate schema.
    ///
    /// Selected keys should come from this index, normally from
    /// `selected_candidate_keys`, `candidate_key_at`, or backend search stacks.
    pub fn score_candidate_keys(
        &self,
        selected: &[CandidateKey],
    ) -> Result<MultiLevelScore, CandidateSelectionValidationError> {
        let mut selected_membership = vec![0_u32; self.candidate_by_ref.len()];
        let mut membership_generation = 0_u32;
        let mut active_tuple_indices = Vec::with_capacity(self.tuple_costs.len());
        let evaluation = self.dense_objective_score(
            selected,
            &mut selected_membership,
            &mut membership_generation,
            &mut active_tuple_indices,
        )?;
        self.materialize_evaluated_selection(&evaluation.snapshot())
            .map(|(_, score)| score)
    }

    /// Materializes assignment and portable score from one index-owned
    /// evaluated selection capability.
    pub fn materialize_evaluated_selection(
        &self,
        evaluation: &EvaluatedSelection,
    ) -> Result<(CandidateSelectionAssignment, MultiLevelScore), CandidateSelectionValidationError>
    {
        if !std::sync::Arc::ptr_eq(&self.objective_identity, &evaluation.owner) {
            return Err(CandidateSelectionValidationError::from_cause(
                CandidateSelectionValidationCause::DenseEvaluationOwnerMismatch,
            ));
        }
        let mut selected_membership = vec![false; self.candidate_by_ref.len()];
        for candidate in &evaluation.selected {
            selected_membership[candidate.global_index()] = true;
        }
        let mut terms = Vec::new();
        for indexed in self
            .costs
            .iter()
            .filter(|indexed| selected_membership[indexed.candidate().global_index()])
        {
            let cost = indexed.cost();
            terms.push(MultiLevelScoreTerm::new(
                cost.feature.clone(),
                "cost",
                cost.weight,
                cost.value,
                cost.description.clone(),
            ));
        }
        for tuple_index in &evaluation.active_tuple_indices {
            let indexed = &self.tuple_costs[*tuple_index];
            let cost = indexed.cost();
            terms.push(MultiLevelScoreTerm::new(
                cost.feature.clone(),
                "cost",
                cost.weight,
                cost.value,
                cost.description.clone(),
            ));
        }
        let score =
            MultiLevelScore::from_terms(self.score_schema.clone(), terms).map_err(|error| {
                CandidateSelectionValidationError::from_cause(
                    CandidateSelectionValidationCause::ScoreSchema(error),
                )
            })?;
        let actual = i128::from(score.values()[1]);
        if actual != evaluation.score {
            return Err(CandidateSelectionValidationError::from_cause(
                CandidateSelectionValidationCause::DenseScoreMismatch {
                    expected: evaluation.score,
                    actual,
                },
            ));
        }
        Ok((
            self.assignment_from_candidate_keys(&evaluation.selected),
            score,
        ))
    }

    /// Scores a public assignment through this existing index.
    pub fn score_assignment(
        &self,
        assignment: &CandidateSelectionAssignment,
    ) -> Result<MultiLevelScore, CandidateSelectionValidationError> {
        self.score_candidate_keys(&self.selected_candidate_keys(assignment))
    }

    /// Computes the dense objective used by graph-backend warm ranking.
    ///
    /// This deliberately avoids allocating presentation score terms at every
    /// leaf. Callers materialize the portable [`MultiLevelScore`] only for the
    /// bounded retained pool. Tuple membership is checked against caller-owned
    /// dense generation marks, so inactive interactions contribute exactly
    /// zero without a per-leaf membership allocation, full bitset clear, or
    /// linear selected-key scan. The bounded retained pool owns the activation
    /// snapshots needed for later report materialization.
    pub fn dense_objective_score<'index, 'selection, 'scratch>(
        &'index self,
        selected: &'selection [CandidateKey],
        selected_membership: &'scratch mut [u32],
        membership_generation: &mut u32,
        active_tuple_indices: &'scratch mut Vec<usize>,
    ) -> Result<DenseObjectiveScore<'index, 'selection, 'scratch>, CandidateSelectionValidationError>
    where
        'index: 'selection,
    {
        if selected_membership.len() != self.candidate_by_ref.len() {
            return Err(CandidateSelectionValidationError::from_cause(
                CandidateSelectionValidationCause::DenseMembershipLength {
                    expected: self.candidate_by_ref.len(),
                    actual: selected_membership.len(),
                },
            ));
        }
        active_tuple_indices.clear();
        let unary = selected.iter().try_fold(0_i128, |total, candidate| {
            total
                .checked_add(self.unary_contribution(*candidate))
                .ok_or_else(|| {
                    CandidateSelectionValidationError::from_cause(
                        CandidateSelectionValidationCause::ObjectiveOverflow,
                    )
                })
        })?;
        if self.tuple_costs.is_empty() {
            return Ok(DenseObjectiveScore {
                owner: &self.objective_identity,
                selected,
                active_tuple_indices,
                score: unary,
            });
        }
        let generation = membership_generation.checked_add(1).unwrap_or_else(|| {
            // A u32 generation can only wrap after billions of tuple-bearing
            // leaves. Clear once at the boundary so stale marks cannot become
            // active, then restart at one without making this hot path fallible.
            selected_membership.fill(0);
            1
        });
        *membership_generation = generation;
        for candidate in selected {
            selected_membership[candidate.global_index()] = generation;
        }
        let score =
            self.tuple_costs
                .iter()
                .enumerate()
                .filter(|tuple| {
                    tuple.1.candidates().iter().all(|candidate| {
                        selected_membership[candidate.global_index()] == generation
                    })
                })
                .try_fold(unary, |total, (tuple_index, tuple)| {
                    active_tuple_indices.push(tuple_index);
                    total
                        .checked_add(tuple.cost().contribution())
                        .ok_or_else(|| {
                            CandidateSelectionValidationError::from_cause(
                                CandidateSelectionValidationCause::ObjectiveOverflow,
                            )
                        })
                })?;
        Ok(DenseObjectiveScore {
            owner: &self.objective_identity,
            selected,
            active_tuple_indices,
            score,
        })
    }

    pub(super) fn add_costs(&mut self) -> Result<(), CandidateSelectionValidationError> {
        for cost in &self.problem.costs {
            let candidate = self.checked_candidate_key(&cost.candidate, |missing| {
                (CandidateSelectionReferenceUse::Cost, missing)
            })?;
            self.costs
                .push(super::IndexedCandidateCost::new(candidate, cost.clone()));
            let contribution = i128::from(cost.weight) * i128::from(cost.value);
            if let Some(total) = self.unary_contributions.get_mut(candidate.global_index()) {
                *total = total.checked_add(contribution).ok_or_else(|| {
                    CandidateSelectionValidationError::from_cause(
                        CandidateSelectionValidationCause::ObjectiveOverflow,
                    )
                })?;
            }
        }
        Ok(())
    }

    pub(super) fn add_tuple_costs(&mut self) -> Result<(), CandidateSelectionValidationError> {
        let mut terms = BTreeSet::new();
        for cost in &self.problem.tuple_costs {
            if cost.candidates.len() < 2 {
                return Err(CandidateSelectionValidationError::from_cause(
                    CandidateSelectionValidationCause::TupleArity {
                        feature: cost.feature.clone(),
                        actual: cost.candidates.len(),
                    },
                ));
            }
            if cost.sources.is_empty() {
                return Err(CandidateSelectionValidationError::from_cause(
                    CandidateSelectionValidationCause::TupleNoSources {
                        feature: cost.feature.clone(),
                    },
                ));
            }
            let mut indexed_candidates = Vec::with_capacity(cost.candidates.len());
            let mut seen_candidates = BTreeSet::new();
            let mut seen_items = BTreeSet::new();
            for reference in &cost.candidates {
                let candidate = self.checked_candidate_key(reference, |missing| {
                    (CandidateSelectionReferenceUse::TupleCost, missing)
                })?;
                if !seen_candidates.insert(candidate) {
                    return Err(CandidateSelectionValidationError::from_cause(
                        CandidateSelectionValidationCause::TupleDuplicateCandidate {
                            feature: cost.feature.clone(),
                            candidate: reference.clone(),
                        },
                    ));
                }
                if !seen_items.insert(candidate.item()) {
                    return Err(CandidateSelectionValidationError::from_cause(
                        CandidateSelectionValidationCause::TupleDuplicateItem {
                            feature: cost.feature.clone(),
                            item: reference.item.clone(),
                        },
                    ));
                }
                indexed_candidates.push(candidate);
            }
            indexed_candidates.sort();
            if !terms.insert((indexed_candidates.clone(), cost.feature.clone())) {
                return Err(CandidateSelectionValidationError::from_cause(
                    CandidateSelectionValidationCause::DuplicateTupleCost {
                        feature: cost.feature.clone(),
                    },
                ));
            }
            self.tuple_costs.push(super::IndexedCandidateTupleCost::new(
                indexed_candidates,
                cost.clone(),
            ));
        }
        Ok(())
    }

    pub(super) fn validate_objective_bounds(
        &self,
    ) -> Result<(), CandidateSelectionValidationError> {
        let mut lower = 0_i64;
        let mut upper = 0_i64;
        for contribution in self.objective_contributions()? {
            if contribution < 0 {
                lower = lower.checked_add(contribution).ok_or_else(|| {
                    CandidateSelectionValidationError::from_cause(
                        CandidateSelectionValidationCause::ObjectiveUnderflow,
                    )
                })?;
            } else {
                upper = upper.checked_add(contribution).ok_or_else(|| {
                    CandidateSelectionValidationError::from_cause(
                        CandidateSelectionValidationCause::ObjectiveOverflow,
                    )
                })?;
            }
        }
        Ok(())
    }

    fn objective_contributions(&self) -> Result<Vec<i64>, CandidateSelectionValidationError> {
        let mut contributions = Vec::with_capacity(self.costs.len() + self.tuple_costs.len());
        for indexed in &self.costs {
            let cost = indexed.cost();
            contributions.push(checked_contribution(
                cost.weight,
                cost.value,
                &cost.feature,
            )?);
        }
        for indexed in &self.tuple_costs {
            let cost = indexed.cost();
            contributions.push(checked_contribution(
                cost.weight,
                cost.value,
                &cost.feature,
            )?);
        }
        Ok(contributions)
    }
}

fn checked_contribution(
    weight: i64,
    value: i64,
    feature: &crate::FeatureKey,
) -> Result<i64, CandidateSelectionValidationError> {
    weight.checked_mul(value).ok_or_else(|| {
        CandidateSelectionValidationError::from_cause(
            CandidateSelectionValidationCause::ContributionOverflow {
                feature: feature.clone(),
            },
        )
    })
}

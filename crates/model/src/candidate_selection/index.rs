// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Backend SPI for validated candidate-selection indexes.

#![allow(
    clippy::multiple_inherent_impl,
    reason = "index construction and query methods are split by concept-owned modules"
)]

#[path = "index/build.rs"]
mod build;
#[path = "index/objective.rs"]
mod objective;
#[path = "index/shape.rs"]
mod shape;
#[path = "index/types.rs"]
mod types;

use rustc_hash::FxHashMap;
use std::sync::Arc;

#[cfg(test)]
thread_local! {
    static VALIDATION_PASSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

use super::{
    CandidateRef, CandidateSelectionAssignment, CandidateSelectionProblem,
    CandidateSelectionValidationCause, CandidateSelectionValidationError,
};
use crate::{DenseComponents, DensePartition, EntityId, ScoreSchema};

pub use objective::{DenseObjectiveScore, EvaluatedSelection};
pub use shape::CandidateSelectionProblemShape;
pub use types::{
    CandidateKey, CandidateSelectionIndexStats, IndexedCandidateConflict, IndexedCandidateCost,
    IndexedCandidateTupleCost, ItemKey,
};

#[cfg(test)]
#[path = "index/objective_tests.rs"]
mod objective_tests;

/// Backend-SPI validated normalized view of a candidate-selection problem.
///
/// The public model remains string-ID based. This index is the backend-facing
/// bridge: it validates the problem once, gives solvers cheap `Copy` keys, and
/// maps those keys back to stable public IDs for reports and diagnostics.
#[derive(Debug)]
pub struct CandidateSelectionIndex {
    problem: CandidateSelectionProblem,
    items: Vec<IndexedItem>,
    // Both ID-lookup maps may be hash maps despite the repo-wide
    // ordered-iteration determinism contract: every access is an insert, a
    // keyed get, or len() -- verified over this module and its submodules --
    // so no iteration order can reach reports or evidence. FxHash is safe
    // because keys are trusted problem-owned identifiers.
    item_by_id: FxHashMap<String, ItemKey>,
    candidate_by_ref: FxHashMap<(String, String), CandidateKey>,
    conflicts: Vec<IndexedCandidateConflict>,
    components: DenseComponents,
    costs: Vec<IndexedCandidateCost>,
    tuple_costs: Vec<IndexedCandidateTupleCost>,
    unary_contributions: Vec<i128>,
    score_schema: ScoreSchema,
    canonical_item_keys: Vec<ItemKey>,
    objective_identity: Arc<()>,
}

#[derive(Debug)]
struct IndexedItem {
    key: ItemKey,
    candidates: Vec<CandidateKey>,
    canonical_candidates: Vec<CandidateKey>,
}

impl CandidateSelectionIndex {
    /// Validates and indexes a candidate-selection problem.
    ///
    /// This constructor preserves the public validator's error surface for
    /// duplicate item IDs, empty candidate domains, duplicate scoped candidate
    /// IDs, invalid conflicts, and structurally invalid costs.
    pub fn new(
        problem: &CandidateSelectionProblem,
    ) -> Result<Self, CandidateSelectionValidationError> {
        #[cfg(test)]
        VALIDATION_PASSES.with(|passes| passes.set(passes.get() + 1));
        if problem.name.is_empty() {
            return Err(CandidateSelectionValidationError::from_cause(
                CandidateSelectionValidationCause::EmptyProblemIdentity {
                    byte_len: problem.name.len(),
                },
            ));
        }
        let score_schema = ScoreSchema::new(
            "constraint-solver:candidate-selection-estimate",
            1,
            ["violations", "cost"],
        )
        .map_err(|error| {
            CandidateSelectionValidationError::from_cause(
                CandidateSelectionValidationCause::ScoreSchema(error),
            )
        })?;
        #[expect(
            clippy::as_conversions,
            reason = "actual supported native64/WASM32 usize cardinality widens to u64; DenseComponents still admits its complete count/layout"
        )]
        let vertex_count = problem.items.len() as u64;
        let components = DenseComponents::try_new(vertex_count).map_err(|cause| {
            CandidateSelectionValidationError::from_cause(
                CandidateSelectionValidationCause::DenseComponents(cause),
            )
        })?;
        let owned_problem = problem.clone();
        let mut index = Self {
            problem: owned_problem,
            items: Vec::with_capacity(problem.items.len()),
            item_by_id: FxHashMap::default(),
            candidate_by_ref: FxHashMap::default(),
            conflicts: Vec::with_capacity(problem.conflicts.len()),
            components,
            costs: Vec::with_capacity(problem.costs.len()),
            tuple_costs: Vec::with_capacity(problem.tuple_costs.len()),
            unary_contributions: Vec::new(),
            score_schema,
            canonical_item_keys: Vec::with_capacity(problem.items.len()),
            objective_identity: Arc::new(()),
        };
        index.add_items()?;
        index.add_conflicts()?;
        index.add_costs()?;
        index.add_tuple_costs()?;
        index.validate_objective_bounds()?;
        index.canonical_item_keys = index.items.iter().map(|item| item.key).collect();
        let item_ids = index
            .problem
            .items
            .iter()
            .map(|item| item.id.clone())
            .collect::<Vec<_>>();
        index.canonical_item_keys.sort_by(|left, right| {
            item_ids[left.index()]
                .cmp(&item_ids[right.index()])
                .then_with(|| left.cmp(right))
        });
        Ok(index)
    }

    #[cfg(test)]
    pub(crate) fn reset_validation_passes() {
        VALIDATION_PASSES.with(|passes| passes.set(0));
    }

    #[cfg(test)]
    pub(crate) fn validation_passes() -> usize {
        VALIDATION_PASSES.with(std::cell::Cell::get)
    }

    /// Returns the source problem.
    #[must_use]
    pub const fn problem(&self) -> &CandidateSelectionProblem {
        &self.problem
    }

    /// Returns deterministic size counters for diagnostics or report-only
    /// performance measurements.
    #[must_use]
    pub fn stats(&self) -> CandidateSelectionIndexStats {
        CandidateSelectionIndexStats {
            item_count: self.items.len(),
            candidate_count: self.candidate_by_ref.len(),
            conflict_count: self.conflicts.len(),
            cost_count: self.costs.len(),
            tuple_cost_count: self.tuple_costs.len(),
        }
    }

    /// Iterates item keys in public problem order.
    pub fn item_keys(&self) -> impl ExactSizeIterator<Item = ItemKey> + '_ {
        self.items.iter().map(|item| item.key)
    }

    /// Iterates item keys in canonical public-ID order.
    ///
    /// Backend search and tie-breaking should use this order. The ordinary
    /// [`Self::item_keys`] iterator remains source order because dense backend
    /// variables are indexed by the validated source ordinal.
    pub fn canonical_item_keys(&self) -> impl ExactSizeIterator<Item = ItemKey> + '_ {
        self.canonical_item_keys.iter().copied()
    }

    /// Returns the canonical item key at a public-ID ordinal.
    #[must_use]
    pub fn canonical_item_key_at(&self, index: usize) -> Option<ItemKey> {
        self.canonical_item_keys.get(index).copied()
    }

    /// Returns the number of indexed items.
    #[must_use]
    pub const fn item_count(&self) -> usize {
        self.items.len()
    }

    /// Returns the item key at a deterministic source-problem ordinal.
    #[must_use]
    pub fn item_key_at(&self, index: usize) -> Option<ItemKey> {
        self.items.get(index).map(|item| item.key)
    }

    /// Returns the indexed key for a public item ID.
    #[must_use]
    pub fn item_key_by_str(&self, item: impl AsRef<str>) -> Option<ItemKey> {
        self.item_by_id.get(item.as_ref()).copied()
    }

    /// Returns whether a public item ID is known to this index.
    #[must_use]
    pub fn contains_item(&self, item: impl AsRef<str>) -> bool {
        self.item_key_by_str(item).is_some()
    }

    /// Returns all candidate keys for an item in public problem order.
    #[must_use]
    pub fn candidate_keys_for_item(&self, item: ItemKey) -> &[CandidateKey] {
        &self.items[item.index()].candidates
    }

    /// Returns all candidate keys for an item in canonical public-ID order.
    #[must_use]
    pub fn canonical_candidate_keys_for_item(&self, item: ItemKey) -> &[CandidateKey] {
        &self.items[item.index()].canonical_candidates
    }

    /// Returns the number of candidates for an item.
    #[must_use]
    pub fn candidate_count_for_item(&self, item: ItemKey) -> usize {
        self.candidate_keys_for_item(item).len()
    }

    /// Returns the candidate key for a scoped ordinal.
    #[must_use]
    pub fn candidate_key_at(&self, item: ItemKey, ordinal: usize) -> Option<CandidateKey> {
        self.candidate_keys_for_item(item).get(ordinal).copied()
    }

    /// Returns the canonical candidate key at a public-ID ordinal.
    #[must_use]
    pub fn canonical_candidate_key_at(
        &self,
        item: ItemKey,
        ordinal: usize,
    ) -> Option<CandidateKey> {
        self.canonical_candidate_keys_for_item(item)
            .get(ordinal)
            .copied()
    }

    /// Returns the deterministic public-ID assignment key for selected keys.
    #[must_use]
    pub fn canonical_assignment_key(&self, selected: &[CandidateKey]) -> Vec<(EntityId, EntityId)> {
        let mut by_item = selected
            .iter()
            .copied()
            .map(|candidate| {
                (
                    candidate.item(),
                    self.item_id(candidate.item()).clone(),
                    self.candidate_id(candidate).clone(),
                )
            })
            .collect::<Vec<_>>();
        by_item.sort_by(|left, right| left.1.cmp(&right.1).then_with(|| left.0.cmp(&right.0)));
        by_item
            .into_iter()
            .map(|(_item, item_id, candidate_id)| (item_id, candidate_id))
            .collect()
    }

    /// Returns deterministic model shape evidence for this validated index.
    #[must_use]
    pub fn problem_shape(&self) -> CandidateSelectionProblemShape {
        CandidateSelectionProblemShape::from_index(self)
    }

    pub(super) fn min_domain_width(&self) -> usize {
        self.items
            .iter()
            .map(|item| item.candidates.len())
            .min()
            .unwrap_or(0)
    }

    pub(super) fn max_domain_width(&self) -> usize {
        self.items
            .iter()
            .map(|item| item.candidates.len())
            .max()
            .unwrap_or(0)
    }

    pub(super) fn cartesian_product(&self) -> Option<u128> {
        self.items.iter().try_fold(1_u128, |product, item| {
            product.checked_mul(u128::try_from(item.candidates.len()).unwrap_or(u128::MAX))
        })
    }

    /// Returns the public item ID for an indexed item.
    #[must_use]
    pub fn item_id(&self, item: ItemKey) -> &EntityId {
        &self.problem.items[item.index()].id
    }

    /// Returns the public candidate ID for an indexed candidate.
    #[must_use]
    pub fn candidate_id(&self, candidate: CandidateKey) -> &EntityId {
        &self.problem.items[candidate.item().index()].candidates[candidate.index()].id
    }

    /// Materializes a public candidate reference for diagnostics or evidence.
    #[must_use]
    pub fn candidate_ref(&self, candidate: CandidateKey) -> CandidateRef {
        CandidateRef::new(
            self.item_id(candidate.item()).clone(),
            self.candidate_id(candidate).clone(),
        )
    }

    /// Materializes a public candidate reference only when every dense operand is in range.
    #[must_use]
    pub fn try_candidate_ref(&self, candidate: CandidateKey) -> Option<CandidateRef> {
        let item = self.problem.items.get(candidate.item().index())?;
        let value = item.candidates.get(candidate.index())?;
        Some(CandidateRef::new(item.id.clone(), value.id.clone()))
    }

    /// Returns the indexed key for a public candidate reference.
    #[must_use]
    pub fn candidate_key(&self, reference: &CandidateRef) -> Option<CandidateKey> {
        self.candidate_key_by_str(&reference.item, &reference.candidate)
    }

    /// Returns the indexed key for public item and candidate IDs.
    #[must_use]
    pub fn candidate_key_by_str(
        &self,
        item: impl AsRef<str>,
        candidate: impl AsRef<str>,
    ) -> Option<CandidateKey> {
        self.candidate_by_ref
            .get(&(item.as_ref().to_owned(), candidate.as_ref().to_owned()))
            .copied()
    }

    /// Partitions source item ordinals by their hard cross-item conflicts.
    ///
    /// Isolated items are singleton components. Soft tuple costs can couple
    /// these components and must be accounted for before solving independently.
    #[must_use]
    pub fn component_partition(&self) -> DensePartition {
        self.components.partition()
    }

    /// Returns indexed hard conflicts in deterministic source order.
    #[must_use]
    pub fn conflicts(&self) -> &[IndexedCandidateConflict] {
        &self.conflicts
    }

    /// Returns indexed soft costs in deterministic source order.
    #[must_use]
    pub fn costs(&self) -> &[IndexedCandidateCost] {
        &self.costs
    }

    /// Returns indexed soft tuple costs in deterministic source order.
    #[must_use]
    pub fn tuple_costs(&self) -> &[IndexedCandidateTupleCost] {
        &self.tuple_costs
    }

    /// Returns the precomputed numeric unary contribution for a candidate.
    #[must_use]
    pub fn unary_contribution(&self, candidate: CandidateKey) -> i128 {
        self.unary_contributions
            .get(candidate.global_index())
            .copied()
            .unwrap_or_default()
    }

    /// Returns selected candidate keys from a public assignment.
    ///
    /// Unknown public item/candidate pairs are ignored. That preserves the
    /// legacy scoring behavior, where unknown selections did not match any
    /// candidate costs or conflicts.
    #[must_use]
    pub fn selected_candidate_keys(
        &self,
        assignment: &CandidateSelectionAssignment,
    ) -> Vec<CandidateKey> {
        assignment
            .choices
            .iter()
            .filter_map(|(item, candidate)| self.candidate_key_by_str(item, candidate))
            .collect()
    }

    /// Returns whether selected candidate keys satisfy indexed hard conflicts.
    #[must_use]
    pub fn conflicts_hold_for_keys(&self, selected: &[CandidateKey]) -> bool {
        self.violated_conflicts_for_keys(selected).next().is_none()
    }

    /// Iterates hard conflicts violated by selected candidate keys.
    pub fn violated_conflicts_for_keys<'index>(
        &'index self,
        selected: &'index [CandidateKey],
    ) -> impl Iterator<Item = IndexedCandidateConflict> + 'index {
        self.conflicts
            .iter()
            .copied()
            .filter(move |conflict| contains_both(selected, conflict.left(), conflict.right()))
    }

    /// Iterates hard conflicts violated by a public assignment.
    pub fn violated_conflicts_for_assignment<'index>(
        &'index self,
        assignment: &'index CandidateSelectionAssignment,
    ) -> impl Iterator<Item = IndexedCandidateConflict> + 'index {
        let selected = self.selected_candidate_keys(assignment);
        self.conflicts
            .iter()
            .copied()
            .filter(move |conflict| contains_both(&selected, conflict.left(), conflict.right()))
    }

    /// Materializes a public assignment from selected candidate keys.
    #[must_use]
    pub fn assignment_from_candidate_keys(
        &self,
        selected: &[CandidateKey],
    ) -> CandidateSelectionAssignment {
        let mut assignment = CandidateSelectionAssignment::default();
        for candidate in selected.iter().copied() {
            assignment.insert(
                self.item_id(candidate.item()).clone(),
                self.candidate_id(candidate).clone(),
            );
        }
        assignment
    }
}

fn contains_both(selected: &[CandidateKey], left: CandidateKey, right: CandidateKey) -> bool {
    selected.contains(&left) && selected.contains(&right)
}

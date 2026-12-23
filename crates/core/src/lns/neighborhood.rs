// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Neighborhood selection contracts.

use std::num::NonZeroUsize;

use serde::{Deserialize, Serialize};

use crate::{
    CpSolveBudget, EntityId, LnsOperatorId, RegionKey, RepairMode, RepairPoolOptions, SelectorId,
    SourceLabel,
};

use super::{
    NeighborhoodDifficultyDecision, NeighborhoodExpansion, NeighborhoodFeedback,
    NeighborhoodSamplingDecision,
    operator_selection::{
        LnsOperatorAction, NeighborhoodSelectionAttempt, OperatorSelectionEvidence,
    },
};

/// Stable destroy/repair scope selected for one LNS iteration.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Neighborhood {
    /// Stable neighborhood name for evidence.
    pub name: String,
    /// Stable producer or child selector ID that produced this neighborhood.
    ///
    /// When an operator portfolio selected the neighborhood, the selected
    /// operator action is recorded in [`Self::operator_selection`].
    #[serde(default)]
    pub selector_id: Option<SelectorId>,
    /// Domain entities that repair may change.
    pub free_entities: Vec<EntityId>,
    /// Domain entities preserved outside the repair scope.
    pub frozen_entities: Vec<EntityId>,
    /// Dirty regions associated with the selected scope.
    pub dirty_regions: Vec<RegionKey>,
    /// Deterministic reason the selector chose this scope.
    pub reason: String,
    /// Stable domain source labels that explain generated option sets.
    #[serde(default)]
    pub source_labels: Vec<SourceLabel>,
    /// Typed evidence for entities added after a previous failure explanation.
    #[serde(default)]
    pub expansions: Vec<NeighborhoodExpansion>,
    /// Target size/severity decision applied by the selector.
    #[serde(default)]
    pub difficulty_decision: Option<NeighborhoodDifficultyDecision>,
    /// Sampling, ranking, and repair-budget decision that selected this scope.
    #[serde(default)]
    pub sampling_decision: Option<NeighborhoodSamplingDecision>,
    /// Typed operator-selection evidence that chose this neighborhood.
    #[serde(default)]
    pub operator_selection: Option<OperatorSelectionEvidence>,
}

/// A child selector's immutable repair-pool-width contract.
///
/// This capability is queried only while constructing a proposal bound. It
/// must not advance selector state or inspect the problem being searched.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RepairPoolBoundCapability {
    /// The selector uses the canonical [`RepairPoolOptions::default`] width.
    UsesDefault,
    /// The selector always requests this explicit repair-pool width.
    Explicit(NonZeroUsize),
    /// The selector chooses its repair-pool width dynamically, so no static
    /// authoritative bound is available.
    UnsupportedDynamicRepairPool,
}

impl Neighborhood {
    /// Creates a neighborhood with free entities.
    #[must_use]
    pub fn new(name: impl Into<String>, free_entities: Vec<EntityId>) -> Self {
        Self {
            name: name.into(),
            selector_id: None,
            free_entities,
            frozen_entities: Vec::new(),
            dirty_regions: Vec::new(),
            reason: String::new(),
            source_labels: Vec::new(),
            expansions: Vec::new(),
            difficulty_decision: None,
            sampling_decision: None,
            operator_selection: None,
        }
    }

    /// Adds the stable producer or child selector identity that produced the
    /// neighborhood.
    #[must_use]
    pub fn with_selector_id(mut self, selector_id: impl Into<SelectorId>) -> Self {
        self.selector_id = Some(selector_id.into());
        self
    }

    /// Adds frozen entities to the neighborhood evidence.
    #[must_use]
    pub fn with_frozen_entities(mut self, frozen_entities: Vec<EntityId>) -> Self {
        self.frozen_entities = frozen_entities;
        self
    }

    /// Adds dirty regions to the neighborhood evidence.
    #[must_use]
    pub fn with_dirty_regions(mut self, dirty_regions: Vec<RegionKey>) -> Self {
        self.dirty_regions = dirty_regions;
        self
    }

    /// Adds a deterministic selection reason.
    #[must_use]
    pub fn with_reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = reason.into();
        self
    }

    /// Adds a stable source label for generated options.
    #[must_use]
    pub fn with_source_label(mut self, source_label: impl Into<SourceLabel>) -> Self {
        self.source_labels.push(source_label.into());
        self
    }

    /// Adds typed evidence that this scope expanded from a smaller neighborhood.
    #[must_use]
    pub fn with_expansion(mut self, expansion: NeighborhoodExpansion) -> Self {
        self.expansions.push(expansion);
        self
    }

    /// Adds the target size/severity decision used to shape this neighborhood.
    #[must_use]
    pub fn with_difficulty_decision(mut self, decision: NeighborhoodDifficultyDecision) -> Self {
        self.difficulty_decision = Some(decision);
        self
    }

    /// Adds the sampling/ranking decision that selected this neighborhood.
    #[must_use]
    pub fn with_sampling_decision(mut self, decision: NeighborhoodSamplingDecision) -> Self {
        self.sampling_decision = Some(decision);
        self
    }

    /// Adds the operator-selection evidence that chose this neighborhood.
    #[must_use]
    pub fn with_operator_selection(mut self, evidence: OperatorSelectionEvidence) -> Self {
        self.operator_selection = Some(evidence);
        self
    }

    /// Returns the selected repair budget allocation, when this neighborhood
    /// came from a sampling/ranking decision.
    #[must_use]
    pub fn sampled_repair_budget(&self) -> Option<CpSolveBudget> {
        self.selected_operator_action()
            .and_then(|action| action.repair_budget)
            .or_else(|| {
                self.sampling_decision
                    .as_ref()
                    .and_then(NeighborhoodSamplingDecision::selected_allocation)
                    .map(|allocation| allocation.repair_budget)
            })
    }

    fn selected_operator_action(&self) -> Option<&LnsOperatorAction> {
        self.operator_selection
            .as_ref()
            .map(OperatorSelectionEvidence::selected_action)
    }

    /// Returns the selected operator action ID, when an operator portfolio
    /// chose this neighborhood.
    #[must_use]
    pub fn selected_operator_id(&self) -> Option<&LnsOperatorId> {
        self.selected_operator_action()
            .map(|action| &action.operator_id)
    }

    /// Returns the selected repair mode, when this neighborhood came from a
    /// sampling/ranking decision.
    #[must_use]
    pub fn sampled_repair_mode(&self) -> Option<RepairMode> {
        self.selected_operator_action()
            .and_then(|action| action.repair_mode)
            .or_else(|| {
                self.sampling_decision
                    .as_ref()
                    .and_then(NeighborhoodSamplingDecision::selected_allocation)
                    .map(|allocation| allocation.repair_mode)
            })
    }

    /// Returns the selected repair-pool request, when this neighborhood came
    /// from a sampling/ranking decision.
    #[must_use]
    pub fn sampled_repair_pool(&self) -> Option<RepairPoolOptions> {
        self.selected_operator_action()
            .and_then(|action| action.repair_pool)
            .or_else(|| {
                self.sampling_decision
                    .as_ref()
                    .and_then(NeighborhoodSamplingDecision::selected_allocation)
                    .map(|allocation| allocation.repair_pool)
            })
    }
}

/// Selects one bounded LNS neighborhood for an initialized domain state.
pub trait NeighborhoodSelector<P: ?Sized> {
    /// Stable selector ID used in evidence reports.
    fn selector_id(&self) -> &str {
        "selector"
    }

    /// Returns the selector's behavior-inert repair-pool-width capability.
    ///
    /// Implementations that do not publish a static contract remain
    /// unsupported rather than being guessed from observed neighborhoods.
    fn repair_pool_bound_capability(&self) -> RepairPoolBoundCapability {
        RepairPoolBoundCapability::UnsupportedDynamicRepairPool
    }

    /// Returns the finalized repair-pool maximum governing this selected
    /// neighborhood, when the selector publishes static bound authority.
    fn selected_repair_pool_bound(
        &self,
        _neighborhood: &Neighborhood,
    ) -> Option<RepairPoolOptions> {
        match self.repair_pool_bound_capability() {
            RepairPoolBoundCapability::UsesDefault => Some(RepairPoolOptions::default()),
            RepairPoolBoundCapability::Explicit(maximum) => Some(RepairPoolOptions::up_to(maximum)),
            RepairPoolBoundCapability::UnsupportedDynamicRepairPool => None,
        }
    }

    /// Returns the next neighborhood, or `None` when no useful scope remains.
    fn select(&mut self, problem: &P, iteration: u64, seed: u64) -> Option<Neighborhood>;

    /// Returns an evidence-rich result for one otherwise identical invocation.
    ///
    /// The default maps legacy `Some`/`None` honestly and attaches no domain
    /// references. Implementations may override this method to distinguish
    /// closed no-proposal outcomes and publish caller-owned evidence refs.
    fn select_attempt(
        &mut self,
        problem: &P,
        iteration: u64,
        seed: u64,
    ) -> NeighborhoodSelectionAttempt {
        self.select(problem, iteration, seed).map_or_else(
            || {
                NeighborhoodSelectionAttempt::ineligible(
                    crate::OperatorVisitIneligibleReason::SelectorReturnedNoNeighborhood,
                )
            },
            NeighborhoodSelectionAttempt::selected,
        )
    }

    /// Returns a bounded pure-exploration portfolio sweep, when supported.
    ///
    /// A sweep lists neighborhoods eligible at the current probe state. The
    /// `rounds` argument requests repeated deterministic samples from that same
    /// state; stochastic or capped selectors should vary local candidates by
    /// seed while deterministic selectors may return the same neighborhood.
    /// The LNS shell evaluates each probe with scratch acceptance/memory/score
    /// state, restores the phase root or accepted prefix between probes, and
    /// commits at most one winning sequence into the live run.
    ///
    /// Implementations must keep this method free of live learning, reward, or
    /// cursor side effects. Any mutable scratch needed to build the returned
    /// neighborhoods must be local to the call; live selector feedback still
    /// arrives through [`NeighborhoodSelector::feedback`] for the committed
    /// winner only.
    fn exploration_sweep(
        &mut self,
        _problem: &P,
        _iteration: u64,
        _seed: u64,
        _rounds: u64,
    ) -> Option<Vec<Neighborhood>> {
        None
    }

    /// Receives the outcome from the selected neighborhood.
    fn feedback(&mut self, _feedback: &NeighborhoodFeedback) {}
}

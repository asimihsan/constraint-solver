// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Operator-selection slot state.

use std::{collections::BTreeMap, num::NonZeroU32};

use super::super::{
    Neighborhood, NeighborhoodFeedback, NeighborhoodSelector, OperatorCreditAssignment,
    OperatorRewardSummary,
};
use super::dirichlet_prior_table::DirichletPriorTable;
use super::dirichlet_ts::{DirichletDecayContext, DiscountedDirichletArmState};
use super::error::OperatorSelectionConfigError;
use super::model::LnsOperatorAction;
use super::policy::SegmentedRouletteConfig;
use super::reward_source::OperatorRewardSummaryObservation;
use super::segment::{OperatorRewardReaction, OperatorSegmentEvidence};
use super::transcript::NeighborhoodSelectionAttempt;
use super::ucb::UcbArmState;
use super::ucb_discounted::{DiscountedUcbArmState, UcbDecayContext};
use crate::RepairPoolBoundCapability;
use crate::RewardPoints;

/// One action and child neighborhood selector inside an operator portfolio.
pub struct OperatorSelectionSlot<P> {
    action: LnsOperatorAction,
    selector: Box<dyn NeighborhoodSelector<P>>,
    static_weight: NonZeroU32,
    static_weight_is_explicit: bool,
    current_weight: u32,
    segment: OperatorSegmentEvidence,
    latest_reaction: Option<OperatorRewardReaction>,
    last_summaries: BTreeMap<OperatorCreditAssignment, ObservedRewardTotals>,
    ucb_arm: UcbArmState,
    ucb_discounted: DiscountedUcbArmState,
    dirichlet_arm: DiscountedDirichletArmState,
}

/// How one applied ledger-summary delta updates adaptive slot state.
#[derive(Clone, Copy)]
pub(in crate::lns::operator_selection) enum SummaryApplyMode {
    /// Fold the summary segment into the segmented-roulette weight.
    SegmentedWeight(SegmentedRouletteConfig),
    /// Credit the unseen delta to the deterministic UCB arm; a decay context
    /// additionally credits the discounted (`integer-ucb-log2/v2`) statistics
    /// at the current decision watermark.
    UcbArm {
        /// Decay parameters when a finite half-life is configured.
        decay: Option<UcbDecayContext>,
    },
}

impl<P> OperatorSelectionSlot<P> {
    /// Creates a slot with the action's stable ID and default weight.
    pub fn new<S>(
        action: LnsOperatorAction,
        selector: S,
    ) -> Result<Self, OperatorSelectionConfigError>
    where
        S: NeighborhoodSelector<P> + 'static,
    {
        action.validate()?;
        let initial_weight = SegmentedRouletteConfig::robust_default().initial_weight;
        Ok(Self {
            action,
            selector: Box::new(selector),
            static_weight: initial_weight,
            static_weight_is_explicit: false,
            current_weight: initial_weight.get(),
            segment: OperatorSegmentEvidence::default(),
            latest_reaction: None,
            last_summaries: BTreeMap::new(),
            ucb_arm: UcbArmState::default(),
            ucb_discounted: DiscountedUcbArmState::default(),
            dirichlet_arm: DiscountedDirichletArmState::default(),
        })
    }

    /// Sets the static baseline weight. Zero is treated as one.
    #[must_use]
    pub const fn with_static_weight(mut self, weight: u32) -> Self {
        let bounded = match NonZeroU32::new(weight) {
            Some(value) => value,
            None => NonZeroU32::MIN,
        };
        self.static_weight = bounded;
        self.static_weight_is_explicit = true;
        self.current_weight = bounded.get();
        self
    }

    /// Seeds this slot's Dirichlet arm with the prior its destroy family names.
    ///
    /// Applied at registration rather than at first selection so the prior is
    /// present before any decision reads the posterior -- a prior that arrived
    /// after the first pull would be a different (and untunable) mechanism.
    ///
    /// The slot resolves its own entry rather than being handed one, because
    /// the slot is what knows its action: the caller would have to reach back
    /// through `action()` to answer a question this type can answer itself, and
    /// a caller that forgot would silently seed every slot from the same entry
    /// -- the exact defect this keying exists to fix.
    pub(in crate::lns::operator_selection) fn with_policy_dirichlet_priors(
        mut self,
        table: Option<&DirichletPriorTable>,
    ) -> Self {
        let priors = table.map(|priors| *priors.for_action(&self.action));
        self.dirichlet_arm = DiscountedDirichletArmState::seeded(priors.as_ref());
        self
    }

    pub(in crate::lns::operator_selection) const fn with_policy_initial_weight(
        mut self,
        initial_weight: NonZeroU32,
    ) -> Self {
        if !self.static_weight_is_explicit {
            self.static_weight = initial_weight;
            self.current_weight = initial_weight.get();
        }
        self
    }

    /// Returns this slot's action.
    #[must_use]
    pub const fn action(&self) -> &LnsOperatorAction {
        &self.action
    }

    /// Returns the current adaptive weight.
    #[must_use]
    pub const fn current_weight(&self) -> u32 {
        self.current_weight
    }

    /// Returns the static baseline weight.
    #[must_use]
    pub const fn static_weight(&self) -> u32 {
        self.static_weight.get()
    }

    /// Returns the current reward segment evidence.
    #[must_use]
    pub const fn segment(&self) -> OperatorSegmentEvidence {
        self.segment
    }

    /// Returns the latest completed segment reaction.
    #[must_use]
    pub const fn latest_reaction(&self) -> Option<OperatorRewardReaction> {
        self.latest_reaction
    }

    /// Returns the retained deterministic UCB arm state.
    #[must_use]
    pub const fn ucb_arm(&self) -> UcbArmState {
        self.ucb_arm
    }

    /// Returns the retained discounted (`integer-ucb-log2/v2`) arm state.
    ///
    /// Zero-valued unless the selector runs with a finite decay half-life.
    #[must_use]
    pub const fn ucb_discounted_arm(&self) -> DiscountedUcbArmState {
        self.ucb_discounted
    }

    /// Returns the retained discounted Dirichlet (`dirichlet-ts/v1`) arm state.
    ///
    /// Zero-valued (the undecayed `+1` prior for every class) until the arm is
    /// credited through the internal `credit_dirichlet_outcome` transition.
    #[must_use]
    pub const fn dirichlet_arm(&self) -> DiscountedDirichletArmState {
        self.dirichlet_arm
    }

    /// Credits one observed outcome class into the discounted Dirichlet arm at
    /// the caller's decay context, advancing the per-arm lazy-decay watermark.
    pub(in crate::lns::operator_selection) fn credit_dirichlet_outcome(
        &mut self,
        context: DirichletDecayContext,
        class: crate::RewardClass,
    ) {
        self.dirichlet_arm.credit_outcome(context, class);
    }

    pub(in crate::lns::operator_selection) fn select_attempt(
        &mut self,
        problem: &P,
        iteration: u64,
        seed: u64,
    ) -> NeighborhoodSelectionAttempt {
        self.selector.select_attempt(problem, iteration, seed)
    }

    pub(in crate::lns::operator_selection) fn select(
        &mut self,
        problem: &P,
        iteration: u64,
        seed: u64,
    ) -> Option<Neighborhood> {
        self.selector.select(problem, iteration, seed)
    }

    pub(in crate::lns::operator_selection) fn selector_id(&self) -> &str {
        self.selector.selector_id()
    }

    pub(in crate::lns::operator_selection) fn repair_pool_bound_capability(
        &self,
    ) -> RepairPoolBoundCapability {
        self.selector.repair_pool_bound_capability()
    }

    pub(in crate::lns::operator_selection) fn effective_repair_pool_bound(
        &self,
    ) -> Option<crate::RepairPoolOptions> {
        self.action
            .repair_pool
            .or_else(|| match self.selector.repair_pool_bound_capability() {
                RepairPoolBoundCapability::UsesDefault => Some(crate::RepairPoolOptions::default()),
                RepairPoolBoundCapability::Explicit(maximum) => {
                    Some(crate::RepairPoolOptions::up_to(maximum))
                }
                RepairPoolBoundCapability::UnsupportedDynamicRepairPool => None,
            })
    }

    pub(in crate::lns::operator_selection) fn feedback(&mut self, feedback: &NeighborhoodFeedback) {
        self.selector.feedback(feedback);
    }

    pub(in crate::lns::operator_selection) fn record_reward_points(
        &mut self,
        segment_index: u64,
        points: RewardPoints,
        event_count: u64,
        config: SegmentedRouletteConfig,
        segment_length: u64,
    ) {
        if self.segment.event_count > 0 && self.segment.index != segment_index {
            self.finish_segment(config);
            self.segment = OperatorSegmentEvidence {
                index: segment_index,
                ..OperatorSegmentEvidence::default()
            };
        } else {
            self.segment.index = segment_index;
        }

        let mut remaining_events = event_count;
        let mut remaining_points = points;
        while remaining_events > 0 {
            let segment_capacity = segment_length
                .saturating_sub(self.segment.event_count)
                .max(1);
            let chunk_events = remaining_events.min(segment_capacity);
            let chunk_points = if chunk_events == remaining_events {
                remaining_points
            } else {
                proportional_points(remaining_points, chunk_events, remaining_events)
            };
            self.record_reward_chunk(chunk_events, chunk_points);
            remaining_events = remaining_events.saturating_sub(chunk_events);
            remaining_points = RewardPoints::new(
                remaining_points
                    .quality
                    .saturating_sub(chunk_points.quality),
                remaining_points
                    .reliability
                    .saturating_sub(chunk_points.reliability),
            );
            if self.segment.event_count >= segment_length {
                let next_index = self.segment.index.saturating_add(1);
                self.finish_segment(config);
                self.segment = OperatorSegmentEvidence {
                    index: next_index,
                    ..OperatorSegmentEvidence::default()
                };
            }
        }
    }

    pub(in crate::lns::operator_selection) fn observe_summary(
        &mut self,
        summary: &OperatorRewardSummary,
        mode: SummaryApplyMode,
    ) -> OperatorRewardSummaryObservation {
        let observed = ObservedRewardTotals::from_summary(summary);
        let previous_totals = self.last_summaries.get(&summary.credit).copied();
        if previous_totals == Some(observed) {
            return OperatorRewardSummaryObservation::DuplicateOrNoDelta;
        }
        if let Some(totals) = previous_totals
            && observed.regresses(totals)
        {
            return OperatorRewardSummaryObservation::StaleOrRegressed;
        }
        if let Some(totals) = previous_totals
            && observed.segment_index != totals.segment_index
            && observed.same_cumulative_totals(totals)
        {
            self.last_summaries.insert(summary.credit.clone(), observed);
            self.segment = summary.current_segment.into();
            return OperatorRewardSummaryObservation::SegmentAdjusted;
        }
        if !observed.has_delta(previous_totals) {
            return OperatorRewardSummaryObservation::DuplicateOrNoDelta;
        }
        self.last_summaries.insert(summary.credit.clone(), observed);
        match mode {
            SummaryApplyMode::SegmentedWeight(config) => {
                self.record_reward_summary_segment(summary.current_segment.into(), config);
            }
            SummaryApplyMode::UcbArm { decay } => {
                let (event_delta, reward_delta) = observed.delta_from(previous_totals);
                self.ucb_arm.apply_delta(event_delta, reward_delta);
                if let Some(context) = decay {
                    self.ucb_discounted
                        .apply_delta(context, event_delta, reward_delta);
                }
                self.segment = summary.current_segment.into();
            }
        }
        OperatorRewardSummaryObservation::Applied
    }

    fn record_reward_summary_segment(
        &mut self,
        segment: OperatorSegmentEvidence,
        config: SegmentedRouletteConfig,
    ) {
        self.segment = segment;
        self.finish_segment(config);
    }

    fn finish_segment(&mut self, config: SegmentedRouletteConfig) {
        let previous_weight = self.current_weight;
        let combined_reward = super::weights::combined_reward(self.segment, config);
        let decayed = (u128::from(previous_weight) * u128::from(config.bounded_decay_per_mille()))
            .checked_div(1_000)
            .unwrap_or(0);
        let adjusted = i128::try_from(decayed)
            .unwrap_or(i128::MAX)
            .saturating_add(i128::from(combined_reward));
        let minimum = i128::from(u32::from(config.minimum_weight));
        let bounded = adjusted.max(minimum).min(i128::from(u32::MAX));
        self.current_weight = u32::try_from(bounded).unwrap_or(u32::MAX);
        self.latest_reaction = Some(OperatorRewardReaction {
            segment: self.segment,
            previous_weight,
            next_weight: self.current_weight,
            combined_reward,
            decay_per_mille: config.bounded_decay_per_mille(),
        });
    }

    const fn record_reward_chunk(&mut self, event_count: u64, points: RewardPoints) {
        self.segment.event_count = self.segment.event_count.saturating_add(event_count);
        self.segment.quality_reward_sum = self
            .segment
            .quality_reward_sum
            .saturating_add(points.quality);
        self.segment.reliability_reward_sum = self
            .segment
            .reliability_reward_sum
            .saturating_add(points.reliability);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ObservedRewardTotals {
    segment_index: u64,
    event_count: u64,
    quality_reward_sum: i64,
    reliability_reward_sum: i64,
}

impl ObservedRewardTotals {
    const fn from_summary(summary: &OperatorRewardSummary) -> Self {
        Self {
            segment_index: summary.current_segment.index,
            event_count: summary.event_count,
            quality_reward_sum: summary.quality_reward_sum,
            reliability_reward_sum: summary.reliability_reward_sum,
        }
    }

    const fn regresses(self, previous: Self) -> bool {
        self.event_count < previous.event_count
            || (self.event_count == previous.event_count && !self.same_cumulative_totals(previous))
    }

    const fn same_cumulative_totals(self, previous: Self) -> bool {
        self.event_count == previous.event_count
            && self.quality_reward_sum == previous.quality_reward_sum
            && self.reliability_reward_sum == previous.reliability_reward_sum
    }

    const fn has_delta(self, previous: Option<Self>) -> bool {
        match previous {
            Some(totals) => {
                self.event_count > totals.event_count
                    || self.quality_reward_sum != totals.quality_reward_sum
                    || self.reliability_reward_sum != totals.reliability_reward_sum
            }
            None => {
                self.event_count > 0
                    || self.quality_reward_sum != 0
                    || self.reliability_reward_sum != 0
            }
        }
    }

    /// Returns the unseen `(event_count, saturated reward)` delta beyond the
    /// stored watermark. Regressions were screened earlier, so the event delta
    /// saturates at zero defensively rather than mutating state backwards.
    const fn delta_from(self, previous: Option<Self>) -> (u64, i64) {
        match previous {
            Some(totals) => (
                self.event_count.saturating_sub(totals.event_count),
                self.quality_reward_sum
                    .saturating_sub(totals.quality_reward_sum)
                    .saturating_add(
                        self.reliability_reward_sum
                            .saturating_sub(totals.reliability_reward_sum),
                    ),
            ),
            None => (
                self.event_count,
                self.quality_reward_sum
                    .saturating_add(self.reliability_reward_sum),
            ),
        }
    }
}

fn proportional_points(points: RewardPoints, numerator: u64, denominator: u64) -> RewardPoints {
    RewardPoints::new(
        proportional_i64(points.quality, numerator, denominator),
        proportional_i64(points.reliability, numerator, denominator),
    )
}

fn proportional_i64(value: i64, numerator: u64, denominator: u64) -> i64 {
    let scaled = i128::from(value)
        .saturating_mul(i128::from(numerator))
        .checked_div(i128::from(denominator))
        .unwrap_or(0);
    i64::try_from(scaled).unwrap_or_else(|_error| {
        if scaled.is_positive() {
            i64::MAX
        } else {
            i64::MIN
        }
    })
}

// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Reward ingestion for the operator portfolio selector.
//!
//! Two authorities exist, selected by [`OperatorRewardUpdateSource`]:
//! immediate feedback updates segmented weights directly, while ledger-summary
//! mode applies cumulative-watermark deltas from [`OperatorRewardLedger`]
//! summaries. UCB selectors host that ledger internally and drive it from the
//! per-iteration [`NeighborhoodSelector::feedback`] call, so every run path
//! (native, browser-WASM, CLI benchmarks) accrues arm state without any
//! orchestrator-side wiring.

#![expect(
    clippy::multiple_inherent_impl,
    reason = "reward ingestion is split from policy dispatch and selection execution"
)]

use crate::observability::CheckerStatus;

use super::super::super::{
    Neighborhood, NeighborhoodFeedback, NeighborhoodSelector, OperatorRewardLedger,
    OperatorRewardObservation, OperatorRewardSummary, RewardClass,
};
use super::super::policy::OperatorSelectionPolicyConfig;
use super::super::policy_capability::OperatorSelectionPolicyCapability as _;
use super::super::reward_source::OperatorRewardUpdateSource;
use super::super::slot::{OperatorSelectionSlot, SummaryApplyMode};
use super::LnsOperatorSelector;

/// Selector-owned reward ledger plus the observation context it records with.
pub(super) struct InternalRewardAccounting {
    observation: OperatorRewardObservation,
    ledger: OperatorRewardLedger,
}

impl InternalRewardAccounting {
    pub(super) const fn new(observation: OperatorRewardObservation) -> Self {
        Self {
            observation,
            ledger: OperatorRewardLedger::new(),
        }
    }

    pub(super) fn set_observation(&mut self, observation: OperatorRewardObservation) {
        self.observation = observation;
    }

    fn record_and_summarize(
        &mut self,
        selector_id: &str,
        feedback: &NeighborhoodFeedback,
    ) -> Vec<OperatorRewardSummary> {
        self.ledger
            .record_feedback(self.observation.clone(), feedback);
        self.ledger
            .summaries_for_selector(selector_id)
            .cloned()
            .collect()
    }
}

/// Placeholder run metadata for selector-internal accounting.
///
/// Run metadata feeds event IDs and join keys only — never selection order —
/// so a deterministic placeholder is safe until the harness supplies its real
/// identity via [`LnsOperatorSelector::with_reward_observation`].
pub(super) fn default_reward_observation(id: &crate::SelectorId) -> OperatorRewardObservation {
    OperatorRewardObservation::new(crate::RunMetadata::new(
        "lns-operator-selector",
        id.as_str(),
        "unconfigured",
        0,
        crate::RunTier::Dev,
    ))
}

impl<P> LnsOperatorSelector<P> {
    /// Applies one reward-ledger summary to matching actions.
    pub fn observe_reward_summary(
        &mut self,
        summary: &OperatorRewardSummary,
    ) -> super::super::OperatorRewardSummaryObservation {
        use super::super::OperatorRewardSummaryObservation as Observation;

        if self.reward_update_source != OperatorRewardUpdateSource::LedgerSummary {
            return Observation::IgnoredSource {
                configured: self.reward_update_source,
            };
        }
        let policy = self.policy_kind();
        let mode = match self.policy.policy_config() {
            OperatorSelectionPolicyConfig::Segmented(config)
                if policy.uses_segmented_weight_state() =>
            {
                SummaryApplyMode::SegmentedWeight(config)
            }
            OperatorSelectionPolicyConfig::Ucb(_) if policy.uses_ucb_arm_state() => {
                // Discounted credits stamp the completed-decision watermark so
                // the arm's statistics decay lazily to the crediting point.
                SummaryApplyMode::UcbArm {
                    decay: self.ucb_gamma_q32.map(|gamma_q32| {
                        super::super::ucb_discounted::UcbDecayContext {
                            gamma_q32,
                            decision: self.ucb_decision_counter,
                        }
                    }),
                }
            }
            OperatorSelectionPolicyConfig::None
            | OperatorSelectionPolicyConfig::Segmented(_)
            | OperatorSelectionPolicyConfig::Ucb(_)
            | OperatorSelectionPolicyConfig::DirichletTs(_) => {
                return Observation::IgnoredPolicy { policy };
            }
        };
        let mut observed = Observation::NoMatchingCredit;
        for slot in self
            .slots
            .iter_mut()
            .filter(|slot| slot.action().matches_credit(&summary.credit))
        {
            observed = combine_summary_observations(observed, slot.observe_summary(summary, mode));
        }
        observed
    }

    /// Overrides the run metadata recorded by selector-internal accounting.
    ///
    /// UCB selectors enable internal accounting at construction with
    /// placeholder run metadata; harnesses that publish reward evidence should
    /// supply their real run identity here. Calling this on a selector without
    /// internal accounting enables it, which is only meaningful together with
    /// [`OperatorRewardUpdateSource::LedgerSummary`].
    #[must_use]
    pub fn with_reward_observation(mut self, observation: OperatorRewardObservation) -> Self {
        match self.internal_ledger.as_mut() {
            Some(accounting) => accounting.set_observation(observation),
            None => {
                self.internal_ledger = Some(Box::new(InternalRewardAccounting::new(observation)));
            }
        }
        self
    }

    /// Records one iteration of feedback into the internal ledger and applies
    /// the resulting cumulative summaries to matching arms.
    ///
    /// Watermark semantics make re-applied summaries inert, so calling this
    /// every iteration credits each unseen ledger event exactly once.
    fn record_internal_reward_feedback(&mut self, feedback: &NeighborhoodFeedback) {
        if self.reward_update_source != OperatorRewardUpdateSource::LedgerSummary {
            return;
        }
        let summaries = {
            let Some(accounting) = self.internal_ledger.as_mut() else {
                return;
            };
            accounting.record_and_summarize(self.id.as_str(), feedback)
        };
        for summary in &summaries {
            self.observe_reward_summary(summary);
        }
    }
}

impl<P> NeighborhoodSelector<P> for LnsOperatorSelector<P> {
    fn selector_id(&self) -> &str {
        self.id.as_str()
    }

    fn selected_repair_pool_bound(
        &self,
        neighborhood: &Neighborhood,
    ) -> Option<crate::RepairPoolOptions> {
        let action_id = neighborhood.selected_operator_id()?;
        self.slots
            .iter()
            .find(|slot| slot.action().operator_id == *action_id)
            .and_then(OperatorSelectionSlot::effective_repair_pool_bound)
    }

    fn select(&mut self, problem: &P, iteration: u64, seed: u64) -> Option<Neighborhood> {
        self.execute_selection(problem, iteration, seed, None)
            .neighborhood
    }

    fn exploration_sweep(
        &mut self,
        problem: &P,
        iteration: u64,
        seed: u64,
        rounds: u64,
    ) -> Option<Vec<Neighborhood>> {
        Some(
            self.execute_sweep(problem, iteration, seed, rounds, None)
                .neighborhoods,
        )
    }

    fn feedback(&mut self, feedback: &NeighborhoodFeedback) {
        let Some(action_id) = feedback_action_id(feedback) else {
            return;
        };
        let action_count = self.slots.len();
        let config = self.policy.segmented_config_or_default();
        let segment_length = config.effective_segment_length(action_count).get();
        // The Dirichlet decay context is stamped at the completed-decision
        // watermark (advanced during selection), so per-class credits decay
        // lazily to the same point the sampler read from.
        let dirichlet_context = self.dirichlet_decay_context();
        if let Some(slot) = self
            .slots
            .iter_mut()
            .find(|slot| slot.action().operator_id.as_str() == action_id.as_str())
        {
            slot.feedback(feedback);
            if self.reward_update_source == OperatorRewardUpdateSource::ImmediateFeedback
                && self.policy.uses_segmented_weight_state()
            {
                let reward_class = RewardClass::from_outcome(&feedback.outcome);
                let points = self
                    .reward_table
                    .points_for(reward_class, CheckerStatus::NotRun);
                let segment_index = feedback
                    .iteration
                    .checked_div(segment_length)
                    .unwrap_or_default();
                slot.record_reward_points(segment_index, points, 1, config, segment_length);
            }
            // `dirichlet-ts/v1` credits per-class posterior counts on the same
            // immediate-per-outcome path segmented-roulette uses.
            if self.reward_update_source == OperatorRewardUpdateSource::ImmediateFeedback
                && self.policy.uses_dirichlet_arm_state()
            {
                let reward_class = RewardClass::from_outcome(&feedback.outcome);
                slot.credit_dirichlet_outcome(dirichlet_context, reward_class);
            }
        }
        self.record_internal_reward_feedback(feedback);
    }
}

fn feedback_action_id(feedback: &NeighborhoodFeedback) -> Option<&crate::LnsOperatorId> {
    feedback.neighborhood.selected_operator_id()
}

fn combine_summary_observations(
    current: super::super::OperatorRewardSummaryObservation,
    next: super::super::OperatorRewardSummaryObservation,
) -> super::super::OperatorRewardSummaryObservation {
    use super::super::OperatorRewardSummaryObservation as Observation;

    match next {
        Observation::Applied => Observation::Applied,
        Observation::SegmentAdjusted => {
            if current == Observation::Applied {
                Observation::Applied
            } else {
                Observation::SegmentAdjusted
            }
        }
        Observation::StaleOrRegressed => {
            if current.changed_state() {
                current
            } else {
                Observation::StaleOrRegressed
            }
        }
        Observation::DuplicateOrNoDelta => {
            if matches!(current, Observation::NoMatchingCredit) {
                Observation::DuplicateOrNoDelta
            } else {
                current
            }
        }
        Observation::IgnoredSource { .. }
        | Observation::IgnoredPolicy { .. }
        | Observation::NoMatchingCredit => current,
    }
}

// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Operator portfolio selector implementation.

#[path = "dirichlet_ts_selection.rs"]
mod dirichlet_ts_selection;
#[path = "execution.rs"]
mod execution;
#[path = "selector_predecision.rs"]
mod predecision;
#[path = "selector_rewards.rs"]
mod rewards;
#[path = "ucb_selection.rs"]
mod ucb_selection;

use rewards::{InternalRewardAccounting, default_reward_observation};

use crate::{DeterministicRng, SelectorId};

use super::super::OperatorRewardTable;
use super::dirichlet_sampler::DirichletSampler;
use super::dirichlet_selection::{DirichletArmSample, DirichletDecisionEvidence};
use super::error::OperatorSelectionConfigError;
use super::error::OperatorSelectionPolicyError;
use super::exploration::OperatorSelectionExplorationConfig;
use super::model::{OperatorEligibility, OperatorSelectionEvidence, OperatorSelectionRecord};
use super::policy::{
    OperatorSelectionDebugMode, OperatorSelectionPolicy, OperatorSelectionPolicyKind,
};
use super::policy_capability::OperatorSelectionPolicyCapability as _;
use super::reward_source::OperatorRewardUpdateSource;
use super::segment::OperatorRewardReaction;
use super::slot::OperatorSelectionSlot;
use super::transcript::{
    OperatorSelectionAttemptResult, OperatorSelectionSweepResult, OperatorSelectionTranscriptError,
};
use super::weights::{choose_random_weighted, probabilities_per_mille, selected_weight};

/// Deterministic portfolio selector over generic LNS operator actions.
pub struct LnsOperatorSelector<P> {
    id: SelectorId,
    policy: OperatorSelectionPolicy,
    debug_mode: OperatorSelectionDebugMode,
    slots: Vec<OperatorSelectionSlot<P>>,
    round_robin_cursor: usize,
    next_transcript_ordinal: u64,
    reward_table: OperatorRewardTable,
    reward_update_source: OperatorRewardUpdateSource,
    internal_ledger: Option<Box<InternalRewardAccounting>>,
    /// Completed UCB selection decisions (the lazy-decay clock). Advances
    /// once per UCB decision, including retry decisions inside one selection
    /// call; unused by every other policy and by decay-off configurations.
    ucb_decision_counter: u64,
    /// Materialized per-decision decay factor when the UCB policy has a
    /// finite half-life (`integer-ucb-log2/v2`); `None` runs the exact v1
    /// arithmetic path.
    ucb_gamma_q32: Option<u64>,
    /// Epsilon-floor evidence for the most recent UCB decision; `Some` only
    /// when `epsilon_floor_per_mille > 0`.
    last_ucb_floor: Option<super::ucb_discounted::UcbEpsilonFloorEvidence>,
    /// Versioned `dirichlet-ts/v1` sampler (the polar-normal cache is carried
    /// across decisions); unused by every other policy.
    dirichlet_sampler: DirichletSampler,
    /// Completed `dirichlet-ts/v1` selection decisions (the lazy-decay clock).
    /// Advances once per Dirichlet decision, mirroring `ucb_decision_counter`.
    dirichlet_decision_counter: u64,
    /// Materialized per-decision decay factor when the Dirichlet policy has a
    /// finite half-life; `None` keeps lifetime (undecayed) class counts.
    dirichlet_gamma_q32: Option<u64>,
    /// Per-arm sampled `(Num, Den)` pairs for the most recent Dirichlet
    /// decision, indexed by slot; `None` for arms not sampled (ineligible or a
    /// cold-start decision). Cleared and rebuilt each Dirichlet decision.
    last_dirichlet_samples: Vec<Option<DirichletArmSample>>,
    /// Sampler evidence for the most recent Dirichlet decision; `None` on a
    /// cold-start decision (no sampling occurred).
    last_dirichlet_decision: Option<DirichletDecisionEvidence>,
}

impl<P> LnsOperatorSelector<P> {
    /// Selects one neighborhood and returns every exact invoked-slot attempt.
    ///
    /// This evidence-only API follows the same child-call, RNG, and mutation
    /// path as [`crate::NeighborhoodSelector::select`]. Legacy calls do not allocate
    /// transcript ordinals or leave gaps in this stream.
    pub fn select_with_transcript(
        &mut self,
        problem: &P,
        iteration: u64,
        seed: u64,
    ) -> Result<OperatorSelectionAttemptResult, OperatorSelectionTranscriptError> {
        let ordinal = self.allocate_transcript_ordinal()?;
        let result = self.execute_selection(problem, iteration, seed, Some(ordinal));
        if let Some(error) = result.policy_error {
            return Err(OperatorSelectionTranscriptError::PolicyFailed { error });
        }
        Ok(result)
    }

    /// Runs an exploration sweep and returns every exact invoked-slot attempt.
    ///
    /// All rounds share one selection occurrence and carry their exact
    /// zero-based sweep round. Returned neighborhoods retain legacy order.
    pub fn exploration_sweep_with_transcript(
        &mut self,
        problem: &P,
        iteration: u64,
        seed: u64,
        rounds: u64,
    ) -> Result<OperatorSelectionSweepResult, OperatorSelectionTranscriptError> {
        let ordinal = self.allocate_transcript_ordinal()?;
        Ok(self.execute_sweep(problem, iteration, seed, rounds, Some(ordinal)))
    }

    fn allocate_transcript_ordinal(&mut self) -> Result<u64, OperatorSelectionTranscriptError> {
        let ordinal = self.next_transcript_ordinal;
        self.next_transcript_ordinal = ordinal
            .checked_add(1)
            .ok_or(OperatorSelectionTranscriptError::OccurrenceOverflow)?;
        Ok(ordinal)
    }

    /// Creates an empty selector with the robust segmented-roulette policy.
    #[must_use]
    pub fn segmented_roulette(id: impl Into<SelectorId>) -> Self {
        Self::new(
            id,
            OperatorSelectionPolicy::SegmentedRoulette {
                config: super::policy::SegmentedRouletteConfig::robust_default(),
            },
        )
    }

    /// Creates an empty selector with the robust seeded UCB policy.
    #[must_use]
    pub fn ucb(id: impl Into<SelectorId>) -> Self {
        Self::new(
            id,
            OperatorSelectionPolicy::Ucb {
                config: super::ucb::UcbConfig::robust_default(),
            },
        )
    }

    /// Creates an empty uniform-random selector.
    #[must_use]
    pub fn uniform_random(id: impl Into<SelectorId>) -> Self {
        Self::new(id, OperatorSelectionPolicy::UniformRandom)
    }

    /// Creates an empty round-robin selector.
    #[must_use]
    pub fn round_robin(id: impl Into<SelectorId>) -> Self {
        Self::new(id, OperatorSelectionPolicy::RoundRobin)
    }

    /// Creates an empty static weighted selector.
    #[must_use]
    pub fn static_weighted(id: impl Into<SelectorId>) -> Self {
        Self::new(id, OperatorSelectionPolicy::StaticWeighted)
    }

    /// Creates an empty selector with an explicit policy.
    ///
    /// The reward-update source is derived from the policy: UCB requires
    /// ledger-summary accounting and enables the selector-internal reward
    /// ledger (with placeholder run metadata — see
    /// [`Self::with_reward_observation`]); every other policy keeps the
    /// immediate-feedback default.
    #[must_use]
    pub fn new(id: impl Into<SelectorId>, policy: OperatorSelectionPolicy) -> Self {
        let selector_id = id.into();
        let (reward_update_source, internal_ledger) = if policy.uses_ucb_arm_state() {
            (
                OperatorRewardUpdateSource::LedgerSummary,
                Some(Box::new(InternalRewardAccounting::new(
                    default_reward_observation(&selector_id),
                ))),
            )
        } else {
            (OperatorRewardUpdateSource::default(), None)
        };
        let ucb_gamma_q32 = match policy.policy_config() {
            super::policy::OperatorSelectionPolicyConfig::Ucb(config) => config
                .decay_half_life_decisions
                .map(super::ucb_decay::gamma_q32_for_half_life),
            super::policy::OperatorSelectionPolicyConfig::None
            | super::policy::OperatorSelectionPolicyConfig::Segmented(_)
            | super::policy::OperatorSelectionPolicyConfig::DirichletTs(_) => None,
        };
        let dirichlet_gamma_q32 = match policy.policy_config() {
            super::policy::OperatorSelectionPolicyConfig::DirichletTs(config) => config
                .decay_half_life_decisions
                .map(super::ucb_decay::gamma_q32_for_half_life),
            super::policy::OperatorSelectionPolicyConfig::None
            | super::policy::OperatorSelectionPolicyConfig::Segmented(_)
            | super::policy::OperatorSelectionPolicyConfig::Ucb(_) => None,
        };
        Self {
            id: selector_id,
            policy,
            debug_mode: OperatorSelectionDebugMode::None,
            slots: Vec::new(),
            round_robin_cursor: 0,
            next_transcript_ordinal: 0,
            reward_table: OperatorRewardTable::robust_default(),
            reward_update_source,
            internal_ledger,
            ucb_decision_counter: 0,
            ucb_gamma_q32,
            last_ucb_floor: None,
            dirichlet_sampler: DirichletSampler::new(),
            dirichlet_decision_counter: 0,
            dirichlet_gamma_q32,
            last_dirichlet_samples: Vec::new(),
            last_dirichlet_decision: None,
        }
    }

    /// Adds an operator action slot.
    pub fn with_slot(
        mut self,
        mut slot: OperatorSelectionSlot<P>,
    ) -> Result<Self, OperatorSelectionConfigError> {
        if self.has_action(slot.action().operator_id.as_str()) {
            return Err(OperatorSelectionConfigError::DuplicateActionId {
                action_id: slot.action().operator_id.clone(),
            });
        }
        slot = slot
            .with_policy_initial_weight(self.policy.segmented_config_or_default().initial_weight)
            .with_policy_dirichlet_priors(self.policy.dirichlet_prior_table());
        self.slots.push(slot);
        Ok(self)
    }

    /// Sets a debug override for reproducible ablations.
    #[must_use]
    pub const fn with_debug_mode(mut self, debug_mode: OperatorSelectionDebugMode) -> Self {
        self.debug_mode = debug_mode;
        self
    }

    /// Compatibility no-op for the former sequential exploration selector API.
    ///
    /// Startup and restart exploration are now owned by
    /// [`crate::LnsExplorationConfig`] as root-state portfolio sweeps, so they
    /// can evaluate all probed operators before committing one repair.
    #[must_use]
    pub const fn with_exploration_config(
        self,
        _exploration: OperatorSelectionExplorationConfig,
    ) -> Self {
        self
    }

    /// Sets the reward table used when updating from selector feedback.
    #[must_use]
    pub const fn with_reward_table(mut self, reward_table: OperatorRewardTable) -> Self {
        self.reward_table = reward_table;
        self
    }

    /// Sets the source allowed to update adaptive operator weights.
    ///
    /// UCB retains arm state exclusively through ledger summaries, so
    /// configuring `ImmediateFeedback` or `Disabled` on a UCB selector is a
    /// typed configuration error.
    pub fn with_reward_update_source(
        mut self,
        reward_update_source: OperatorRewardUpdateSource,
    ) -> Result<Self, OperatorSelectionConfigError> {
        if self.policy.uses_ucb_arm_state()
            && reward_update_source != OperatorRewardUpdateSource::LedgerSummary
        {
            return Err(OperatorSelectionConfigError::UcbRequiresLedgerSummary {
                configured: reward_update_source,
            });
        }
        if self.policy.uses_dirichlet_arm_state()
            && reward_update_source != OperatorRewardUpdateSource::ImmediateFeedback
        {
            return Err(
                OperatorSelectionConfigError::DirichletTsRequiresImmediateFeedback {
                    configured: reward_update_source,
                },
            );
        }
        self.reward_update_source = reward_update_source;
        Ok(self)
    }

    /// Returns the configured adaptive reward-update source.
    #[must_use]
    pub const fn reward_update_source(&self) -> OperatorRewardUpdateSource {
        self.reward_update_source
    }

    /// Returns the current adaptive weight for an action.
    #[must_use]
    pub fn current_weight(&self, action_id: &str) -> Option<u32> {
        self.slots
            .iter()
            .find(|slot| slot.action().operator_id.as_str() == action_id)
            .map(OperatorSelectionSlot::current_weight)
    }

    /// Returns the latest completed segment reaction for an action.
    #[must_use]
    pub fn latest_reaction(&self, action_id: &str) -> Option<OperatorRewardReaction> {
        self.slots
            .iter()
            .find(|slot| slot.action().operator_id.as_str() == action_id)
            .and_then(OperatorSelectionSlot::latest_reaction)
    }

    fn has_action(&self, action_id: &str) -> bool {
        self.slots
            .iter()
            .any(|slot| slot.action().operator_id.as_str() == action_id)
    }

    pub(super) const fn policy_kind(&self) -> OperatorSelectionPolicyKind {
        self.policy.kind(self.debug_mode)
    }

    pub(super) fn selection_rng(&self, iteration: u64, seed: u64) -> DeterministicRng {
        DeterministicRng::with_stream(
            seed,
            format!(
                "lns-operator-selector:{}:iteration:{iteration}",
                self.id.as_str()
            ),
        )
    }

    /// Chooses one eligible slot under the effective policy.
    ///
    /// Every policy receives the seeded selection RNG, even policies that
    /// never draw from it (round-robin, portfolio sweep): the interface is
    /// uniformly seeded-deterministic, and which policies draw is a policy
    /// capability, not a signature difference.
    pub(super) fn choose_slot(
        &mut self,
        policy: OperatorSelectionPolicyKind,
        eligibility: &[OperatorEligibility],
        rng: &mut DeterministicRng,
    ) -> Result<Option<usize>, OperatorSelectionPolicyError> {
        match policy {
            OperatorSelectionPolicyKind::RoundRobin
            | OperatorSelectionPolicyKind::PortfolioSweep => {
                Ok(self.choose_round_robin(eligibility))
            }
            OperatorSelectionPolicyKind::Ucb => {
                self.choose_ucb(eligibility, rng).map_err(Into::into)
            }
            OperatorSelectionPolicyKind::DirichletTs => self.choose_dirichlet_ts(eligibility, rng),
            weighted_policy @ (OperatorSelectionPolicyKind::UniformRandom
            | OperatorSelectionPolicyKind::StaticWeighted
            | OperatorSelectionPolicyKind::SegmentedRoulette) => Ok(choose_random_weighted(
                weighted_policy,
                self.policy.segmented_config_or_default(),
                &self.slots,
                eligibility,
                rng,
            )),
        }
    }

    fn choose_round_robin(&mut self, eligibility: &[OperatorEligibility]) -> Option<usize> {
        for _attempt in 0..self.slots.len() {
            let index = self.round_robin_cursor;
            self.round_robin_cursor = self.round_robin_cursor.saturating_add(1);
            if self.round_robin_cursor >= self.slots.len() {
                self.round_robin_cursor = 0;
            }
            if eligibility[index].is_eligible() {
                return Some(index);
            }
        }
        None
    }

    pub(super) fn evidence(
        &self,
        policy: OperatorSelectionPolicyKind,
        eligibility: &[OperatorEligibility],
        selected_index: usize,
        iteration: u64,
        rng: Option<crate::RngEvidence>,
    ) -> OperatorSelectionEvidence {
        let probabilities = probabilities_per_mille(
            policy,
            self.policy.segmented_config_or_default(),
            &self.slots,
            eligibility,
        );
        let ucb_total = self.ucb_decision_total(policy, eligibility);
        let records = self
            .slots
            .iter()
            .enumerate()
            .map(|(index, slot)| OperatorSelectionRecord {
                operator_id: slot.action().operator_id.clone(),
                eligibility: eligibility[index].clone(),
                static_weight: slot.static_weight(),
                current_weight: slot.current_weight(),
                probability_per_mille: probabilities[index],
                segment: slot.segment(),
                latest_reaction: slot.latest_reaction(),
                ucb: self.ucb_arm_evidence(policy, ucb_total, index),
                dirichlet: self.dirichlet_arm_sample(policy, index),
                selected: index == selected_index,
            })
            .collect::<Vec<_>>();
        let eligible_count = records
            .iter()
            .filter(|record| record.eligibility.is_eligible())
            .count();
        let selected = &records[selected_index];
        OperatorSelectionEvidence {
            selector_id: self.id.clone(),
            policy,
            debug_mode: self.debug_mode,
            iteration,
            selected_action: self.slots[selected_index].action().clone(),
            selected_record_index: evidence_record_index(selected_index),
            eligible_count,
            ineligible_count: records.len().saturating_sub(eligible_count),
            selected_weight: selected_weight(policy, selected),
            selected_probability_per_mille: selected.probability_per_mille,
            rng,
            ucb_scheme: (policy == OperatorSelectionPolicyKind::Ucb
                && self.ucb_gamma_q32.is_some())
            .then(|| super::ucb::UCB_SCHEME_LABEL_V2.to_owned()),
            ucb_epsilon_floor: (policy == OperatorSelectionPolicyKind::Ucb)
                .then_some(self.last_ucb_floor)
                .flatten(),
            dirichlet_scheme: Self::dirichlet_scheme_label(policy),
            dirichlet_decision: (policy == OperatorSelectionPolicyKind::DirichletTs)
                .then_some(self.last_dirichlet_decision)
                .flatten(),
            records,
        }
    }

    pub(super) fn attempt_selection_record(
        &self,
        policy: OperatorSelectionPolicyKind,
        eligibility: &[OperatorEligibility],
        slot_index: usize,
        selected: bool,
    ) -> OperatorSelectionRecord {
        let probabilities = probabilities_per_mille(
            policy,
            self.policy.segmented_config_or_default(),
            &self.slots,
            eligibility,
        );
        let ucb_total = self.ucb_decision_total(policy, eligibility);
        let slot = &self.slots[slot_index];
        OperatorSelectionRecord {
            operator_id: slot.action().operator_id.clone(),
            eligibility: eligibility[slot_index].clone(),
            static_weight: slot.static_weight(),
            current_weight: slot.current_weight(),
            probability_per_mille: probabilities[slot_index],
            segment: slot.segment(),
            latest_reaction: slot.latest_reaction(),
            ucb: self.ucb_arm_evidence(policy, ucb_total, slot_index),
            dirichlet: self.dirichlet_arm_sample(policy, slot_index),
            selected,
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "registered in-memory slot indices fit in u64 on every supported Rust target"
)]
fn evidence_record_index(index: usize) -> u64 {
    u64::try_from(index).expect("registered slot index fits in u64")
}

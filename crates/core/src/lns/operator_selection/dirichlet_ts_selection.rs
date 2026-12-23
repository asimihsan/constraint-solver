// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! `dirichlet-ts/v1` selection decision path and per-decision evidence for the
//! operator portfolio.
//!
//! One posterior sample per eligible arm over the tiered outcome classes,
//! ranked by sampled expected utility without division (the frozen Phase-1
//! sampler stack). Cold start mirrors the UCB discipline: while any eligible
//! arm has fewer than `cold_start_min_pulls` lifetime pulls, one such
//! least-pulled arm is selected uniformly from the seeded stream. A
//! `SamplerExhausted` at selection is fail-closed and surfaces as a typed
//! [`OperatorSelectionPolicyError`], never a silent fallback sample.

#![expect(
    clippy::multiple_inherent_impl,
    reason = "Dirichlet selection logic is split from policy dispatch and reward bookkeeping"
)]

use crate::{DeterministicRng, ReproducibleRng as _};

use super::super::dirichlet_sampler::DIRICHLET_TS_SCHEME_LABEL_V1;
use super::super::dirichlet_selection::{
    DirichletArmSample, DirichletDecisionEvidence, sample_and_select,
};
use super::super::dirichlet_ts::{DirichletDecayContext, DiscountedDirichletArmState};
use super::super::error::OperatorSelectionPolicyError;
use super::super::model::OperatorEligibility;
use super::super::policy::{OperatorSelectionPolicyConfig, OperatorSelectionPolicyKind};
use super::super::slot::OperatorSelectionSlot;
use super::super::ucb_decay::ONE_Q32;
use super::LnsOperatorSelector;

impl<P> LnsOperatorSelector<P> {
    /// Discounted Dirichlet Thompson-sampling selection (`dirichlet-ts/v1`).
    ///
    /// Advances the lazy-decay clock once per decision. Cold start forces the
    /// least-pulled eligible arm (seed-derived order); thereafter one Dirichlet
    /// posterior sample is drawn per eligible arm in canonical slot order and
    /// the argmax by sampled expected utility wins, with exact rational ties
    /// broken by the seeded reservoir draw. Per-decision evidence (per-arm
    /// `(Num, Den)`, RNG words consumed, rejection counts, normal-cache state)
    /// is retained for replay and offline selection-frequency audits.
    ///
    /// Sampler exhaustion returns [`OperatorSelectionPolicyError::DirichletSampler`]:
    /// fail-closed, never a silent fallback.
    pub(super) fn choose_dirichlet_ts(
        &mut self,
        eligibility: &[OperatorEligibility],
        rng: &mut DeterministicRng,
    ) -> Result<Option<usize>, OperatorSelectionPolicyError> {
        let OperatorSelectionPolicyConfig::DirichletTs(config) = self.policy.policy_config() else {
            return Ok(None);
        };
        // Every Dirichlet decision — cold start or sample — advances the
        // lazy-decay clock exactly once, mirroring the UCB counter.
        self.dirichlet_decision_counter = self.dirichlet_decision_counter.saturating_add(1);
        self.last_dirichlet_samples = vec![None; self.slots.len()];
        self.last_dirichlet_decision = None;

        let eligible = |index: &usize| eligibility[*index].is_eligible();
        let cold_floor = (0..self.slots.len())
            .filter(eligible)
            .map(|index| self.slots[index].dirichlet_arm().lifetime_pulls())
            .filter(|pulls| *pulls < config.cold_start_min_pulls.get())
            .min();
        if let Some(floor) = cold_floor {
            let least_pulled = (0..self.slots.len())
                .filter(eligible)
                .filter(|index| self.slots[*index].dirichlet_arm().lifetime_pulls() == floor)
                .collect::<Vec<_>>();
            // `least_pulled` is nonempty (the floor came from it); the fallback
            // only guards the type.
            let drawn = rng.choose_index(least_pulled.len()).unwrap_or(0);
            return Ok(least_pulled.get(drawn).copied());
        }

        let context = self.dirichlet_decay_context();
        let reward_table = self.reward_table;
        let eligible_slots = (0..self.slots.len()).filter(eligible).collect::<Vec<_>>();
        if eligible_slots.is_empty() {
            return Ok(None);
        }
        let arms = eligible_slots
            .iter()
            .map(|&index| {
                self.slots[index]
                    .dirichlet_arm()
                    .class_params(context, reward_table)
            })
            .collect::<Vec<_>>();
        self.dirichlet_sampler.reset_counters();
        let selection = sample_and_select(&mut self.dirichlet_sampler, rng, &arms)?;
        for (sample, &slot_index) in selection.samples.iter().zip(eligible_slots.iter()) {
            if let Some(cell) = self.last_dirichlet_samples.get_mut(slot_index) {
                *cell = Some(*sample);
            }
        }
        self.last_dirichlet_decision = Some(DirichletDecisionEvidence {
            decision: self.dirichlet_decision_counter,
            words_consumed: self.dirichlet_sampler.words_consumed(),
            polar_rejections: self.dirichlet_sampler.polar_rejections(),
            gamma_rejections: self.dirichlet_sampler.gamma_rejections(),
            cache_primed: self.dirichlet_sampler.cache_primed(),
        });
        Ok(eligible_slots.get(selection.selected).copied())
    }

    /// Returns the retained discounted Dirichlet (`dirichlet-ts/v1`) posterior
    /// state for `action_id`, for telemetry and replay assertions; `None` when
    /// no registered action matches. The counts are the per-class watermark
    /// values; decay them to a decision with
    /// [`DiscountedDirichletArmState::effective_counts_at`].
    #[must_use]
    pub fn dirichlet_arm_state(&self, action_id: &str) -> Option<DiscountedDirichletArmState> {
        self.slots
            .iter()
            .find(|slot| slot.action().operator_id.as_str() == action_id)
            .map(OperatorSelectionSlot::dirichlet_arm)
    }

    /// The current `dirichlet-ts/v1` decay context: the materialized decay
    /// factor (or [`ONE_Q32`] when decay is off) at the completed-decision
    /// watermark. Shared by selection (reads decayed counts) and feedback
    /// (stamps credited counts at the same decision).
    pub(super) fn dirichlet_decay_context(&self) -> DirichletDecayContext {
        DirichletDecayContext {
            gamma_q32: self.dirichlet_gamma_q32.unwrap_or(ONE_Q32),
            decision: self.dirichlet_decision_counter,
        }
    }

    /// Per-arm sampled `(Num, Den)` evidence for the most recent Dirichlet
    /// decision, or `None` when the effective policy is not `dirichlet-ts/v1`
    /// or this arm was not sampled (ineligible, or a cold-start decision).
    pub(super) fn dirichlet_arm_sample(
        &self,
        policy: OperatorSelectionPolicyKind,
        index: usize,
    ) -> Option<DirichletArmSample> {
        if policy != OperatorSelectionPolicyKind::DirichletTs {
            return None;
        }
        self.last_dirichlet_samples.get(index).copied().flatten()
    }

    /// The `dirichlet-ts/v1` scheme label when that policy drove the decision,
    /// otherwise `None` so other policies' evidence payloads stay byte-identical.
    pub(super) fn dirichlet_scheme_label(policy: OperatorSelectionPolicyKind) -> Option<String> {
        (policy == OperatorSelectionPolicyKind::DirichletTs)
            .then(|| DIRICHLET_TS_SCHEME_LABEL_V1.to_owned())
    }
}

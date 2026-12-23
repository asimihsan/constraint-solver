// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Seeded `integer-ucb-log2` selection and evidence for the operator
//! portfolio (v1 lifetime scoring and v2 discounted scoring).

#![expect(
    clippy::multiple_inherent_impl,
    reason = "UCB decision logic is split from policy dispatch and reward bookkeeping"
)]

use crate::{DeterministicRng, ReproducibleRng as _};

use super::super::error::UcbArithmeticError;
use super::super::model::OperatorEligibility;
use super::super::policy::{OperatorSelectionPolicyConfig, OperatorSelectionPolicyKind};
use super::super::ucb::{UcbArmEvidence, UcbConfig, UcbScore};
use super::super::ucb_discounted::{
    DiscountedUcbArmEvidence, UcbDecayContext, UcbEpsilonFloorEvidence,
};
use super::LnsOperatorSelector;

/// Per-decision scoring context shared by selection and evidence rows.
///
/// The total is computed once per decision so every arm's exploration term
/// sees the same horizon; the v2 variant additionally carries the decay
/// context the effective statistics were computed under.
#[derive(Clone, Copy)]
pub(super) enum UcbDecisionTotals {
    /// `integer-ucb-log2/v1`: checked sum of lifetime retained pulls.
    V1 {
        /// Eligible lifetime pull total.
        total_pulls: u64,
    },
    /// `integer-ucb-log2/v2`: checked sum of discounted Q32 pull counts.
    V2 {
        /// Eligible discounted pull total in Q32 fixed point.
        total_pulls_q32: u64,
        /// Decay context (gamma and current decision) for effective stats.
        context: UcbDecayContext,
    },
}

impl<P> LnsOperatorSelector<P> {
    /// Seeded `integer-ucb-log2` selection (Hendel 2022 discipline).
    ///
    /// Cold start: while any eligible arm has fewer than
    /// `cold_start_min_pulls` retained lifetime pulls, one such least-pulled
    /// arm is selected uniformly at random from the seeded selection stream.
    /// Under prompt reward crediting the uniform draws over the shrinking
    /// least-pulled set realize a seed-derived random permutation walk
    /// without retaining permutation state; when ledger crediting lags, an
    /// arm may be drawn again before its pull registers, so the threshold is
    /// a floor on retained pulls, not on selections.
    ///
    /// Epsilon floor (only when `epsilon_floor_per_mille > 0`): after cold
    /// start completes, exactly one per-mille word is drawn from the same
    /// seeded stream; if it falls below the floor the decision selects
    /// uniformly among eligible arms with one further draw and no tie-break
    /// draws occur. Zero epsilon draws nothing, keeping the v1 stream
    /// bit-exact. This draw order is part of the replay contract.
    ///
    /// Thereafter the maximum `ucb_q` wins, with exact score ties broken
    /// uniformly at random from the same stream. With no decay half-life the
    /// scoring arithmetic is the exact locked v1 path over lifetime pulls;
    /// with a finite half-life it is the frozen v2 discounted path.
    /// `total_pulls` sums the scheme's retained counts over
    /// currently-eligible arms only. Same seed and arm state always
    /// reproduce the same choice.
    pub(super) fn choose_ucb(
        &mut self,
        eligibility: &[OperatorEligibility],
        rng: &mut DeterministicRng,
    ) -> Result<Option<usize>, UcbArithmeticError> {
        let OperatorSelectionPolicyConfig::Ucb(config) = self.policy.policy_config() else {
            return Ok(None);
        };
        // Every UCB decision — cold start, floor, or argmax — advances the
        // lazy-decay clock exactly once.
        self.ucb_decision_counter = self.ucb_decision_counter.saturating_add(1);
        self.last_ucb_floor = None;
        let eligible = |index: &usize| eligibility[*index].is_eligible();
        let cold_pull_floor = (0..self.slots.len())
            .filter(eligible)
            .map(|index| self.slots[index].ucb_arm().pulls)
            .filter(|pulls| *pulls < config.cold_start_min_pulls.get())
            .min();
        if let Some(floor) = cold_pull_floor {
            let least_pulled = (0..self.slots.len())
                .filter(eligible)
                .filter(|index| self.slots[*index].ucb_arm().pulls == floor)
                .collect::<Vec<_>>();
            // `least_pulled` is nonempty (the floor came from it), so the
            // draw is always Some; the fallback only guards the type.
            let drawn = rng.choose_index(least_pulled.len()).unwrap_or(0);
            return Ok(least_pulled.get(drawn).copied());
        }
        if let Some(selected) = self.choose_epsilon_floor(config, eligibility, rng) {
            return Ok(Some(selected));
        }
        self.choose_ucb_argmax(config, eligibility, rng)
    }

    /// One seeded per-mille draw deciding a total-epsilon floor selection.
    ///
    /// Returns the uniformly drawn eligible arm on a floor decision, `None`
    /// otherwise; records the draw as evidence either way. Draws nothing when
    /// the floor is disabled.
    fn choose_epsilon_floor(
        &mut self,
        config: UcbConfig,
        eligibility: &[OperatorEligibility],
        rng: &mut DeterministicRng,
    ) -> Option<usize> {
        if config.epsilon_floor_per_mille == 0 {
            return None;
        }
        let drawn_per_mille = rng.choose_u64_below(1_000).unwrap_or(0);
        let floor_selected = drawn_per_mille < config.epsilon_floor_per_mille;
        self.last_ucb_floor = Some(UcbEpsilonFloorEvidence {
            drawn_per_mille,
            floor_selected,
        });
        if !floor_selected {
            return None;
        }
        let eligible_arms = (0..self.slots.len())
            .filter(|index| eligibility[*index].is_eligible())
            .collect::<Vec<_>>();
        let drawn = rng.choose_index(eligible_arms.len()).unwrap_or(0);
        eligible_arms.get(drawn).copied()
    }

    /// Maximum-score selection with seeded reservoir tie-breaking.
    fn choose_ucb_argmax(
        &self,
        config: UcbConfig,
        eligibility: &[OperatorEligibility],
        rng: &mut DeterministicRng,
    ) -> Result<Option<usize>, UcbArithmeticError> {
        let totals = self.ucb_decision_totals(eligibility)?;
        let eligible = |index: &usize| eligibility[*index].is_eligible();
        let mut best: Option<(usize, i64)> = None;
        let mut tie_count = 0_u64;
        for index in (0..self.slots.len()).filter(eligible) {
            let score = self.score_arm(config, totals, index)?;
            best = match best {
                Some((_, best_q)) if score.ucb_q > best_q => {
                    tie_count = 1;
                    Some((index, score.ucb_q))
                }
                // Exact tie: reservoir draw keeps the winner uniform over
                // every tied arm regardless of iteration order.
                Some((best_index, best_q)) if score.ucb_q == best_q => {
                    tie_count = tie_count.saturating_add(1);
                    if rng.choose_u64_below(tie_count) == Some(0) {
                        Some((index, score.ucb_q))
                    } else {
                        Some((best_index, best_q))
                    }
                }
                Some(retained) => Some(retained),
                None => {
                    tie_count = 1;
                    Some((index, score.ucb_q))
                }
            };
        }
        Ok(best.map(|(index, _score)| index))
    }

    /// Scores one arm under the scheme selected by the decision totals.
    fn score_arm(
        &self,
        config: UcbConfig,
        totals: UcbDecisionTotals,
        index: usize,
    ) -> Result<UcbScore, UcbArithmeticError> {
        match totals {
            UcbDecisionTotals::V1 { total_pulls } => {
                let arm = self.slots[index].ucb_arm();
                UcbScore::compute(
                    arm.reward_sum,
                    arm.pulls,
                    total_pulls,
                    config.coefficient_ppm,
                )
            }
            UcbDecisionTotals::V2 {
                total_pulls_q32,
                context,
            } => {
                let (pulls_q32, reward_sum_q32) =
                    self.slots[index].ucb_discounted_arm().effective_at(context);
                UcbScore::compute_discounted(
                    reward_sum_q32,
                    pulls_q32,
                    total_pulls_q32,
                    config.coefficient_ppm,
                )
            }
        }
    }

    /// Checked per-decision pull totals over the eligible arms under the
    /// active scheme, computed once and shared by selection and evidence.
    fn ucb_decision_totals(
        &self,
        eligibility: &[OperatorEligibility],
    ) -> Result<UcbDecisionTotals, UcbArithmeticError> {
        match self.ucb_gamma_q32 {
            None => {
                let mut total_pulls = 0_u64;
                for (index, slot) in self.slots.iter().enumerate() {
                    if eligibility[index].is_eligible() {
                        total_pulls = total_pulls
                            .checked_add(slot.ucb_arm().pulls)
                            .ok_or(UcbArithmeticError::TotalPullsOverflow)?;
                    }
                }
                Ok(UcbDecisionTotals::V1 { total_pulls })
            }
            Some(gamma_q32) => {
                let context = UcbDecayContext {
                    gamma_q32,
                    decision: self.ucb_decision_counter,
                };
                let mut total_pulls_q32 = 0_u64;
                for (index, slot) in self.slots.iter().enumerate() {
                    if eligibility[index].is_eligible() {
                        let (pulls_q32, _reward) = slot.ucb_discounted_arm().effective_at(context);
                        total_pulls_q32 = total_pulls_q32
                            .checked_add(pulls_q32)
                            .ok_or(UcbArithmeticError::TotalPullsOverflow)?;
                    }
                }
                Ok(UcbDecisionTotals::V2 {
                    total_pulls_q32,
                    context,
                })
            }
        }
    }

    /// Per-decision eligible pull totals for evidence rows, computed once and
    /// shared by every record in the decision. `None` when the effective
    /// policy is not UCB or the checked total is unrepresentable.
    pub(super) fn ucb_decision_total(
        &self,
        policy: OperatorSelectionPolicyKind,
        eligibility: &[OperatorEligibility],
    ) -> Option<UcbDecisionTotals> {
        (policy == OperatorSelectionPolicyKind::Ucb)
            .then(|| self.ucb_decision_totals(eligibility).ok())
            .flatten()
    }

    /// Evidence-only UCB arm row: pulls, reward, and score terms.
    ///
    /// Zero-pull arms and arithmetic-overflow scores report `score: None`;
    /// partially cold arms (pulled, but still below the forced-exploration
    /// threshold) report their score even though selection ignores it. The
    /// selection path itself surfaces overflow as a typed error, so evidence
    /// never invents a substitute score. Under the discounted scheme the row
    /// additionally reports the effective decayed statistics.
    pub(super) fn ucb_arm_evidence(
        &self,
        policy: OperatorSelectionPolicyKind,
        totals: Option<UcbDecisionTotals>,
        index: usize,
    ) -> Option<UcbArmEvidence> {
        if policy != OperatorSelectionPolicyKind::Ucb {
            return None;
        }
        let OperatorSelectionPolicyConfig::Ucb(config) = self.policy.policy_config() else {
            return None;
        };
        let arm = self.slots[index].ucb_arm();
        let (score, discounted) = match (arm.pulls > 0, totals) {
            (true, Some(decision_totals)) => (
                self.score_arm(config, decision_totals, index).ok(),
                self.discounted_arm_evidence(decision_totals, index),
            ),
            (false, Some(decision_totals)) => {
                (None, self.discounted_arm_evidence(decision_totals, index))
            }
            (_, None) => (None, None),
        };
        Some(UcbArmEvidence {
            pulls: arm.pulls,
            reward_sum: arm.reward_sum,
            score,
            discounted,
        })
    }

    /// Effective discounted statistics row under the v2 scheme.
    fn discounted_arm_evidence(
        &self,
        totals: UcbDecisionTotals,
        index: usize,
    ) -> Option<DiscountedUcbArmEvidence> {
        let UcbDecisionTotals::V2 { context, .. } = totals else {
            return None;
        };
        let state = self.slots[index].ucb_discounted_arm();
        let (effective_pulls_q32, effective_reward_sum_q32) = state.effective_at(context);
        Some(DiscountedUcbArmEvidence {
            effective_pulls_q32,
            effective_reward_sum_q32,
            last_update_decision: state.last_update_decision,
        })
    }
}

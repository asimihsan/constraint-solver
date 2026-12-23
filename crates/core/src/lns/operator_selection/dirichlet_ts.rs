// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! `dirichlet-ts/v1` policy configuration and per-arm posterior state.
//!
//! Each arm keeps one discounted count per outcome class, aged by the exact
//! discounted UCB decay arithmetic (same half-life knob, same lazy `gamma^Delta`
//! watermark, same Q32 count representation). The Dirichlet concentration is:
//!
//! ```text
//! alpha_ij  =    1     +    decayed_count_ij
//!               ^^^         ^^^^^^^^^^^^^^^^
//!            structural      real observations AND configured
//!            floor,          priors, decaying together
//!            never decays
//! ```
//!
//! # The two things called "prior"
//!
//! The `+1` is additive and **never** decayed, so `alpha >= 1` holds by
//! construction for every class regardless of the decayed-count history. That
//! is the decisive simplification for the fixed-point sampler: Marsaglia–Tsang
//! generates `Gamma(alpha, 1)` directly only for `alpha >= 1`, and the
//! `alpha < 1` workaround needs an `exp` boost transform that the frozen
//! `constraint-solver-fixed-point` crate does not have and whose underflow is
//! the worst hazard in the chain.
//!
//! Calling that `+1` a "prior" is standard Bayesian vocabulary (it makes an
//! empty arm a uniform `Dirichlet(1, ..., 1)`), and it collides with the
//! *configurable* prior in [`DirichletClassPriors`]. They are not the same
//! thing and are not in tension: the `+1` is a floor on `alpha`, while a
//! configured prior is an initial value of `count`. So "the `+1` is never
//! decayed" and "a prior ages out like any other observation" are both true —
//! they sit on opposite sides of the plus sign.

use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};

use crate::{CheckerStatus, OperatorRewardTable, RewardClass};

use super::dirichlet_fx::ONE_RAW;
use super::dirichlet_prior::DirichletClassPriors;
use super::dirichlet_prior_table::DirichletPriorTable;
use super::dirichlet_selection::DirichletClassParam;
use super::ucb_decay::{ONE_Q32, decay_unsigned_q32, pow_q32};

use super::dirichlet_sampler::DIRICHLET_TS_SCHEME_LABEL_V1;

/// Canonical outcome-class order for `dirichlet-ts/v1`.
///
/// The nine repaired-outcome classes an arm can produce, in a frozen order:
/// class ordering is part of the versioned scheme (it fixes the RNG-draw order
/// and the serialized count layout). `SampledNotRepaired` is excluded — it is
/// not an outcome of a repaired arm and carries zero utility.
pub const DIRICHLET_TS_CLASSES: [RewardClass; DIRICHLET_TS_CLASS_COUNT] = [
    RewardClass::NewGlobalBest,
    RewardClass::AcceptedImprovement,
    RewardClass::AcceptedNonImproving,
    RewardClass::Rejected,
    RewardClass::RejectedByMemory,
    RewardClass::Infeasible,
    RewardClass::Unsupported,
    RewardClass::BuildFailed,
    RewardClass::Timeout,
];

/// Number of Dirichlet outcome classes (`J`).
pub const DIRICHLET_TS_CLASS_COUNT: usize = 9;

/// Default forced cold-start pulls per arm before its posterior is trusted.
///
/// Matches the UCB convention (Choco/SCIP force one pull per arm); Thompson
/// sampling is already randomized, so one is sufficient.
pub const DEFAULT_DIRICHLET_TS_COLD_START_MIN_PULLS: NonZeroU64 = NonZeroU64::MIN;

/// Configuration for the discounted Dirichlet Thompson-sampling policy.
///
/// No epsilon floor and no exploration coefficient: Thompson sampling is
/// intrinsically randomized, so the only knobs are the shared decay half-life
/// and the cold-start floor.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, bon::Builder)]
pub struct DirichletTsConfig {
    /// Exponential-forgetting half-life in selection decisions.
    ///
    /// `None` keeps lifetime (undecayed) class counts. `Some(h)` ages every
    /// class count by `gamma = 2^(-1/h)` per selection decision, exactly as in
    /// discounted UCB, so a neglected arm's posterior widens
    /// back toward the prior after a regime change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decay_half_life_decisions: Option<NonZeroU64>,
    /// Minimum forced pulls per arm before its sampled posterior is trusted.
    ///
    /// Arms below this threshold are selected first, in seed-derived random
    /// order. Zero is unrepresentable ([`NonZeroU64`]).
    #[builder(default = DEFAULT_DIRICHLET_TS_COLD_START_MIN_PULLS)]
    #[serde(default = "default_cold_start_min_pulls")]
    pub cold_start_min_pulls: NonZeroU64,
    /// Static per-destroy-family prior pseudo-counts seeded into fresh arms.
    ///
    /// `None` (the default) seeds nothing and is bit-identical to arms that
    /// start empty. A prior is authored in milli-counts and behaves exactly
    /// like outcomes the arm was born having seen -- including decaying on the
    /// same schedule, so [`Self::decay_half_life_decisions`] cannot make one
    /// permanent. See [`DirichletClassPriors`] for why that is the whole point.
    ///
    /// Keyed per destroy family, because a prior shared by every arm cannot
    /// express "operator X tends to be better": it seeds all arms identically
    /// and so only narrows every posterior equally. See [`DirichletPriorTable`]
    /// for why the family is the right key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class_priors: Option<DirichletPriorTable>,
}

const fn default_cold_start_min_pulls() -> NonZeroU64 {
    DEFAULT_DIRICHLET_TS_COLD_START_MIN_PULLS
}

impl DirichletTsConfig {
    /// Opinionated robust default: decay off, one forced cold-start pull.
    #[must_use]
    pub const fn robust_default() -> Self {
        Self {
            decay_half_life_decisions: None,
            cold_start_min_pulls: DEFAULT_DIRICHLET_TS_COLD_START_MIN_PULLS,
            class_priors: None,
        }
    }

    /// The stable scheme label; the scheme is `dirichlet-ts/v1` regardless of
    /// the decay half-life (decay reuses the discounted UCB arithmetic,
    /// not a distinct sampler contract).
    #[must_use]
    pub const fn scheme_label(&self) -> &'static str {
        DIRICHLET_TS_SCHEME_LABEL_V1
    }
}

impl Default for DirichletTsConfig {
    fn default() -> Self {
        Self::robust_default()
    }
}

/// Frozen decay context for one `dirichlet-ts/v1` update or decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DirichletDecayContext {
    /// Materialized per-decision decay factor in Q32 fixed point.
    pub gamma_q32: u64,
    /// Current selection-decision index (the lazy-decay "now").
    pub decision: u64,
}

/// Per-arm discounted outcome-class counts for `dirichlet-ts/v1`.
///
/// Counts are Q32 fixed point (one observed outcome is `2^32` units) and decay
/// lazily from `last_update_decision` to the reader's decision by `gamma^Delta`,
/// mirroring [`super::ucb_discounted::DiscountedUcbArmState`]. Unlike UCB pulls,
/// a decayed class count is **not** floored at one unit: a class may age back
/// to zero, returning `alpha` to the undecayed `+1` prior.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct DiscountedDirichletArmState {
    /// Discounted per-class counts in Q32 at the watermark, in
    /// [`DIRICHLET_TS_CLASSES`] order.
    pub counts_q32: [u64; DIRICHLET_TS_CLASS_COUNT],
    /// Selection-decision watermark the counts are exact at.
    pub last_update_decision: u64,
    /// Lifetime forced-pull count (undecayed), used only for the cold-start
    /// floor comparison so cold start is identical with or without decay.
    pub lifetime_pulls: u64,
}

impl DiscountedDirichletArmState {
    /// An arm born having seen `priors` -- the pseudo-counts go straight into
    /// `counts_q32`, which is what makes them indistinguishable from real
    /// observations from here on: they decay on the same schedule and are
    /// overtaken by real outcomes without any special case.
    ///
    /// A uniform (or absent) prior yields [`Self::default`] exactly, so the
    /// default path stays bit-identical rather than merely equivalent.
    ///
    /// # Examples
    ///
    /// A one-count prior is indistinguishable from having observed the outcome
    /// once — which is the entire design, stated as an assertion:
    ///
    /// ```
    /// use constraint_solver_core::{
    ///     DirichletClassPriors, DiscountedDirichletArmState, PRIOR_MILLI_PER_COUNT,
    ///     UCB_COUNT_SCALE_Q32,
    /// };
    ///
    /// let mut milli = [0_u64; 9];
    /// milli[0] = PRIOR_MILLI_PER_COUNT; // exactly one observation
    /// let priors = DirichletClassPriors::new(milli)?;
    ///
    /// let born_knowing = DiscountedDirichletArmState::seeded(Some(&priors));
    /// assert_eq!(born_knowing.counts_q32[0], UCB_COUNT_SCALE_Q32);
    ///
    /// // A prior is a count, not a pull: cold start is unaffected, so a seeded
    /// // arm still earns its forced pull rather than skipping it.
    /// assert_eq!(born_knowing.lifetime_pulls(), 0);
    /// # Ok::<(), constraint_solver_core::DirichletPriorError>(())
    /// ```
    #[must_use]
    pub fn seeded(priors: Option<&DirichletClassPriors>) -> Self {
        let Some(seeding) = priors else {
            return Self::default();
        };
        Self {
            counts_q32: seeding.seed_counts_q32(),
            ..Self::default()
        }
    }

    /// Returns the effective (decayed) per-class counts at `context.decision`
    /// without mutating the state. With `gamma_q32 == ONE_Q32` (decay off) the
    /// counts are returned unchanged.
    #[must_use]
    pub fn effective_counts_at(
        &self,
        context: DirichletDecayContext,
    ) -> [u64; DIRICHLET_TS_CLASS_COUNT] {
        let elapsed = context.decision.saturating_sub(self.last_update_decision);
        if elapsed == 0 || context.gamma_q32 == ONE_Q32 {
            return self.counts_q32;
        }
        let factor = pow_q32(context.gamma_q32, elapsed);
        let mut decayed = self.counts_q32;
        let mut index = 0_usize;
        while index < DIRICHLET_TS_CLASS_COUNT {
            decayed[index] = decay_unsigned_q32(self.counts_q32[index], factor);
            index = index.saturating_add(1);
        }
        decayed
    }

    /// Credits one observed outcome for `class` at `context.decision`: the
    /// counts decay from the watermark to now, the observed class gains one
    /// Q32 unit, the watermark advances, and the lifetime pull count grows.
    ///
    /// Classes outside [`DIRICHLET_TS_CLASSES`] (only `SampledNotRepaired`) are
    /// not modeled and are ignored, but the pull still counts for cold start.
    pub fn credit_outcome(&mut self, context: DirichletDecayContext, class: RewardClass) {
        self.counts_q32 = self.effective_counts_at(context);
        self.last_update_decision = context.decision;
        self.lifetime_pulls = self.lifetime_pulls.saturating_add(1);
        if let Some(slot) = class_index(class)
            && let Some(count) = self.counts_q32.get_mut(slot)
        {
            *count = count.saturating_add(ONE_Q32);
        }
    }

    /// Builds the per-class `(alpha_raw, utility)` parameters for the sampler
    /// at `context.decision`, using `reward_table` for the tiered utilities.
    ///
    /// `alpha_ij = 1 + decayed_count_ij`: the raw Q64.64 encoding is
    /// `ONE_RAW + (count_q32 << 32)` — exact, since a Q32 count `c/2^32` scaled
    /// to Q64.64 is `c << 32`.
    #[must_use]
    pub fn class_params(
        &self,
        context: DirichletDecayContext,
        reward_table: OperatorRewardTable,
    ) -> Vec<DirichletClassParam> {
        let counts = self.effective_counts_at(context);
        let mut params = Vec::with_capacity(DIRICHLET_TS_CLASS_COUNT);
        let mut index = 0_usize;
        while index < DIRICHLET_TS_CLASS_COUNT {
            let class = DIRICHLET_TS_CLASSES[index];
            let utility = reward_table
                .points_for(class, CheckerStatus::NotRun)
                .total();
            let alpha_raw = ONE_RAW.saturating_add(i128::from(counts[index]) << 32);
            params.push(DirichletClassParam { alpha_raw, utility });
            index = index.saturating_add(1);
        }
        params
    }

    /// Lifetime (undecayed) forced-pull count, for the cold-start floor.
    #[must_use]
    pub const fn lifetime_pulls(&self) -> u64 {
        self.lifetime_pulls
    }
}

/// Returns the [`DIRICHLET_TS_CLASSES`] index of `class`, or `None` for the
/// unmodeled `SampledNotRepaired` class.
fn class_index(class: RewardClass) -> Option<usize> {
    DIRICHLET_TS_CLASSES
        .iter()
        .position(|&candidate| candidate == class)
}

#[cfg(test)]
#[expect(
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    reason = "ONE_Q32 / 2 is the exact Q32 encoding of a one-half decay factor; \
              writing the literal instead would obscure which gamma is meant"
)]
mod prior_tests {
    use super::*;
    use crate::lns::operator_selection::dirichlet_prior::PRIOR_MILLI_PER_COUNT;

    fn priors_on_first_class(milli: u64) -> DirichletClassPriors {
        let mut counts = [0_u64; DIRICHLET_TS_CLASS_COUNT];
        counts[0] = milli;
        DirichletClassPriors::new(counts).expect("within cap")
    }

    fn decay_context(gamma_q32: u64, decision: u64) -> DirichletDecayContext {
        DirichletDecayContext {
            gamma_q32,
            decision,
        }
    }

    /// The default must be *bit-identical*, not merely similar: `dirichlet-ts/v1`
    /// promises identical native and wasm output, so an option whose default
    /// shifted any count would be a scheme break in disguise.
    #[test]
    fn an_absent_or_uniform_prior_is_bit_identical_to_an_unseeded_arm() {
        let unseeded = DiscountedDirichletArmState::default();

        assert_eq!(DiscountedDirichletArmState::seeded(None), unseeded);
        assert_eq!(
            DiscountedDirichletArmState::seeded(Some(&DirichletClassPriors::uniform())),
            unseeded
        );
        assert_eq!(DirichletTsConfig::robust_default().class_priors, None);
    }

    /// A prior is just an observation the arm was born having seen, so seeding
    /// one must land in exactly the same place crediting the outcome would.
    #[test]
    fn a_whole_count_prior_matches_having_observed_the_outcome() {
        let seeded = DiscountedDirichletArmState::seeded(Some(&priors_on_first_class(
            PRIOR_MILLI_PER_COUNT,
        )));

        let mut observed = DiscountedDirichletArmState::default();
        observed.credit_outcome(decay_context(ONE_Q32, 0), DIRICHLET_TS_CLASSES[0]);

        assert_eq!(
            seeded.counts_q32, observed.counts_q32,
            "a 1000-milli prior must be the same count as one real observation"
        );
    }

    /// The property the whole design exists for. A static hint that never dies
    /// is worse than no hint, because the arm can never learn its way out of a
    /// wrong one -- so decay must treat a pseudo-count exactly like a real one.
    #[test]
    fn decay_ages_a_prior_away_so_it_cannot_be_permanent() {
        let seeded = DiscountedDirichletArmState::seeded(Some(&priors_on_first_class(
            100 * PRIOR_MILLI_PER_COUNT,
        )));
        let initial = seeded.counts_q32[0];
        assert!(initial > 0, "the prior must actually seed something");

        // gamma well below one: a few hundred decisions of neglect.
        let gamma_q32 = ONE_Q32 / 2;
        let decayed = seeded.effective_counts_at(decay_context(gamma_q32, 64));

        assert_eq!(
            decayed[0], 0,
            "a prior must age to nothing like any other observation, not persist"
        );
    }

    /// Decay-off is the other half: with `gamma == 1` the prior is a lifetime
    /// count and stays exactly put, so the knob still means what it says.
    #[test]
    fn a_prior_is_untouched_when_decay_is_off() {
        let seeded = DiscountedDirichletArmState::seeded(Some(&priors_on_first_class(
            PRIOR_MILLI_PER_COUNT,
        )));

        assert_eq!(
            seeded.effective_counts_at(decay_context(ONE_Q32, 10_000)),
            seeded.counts_q32
        );
    }

    /// The invariant the fixed-point sampler is built on. Priors move the
    /// *count*, never the structural `+1`, so `alpha >= 1` survives any prior
    /// and any amount of decay -- which is why this needs no sampler change and
    /// no scheme bump.
    #[test]
    fn alpha_never_falls_below_one_for_any_prior_or_decay() {
        let table = OperatorRewardTable::default();
        for milli in [0_u64, 1, PRIOR_MILLI_PER_COUNT, 1_000_000] {
            let seeded = DiscountedDirichletArmState::seeded(Some(&priors_on_first_class(milli)));
            for (gamma_q32, decision) in [(ONE_Q32, 0), (ONE_Q32 / 2, 128), (1, 4_096)] {
                for param in seeded.class_params(decay_context(gamma_q32, decision), table) {
                    assert!(
                        param.alpha_raw >= ONE_RAW,
                        "alpha fell below one at prior {milli} milli, gamma {gamma_q32}"
                    );
                }
            }
        }
    }

    /// A prior has to actually reach the sampler, or it is inert config.
    #[test]
    fn a_prior_raises_the_alpha_the_sampler_sees() {
        let table = OperatorRewardTable::default();
        let context = decay_context(ONE_Q32, 0);

        let bare = DiscountedDirichletArmState::default().class_params(context, table);
        let seeded = DiscountedDirichletArmState::seeded(Some(&priors_on_first_class(
            PRIOR_MILLI_PER_COUNT,
        )))
        .class_params(context, table);

        assert_eq!(
            bare[0].alpha_raw, ONE_RAW,
            "an unseeded arm sits on the floor"
        );
        assert!(
            seeded[0].alpha_raw > bare[0].alpha_raw,
            "the seeded class must carry more concentration than the bare one"
        );
        assert_eq!(
            seeded[1].alpha_raw, bare[1].alpha_raw,
            "classes the prior says nothing about must be untouched"
        );
    }
}

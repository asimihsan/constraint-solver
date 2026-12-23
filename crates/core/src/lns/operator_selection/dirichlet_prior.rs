// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Static per-class priors for `dirichlet-ts`, expressed as pseudo-counts.
//!
//! A prior here is not a separate mechanism bolted onto the posterior: it is
//! simply **observations the arm is born having seen**. Seeding
//! [`DiscountedDirichletArmState::counts_q32`](super::dirichlet_ts::DiscountedDirichletArmState)
//! with `prior_ij` makes `alpha_ij = 1 + decayed(prior_ij + observed_ij)`, and
//! every property this needs falls out of that one choice rather than being
//! engineered separately:
//!
//! - **It ages out.** The decay machinery cannot tell a pseudo-count from a
//!   real one, so a prior fades on exactly the same `gamma^Delta` schedule.
//!   Decay-on therefore cannot make a prior permanent -- which is the whole
//!   risk with a static hint: a wrong prior that never dies is worse than no
//!   prior, because the arm can never learn its way out.
//! - **`alpha >= 1` still holds by construction.** The `+1` is structural and
//!   untouched; priors move the *count*, never the floor. That invariant is
//!   what lets the fixed-point sampler stay as it is, so this needs no sampler
//!   change and no scheme bump.
//! - **It is scale-free.** Pseudo-counts live in count units and are never
//!   multiplied by a reward scale, so tuning them cannot silently couple to the
//!   reward table the way a coefficient-times-reward-scale term would.
//! - **Uniform is free.** A zero prior means the counts start where they start
//!   today, so the default is bit-identical rather than merely equivalent.
//!
//! # Units
//!
//! Priors are authored in **milli-counts**: `1000` is one observation. That is
//! the surface an offline tuner sees -- plain integers, no fixed-point -- and it
//! converts exactly at the round numbers that matter (`1000` milli is exactly
//! `ONE_Q32`). Sub-integer priors are the interesting ones: a prior of 250
//! milli says "worth a quarter of an observation", which nudges a cold arm
//! without pretending to knowledge that a single real outcome cannot overturn.
//!
//! # Examples
//!
//! A quarter-count nudge toward `NewGlobalBest` (class 0), worth less than the
//! single real observation that can outweigh it:
//!
//! ```
//! use constraint_solver_core::{
//!     DirichletClassPriors, DirichletPriorTable, DirichletTsConfig, PRIOR_MILLI_PER_COUNT,
//!     UCB_COUNT_SCALE_Q32,
//! };
//!
//! let mut milli = [0_u64; 9];
//! milli[0] = PRIOR_MILLI_PER_COUNT / 4;
//! let priors = DirichletClassPriors::new(milli)?;
//!
//! // A quarter-count seeds a quarter of one observation's worth of count.
//! assert_eq!(priors.seed_counts_q32()[0], UCB_COUNT_SCALE_Q32 / 4);
//! assert!(!priors.asserts_nothing());
//!
//! // Which arm gets it is [`DirichletPriorTable`]'s job: this prior is a claim
//! // about one destroy family, not about every arm at once.
//! let config = DirichletTsConfig {
//!     class_priors: Some(
//!         DirichletPriorTable::uniform().with_family("destroy:graph-shatter", priors),
//!     ),
//!     ..DirichletTsConfig::robust_default()
//! };
//! # Ok::<(), constraint_solver_core::DirichletPriorError>(())
//! ```
//!
//! The default asserts nothing, and costs nothing:
//!
//! ```
//! use constraint_solver_core::{DirichletClassPriors, DiscountedDirichletArmState};
//!
//! let priors = DirichletClassPriors::uniform();
//! assert!(priors.asserts_nothing());
//! // Not merely equivalent to an unseeded arm -- the same bits.
//! assert_eq!(
//!     DiscountedDirichletArmState::seeded(Some(&priors)),
//!     DiscountedDirichletArmState::default()
//! );
//! ```
//!
//! The structural +1 keeps each class parameter at least one. The configured
//! prior supplies initial counts that decay as observations accumulate.

use serde::{Deserialize, Serialize};

use super::dirichlet_ts::DIRICHLET_TS_CLASS_COUNT;
use super::ucb_decay::ONE_Q32;

/// Milli-counts per whole observation: `1000` milli is one outcome.
pub const PRIOR_MILLI_PER_COUNT: u64 = 1_000;

/// Largest prior any single class may carry, in milli-counts.
///
/// A thousand fictitious observations is already far past useful -- a prior
/// that large takes many real outcomes to overturn and stops being a hint --
/// and the cap keeps the Q32 conversion comfortably inside `u64`
/// (`1e6 * 2^32` is ~4.3e15 against `u64::MAX` ~1.8e19). It is a guardrail on
/// authoring mistakes, not a tuning boundary.
pub const MAX_PRIOR_MILLI_COUNTS: u64 = 1_000_000;

/// The largest seed [`DirichletClassPriors::seed_counts_q32`] can produce: the
/// cap expressed in Q32 counts (`MAX_PRIOR_MILLI_COUNTS` milli is 1000 whole
/// observations).
const MAX_SEED_COUNTS_Q32: u64 = 1_000 * ONE_Q32;

/// Static per-class prior pseudo-counts, in [`DIRICHLET_TS_CLASSES`] order.
///
/// [`DIRICHLET_TS_CLASSES`]: super::dirichlet_ts::DIRICHLET_TS_CLASSES
///
/// The array mirrors the frozen class order that `counts_q32` already uses, so
/// a prior lines up with the counts it seeds. Default is all-zero: no prior,
/// bit-identical to an unseeded arm.
///
/// Deserialization routes through [`Self::new`] via `try_from`, so an authored
/// prior faces the same cap as a programmatic one. A derived transparent
/// `Deserialize` would write `milli_counts` directly and silently accept any
/// `u64`, which would make the reject-don't-clamp contract true only for
/// callers who happened not to use serde. The paired `into` keeps the wire
/// shape a bare array, exactly as `transparent` did.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    try_from = "[u64; DIRICHLET_TS_CLASS_COUNT]",
    into = "[u64; DIRICHLET_TS_CLASS_COUNT]"
)]
pub struct DirichletClassPriors {
    milli_counts: [u64; DIRICHLET_TS_CLASS_COUNT],
}

impl TryFrom<[u64; DIRICHLET_TS_CLASS_COUNT]> for DirichletClassPriors {
    type Error = DirichletPriorError;

    fn try_from(milli_counts: [u64; DIRICHLET_TS_CLASS_COUNT]) -> Result<Self, Self::Error> {
        Self::new(milli_counts)
    }
}

impl From<DirichletClassPriors> for [u64; DIRICHLET_TS_CLASS_COUNT] {
    fn from(priors: DirichletClassPriors) -> Self {
        priors.milli_counts
    }
}

impl DirichletClassPriors {
    /// A prior that asserts nothing. Seeds no counts, so an arm built with it
    /// is bit-identical to one built without.
    #[must_use]
    pub const fn uniform() -> Self {
        Self {
            milli_counts: [0; DIRICHLET_TS_CLASS_COUNT],
        }
    }

    /// Builds a prior from per-class milli-counts in the frozen class order.
    ///
    /// Values above [`MAX_PRIOR_MILLI_COUNTS`] are rejected rather than
    /// clamped: silently shrinking a tuned value would make an offline study
    /// optimize a point the solver never actually ran.
    ///
    /// This is the **only** way to build a prior with a non-zero count, which is
    /// deliberate: the serde path routes here through `TryFrom` rather than
    /// writing the private array, so the cap cannot be sidestepped by authoring
    /// a config instead of calling this.
    ///
    /// `const`, so a static per-domain prior can be authored and validated at
    /// compile time rather than trusted at startup.
    ///
    /// # Errors
    ///
    /// [`DirichletPriorError::TooLarge`] if any class exceeds the cap.
    pub const fn new(
        milli_counts: [u64; DIRICHLET_TS_CLASS_COUNT],
    ) -> Result<Self, DirichletPriorError> {
        let mut index = 0_usize;
        while index < DIRICHLET_TS_CLASS_COUNT {
            let milli = milli_counts[index];
            if milli > MAX_PRIOR_MILLI_COUNTS {
                return Err(DirichletPriorError::TooLarge {
                    class_index: index,
                    milli_counts: milli,
                });
            }
            index = index.saturating_add(1);
        }
        Ok(Self { milli_counts })
    }

    /// Per-class milli-counts in the frozen class order.
    #[must_use]
    pub const fn milli_counts(&self) -> &[u64; DIRICHLET_TS_CLASS_COUNT] {
        &self.milli_counts
    }

    /// True when this prior seeds nothing, and so leaves behavior unchanged.
    #[must_use]
    pub fn asserts_nothing(&self) -> bool {
        self.milli_counts.iter().all(|milli| *milli == 0)
    }

    /// The seed counts this prior contributes, in Q32, in class order.
    ///
    /// Exact at whole counts (`1000` milli maps to exactly `ONE_Q32`) and
    /// truncating below them. Truncation is deterministic integer arithmetic,
    /// which is the only property the frozen scheme requires -- the value need
    /// not be the closest representable one, it must be the *same* one on every
    /// target.
    #[must_use]
    pub fn seed_counts_q32(&self) -> [u64; DIRICHLET_TS_CLASS_COUNT] {
        let mut seeds = [0_u64; DIRICHLET_TS_CLASS_COUNT];
        let mut index = 0_usize;
        while index < DIRICHLET_TS_CLASS_COUNT {
            // Every construction path (`new`, and `TryFrom` for serde) enforces
            // the cap, so the product is bounded by 1e6 * 2^32 ~= 4.3e15 and
            // `checked_mul` cannot fail. It stays checked anyway, and falls back
            // to the cap's seed rather than zero: if a future change ever breaks
            // the invariant, an over-large prior is the honest reading of the
            // author's intent, whereas zero would silently mean "no prior".
            seeds[index] = self.milli_counts[index]
                .checked_mul(ONE_Q32)
                .and_then(|scaled| scaled.checked_div(PRIOR_MILLI_PER_COUNT))
                .unwrap_or(MAX_SEED_COUNTS_Q32);
            index = index.saturating_add(1);
        }
        seeds
    }
}

/// Why a prior was rejected.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum DirichletPriorError {
    /// A class prior exceeded [`MAX_PRIOR_MILLI_COUNTS`].
    #[error(
        "dirichlet class prior at index {class_index} is {milli_counts} milli-counts, \
         above the {MAX_PRIOR_MILLI_COUNTS} cap"
    )]
    TooLarge {
        /// Index into the frozen class order.
        class_index: usize,
        /// The offending value.
        milli_counts: u64,
    },
}

#[cfg(test)]
#[expect(
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    reason = "these tests assert exact fixed-point conversions, so the expected \
              value is most legible written as the division it must equal \
              (ONE_Q32 / 4 for a quarter-count); both sides are exact here"
)]
mod tests {
    use super::*;

    #[test]
    fn a_uniform_prior_asserts_nothing_and_seeds_nothing() {
        let prior = DirichletClassPriors::uniform();
        assert!(prior.asserts_nothing());
        assert_eq!(prior.seed_counts_q32(), [0; DIRICHLET_TS_CLASS_COUNT]);
    }

    /// The default must be the *same bits* as no prior at all, not merely
    /// similar: `dirichlet-ts/v1` promises identical native and wasm output, so
    /// a default that shifted any count would be a scheme break wearing the
    /// clothes of a new option.
    #[test]
    fn the_default_prior_is_the_uniform_one() {
        assert_eq!(
            DirichletClassPriors::default(),
            DirichletClassPriors::uniform()
        );
        assert!(DirichletClassPriors::default().asserts_nothing());
    }

    /// One whole count converts exactly, because the sampler's `alpha` steps by
    /// exactly `ONE_Q32` per real observation -- a prior of `1000` milli must be
    /// indistinguishable from having seen the outcome once.
    #[test]
    fn a_whole_milli_count_converts_exactly_to_one_observation() {
        let mut milli = [0_u64; DIRICHLET_TS_CLASS_COUNT];
        milli[0] = PRIOR_MILLI_PER_COUNT;
        milli[1] = 2 * PRIOR_MILLI_PER_COUNT;
        let seeds = DirichletClassPriors::new(milli)
            .expect("within cap")
            .seed_counts_q32();

        assert_eq!(seeds[0], ONE_Q32, "1000 milli must be exactly one count");
        assert_eq!(seeds[1], 2 * ONE_Q32);
        assert_eq!(seeds[2], 0);
    }

    /// The point of sub-integer priors: a fractional hint a single real outcome
    /// can outweigh.
    #[test]
    fn a_fractional_prior_is_less_than_one_observation() {
        let mut milli = [0_u64; DIRICHLET_TS_CLASS_COUNT];
        milli[0] = PRIOR_MILLI_PER_COUNT / 4;
        let seeds = DirichletClassPriors::new(milli)
            .expect("within cap")
            .seed_counts_q32();

        assert_eq!(seeds[0], ONE_Q32 / 4);
        assert!(
            seeds[0] < ONE_Q32,
            "a quarter-count must not reach a full observation"
        );
    }

    /// Rejected, not clamped: a silently shrunk value would make an offline
    /// study report a score for a point the solver never ran.
    #[test]
    fn a_prior_above_the_cap_is_rejected_rather_than_clamped() {
        let mut milli = [0_u64; DIRICHLET_TS_CLASS_COUNT];
        milli[3] = MAX_PRIOR_MILLI_COUNTS + 1;

        assert_eq!(
            DirichletClassPriors::new(milli),
            Err(DirichletPriorError::TooLarge {
                class_index: 3,
                milli_counts: MAX_PRIOR_MILLI_COUNTS + 1,
            })
        );
    }

    /// The cap is inclusive, and the boundary value survives round-trip intact
    /// -- accepting it but storing something else would be the same bug the
    /// reject-don't-clamp rule exists to prevent.
    #[test]
    fn a_prior_exactly_at_the_cap_is_accepted() {
        let mut milli = [0_u64; DIRICHLET_TS_CLASS_COUNT];
        milli[0] = MAX_PRIOR_MILLI_COUNTS;

        assert_eq!(
            DirichletClassPriors::new(milli).map(|prior| *prior.milli_counts()),
            Ok(milli)
        );
    }

    /// The cap must hold on the **wire**, not just for callers who use `new`.
    /// A derived transparent `Deserialize` writes the private array directly and
    /// accepts any `u64`; the `try_from` route is what makes reject-don't-clamp
    /// a real contract instead of a convention. Regression: `u64::MAX` used to
    /// deserialize happily and seed ~1.8e16 counts via a saturating multiply.
    #[test]
    fn deserializing_a_prior_above_the_cap_is_rejected() {
        let json = format!("[{},0,0,0,0,0,0,0,0]", MAX_PRIOR_MILLI_COUNTS + 1);
        let parsed = serde_json::from_str::<DirichletClassPriors>(&json);
        assert!(
            parsed.is_err(),
            "a prior above the cap must not survive deserialization"
        );

        let saturating =
            serde_json::from_str::<DirichletClassPriors>("[18446744073709551615,0,0,0,0,0,0,0,0]");
        assert!(
            saturating.is_err(),
            "u64::MAX must be rejected, not silently saturated into a huge prior"
        );
    }

    /// The wire accepts what `new` accepts -- the cap is the only gate, so a
    /// legal prior must still round-trip. Without this, the test above could be
    /// satisfied by rejecting everything.
    #[test]
    fn a_legal_prior_still_round_trips_through_serde() {
        let mut milli = [0_u64; DIRICHLET_TS_CLASS_COUNT];
        milli[0] = PRIOR_MILLI_PER_COUNT / 4;
        milli[8] = MAX_PRIOR_MILLI_COUNTS;
        let prior = DirichletClassPriors::new(milli).expect("within cap");

        let json = serde_json::to_string(&prior).expect("serializes");
        assert_eq!(
            serde_json::from_str::<DirichletClassPriors>(&json).expect("round-trips"),
            prior
        );
    }

    /// The cap exists partly to keep the Q32 conversion inside `u64`; pin that
    /// the widest admissible prior still converts without saturating.
    #[test]
    fn the_widest_admissible_prior_converts_without_saturating() {
        let milli = [MAX_PRIOR_MILLI_COUNTS; DIRICHLET_TS_CLASS_COUNT];
        let seeds = DirichletClassPriors::new(milli)
            .expect("at cap")
            .seed_counts_q32();

        for seed in seeds {
            assert_eq!(
                seed,
                MAX_PRIOR_MILLI_COUNTS * ONE_Q32 / PRIOR_MILLI_PER_COUNT
            );
            assert!(seed < u64::MAX, "conversion must not saturate");
        }
    }
}

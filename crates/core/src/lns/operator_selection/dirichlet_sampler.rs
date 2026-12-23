// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic fixed-point sampler chain for `dirichlet-ts/v1`.
//!
//! Bottom-up, each layer frozen: canonical open uniform from the seeded
//! [`crate::DeterministicRng`] stream, Marsaglia *polar* standard normal
//! with the numerically stable factoring, and Marsaglia–Tsang `Gamma(alpha, 1)`
//! for `alpha >= 1`. There is no `alpha < 1` branch: the `dirichlet-ts/v1`
//! contract guarantees `alpha = 1 + decayed_count >= 1` by construction, which
//! removes the `exp` boost-transform and the worst underflow hazard.
//!
//! Every rejection loop is capped: exhaustion returns a typed
//! [`DirichletSamplerError`] (fail-closed, caller-visible) — never a silent
//! fallback sample, which would move probability mass, and never an unbounded
//! loop, which is a wasm/adversarial denial-of-service concern. Checked-overflow of the
//! fixed-point arithmetic is likewise a typed error; saturation is forbidden
//! inside the sampler.
//!
//! The cached second polar normal (`z1`) is versioned sampler state: it changes
//! RNG-word consumption and appears in known-answer vectors and serialized
//! selector state.

#![expect(
    clippy::min_ident_chars,
    clippy::many_single_char_names,
    reason = "the polar-normal and Marsaglia-Tsang kernels mirror the published \
              algorithms; single-letter names (x, y, s, c, d, u, v) preserve the \
              paper-to-code correspondence that is the audit surface here"
)]

use crate::Rng;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::dirichlet_fx::{C0331_RAW_F64, Fx, THIRD_RAW_F64};

/// Polar-normal rejection cap (Phase-0: `p_rej = 1 - pi/4 = 0.2146`; at 32
/// attempts the exhaustion probability is `~2^-66`, far under the `2^-40` bar).
pub const MAX_ATTEMPTS_POLAR: u32 = 32;

/// Marsaglia–Tsang rejection cap (Phase-0: worst `p_rej = 0.0483` at
/// `alpha = 1`; at 16 attempts the exhaustion probability is `~2^-64`).
pub const MAX_ATTEMPTS_MT: u32 = 16;

/// Stable scheme label for the discounted Dirichlet Thompson-sampling policy.
pub const DIRICHLET_TS_SCHEME_LABEL_V1: &str = "dirichlet-ts/v1";

/// Typed, fail-closed failure raised by the `dirichlet-ts/v1` sampler.
///
/// Every variant is caller-visible: the sampler never substitutes a fallback
/// sample, because a fallback silently changes the sampled distribution.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum DirichletSamplerError {
    /// The polar-normal rejection loop reached [`MAX_ATTEMPTS_POLAR`].
    #[error("dirichlet-ts polar-normal sampler exhausted {MAX_ATTEMPTS_POLAR} attempts")]
    PolarExhausted,
    /// The Marsaglia–Tsang gamma rejection loop reached [`MAX_ATTEMPTS_MT`].
    #[error("dirichlet-ts gamma sampler exhausted {MAX_ATTEMPTS_MT} attempts")]
    GammaExhausted,
    /// A checked fixed-point multiply/divide/add overflowed `I64F64` range.
    #[error("dirichlet-ts sampler fixed-point arithmetic overflowed I64F64 range")]
    ArithmeticOverflow,
    /// A gamma shape parameter below `1.0` reached the sampler (contract
    /// violation: the `+1` prior guarantees `alpha >= 1`).
    #[error("dirichlet-ts sampler received a gamma shape below 1.0")]
    ShapeBelowOne,
}

/// Whether the polar-normal cache held a value at the start of a draw.
///
/// Part of the versioned known-answer contract: the cached second normal
/// changes RNG-word consumption, so its presence is recorded per gamma draw.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NormalCacheState {
    /// The cache was empty; a fresh polar pair was generated (two normals,
    /// the second cached).
    Empty,
    /// The cache was primed; the cached second normal was consumed with no
    /// new uniforms drawn.
    Primed,
}

/// Deterministic fixed-point sampler over one seeded RNG stream.
///
/// Holds only the versioned polar-normal cache and the frozen constants; the
/// RNG is threaded in per call so the same stream position always reproduces
/// the same draw.
#[derive(Clone, Copy, Debug, Default)]
pub struct DirichletSampler {
    /// Cached second polar normal (`z1`), the versioned sampler state.
    cache: Option<Fx>,
    /// Running count of `u64` words consumed from the stream this decision.
    words_consumed: u64,
    /// Running count of rejected polar-normal attempts this decision.
    polar_rejections: u64,
    /// Running count of rejected Marsaglia–Tsang attempts this decision.
    gamma_rejections: u64,
}

impl DirichletSampler {
    /// A fresh sampler with an empty normal cache.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            cache: None,
            words_consumed: 0,
            polar_rejections: 0,
            gamma_rejections: 0,
        }
    }

    /// `u64` words consumed from the stream since the last [`Self::reset_counters`].
    #[must_use]
    pub const fn words_consumed(&self) -> u64 {
        self.words_consumed
    }

    /// Rejected polar-normal attempts since the last [`Self::reset_counters`].
    #[must_use]
    pub const fn polar_rejections(&self) -> u64 {
        self.polar_rejections
    }

    /// Rejected Marsaglia–Tsang attempts since the last [`Self::reset_counters`].
    #[must_use]
    pub const fn gamma_rejections(&self) -> u64 {
        self.gamma_rejections
    }

    /// True when the polar-normal cache currently holds a value.
    #[must_use]
    pub const fn cache_primed(&self) -> bool {
        self.cache.is_some()
    }

    /// Resets the per-decision word/rejection counters (the cache persists).
    pub const fn reset_counters(&mut self) {
        self.words_consumed = 0;
        self.polar_rejections = 0;
        self.gamma_rejections = 0;
    }

    /// Canonical open uniform in `(0, 1)`: a full `u64` draw as `r / 2^64`,
    /// rejecting 0 so `ln(u)` can never see zero. No float conversion.
    fn uniform(&mut self, rng: &mut impl Rng) -> Fx {
        loop {
            let word = rng.next_u64();
            self.words_consumed = self.words_consumed.saturating_add(1);
            if word != 0 {
                // Q64.64: the raw fractional value is exactly the u64 bits.
                return Fx::from_bits(i128::from(word));
            }
        }
    }

    /// Marsaglia polar standard normal with the numerically stable factoring:
    /// the unit-vector component `x / sqrt(s)` is formed first, then multiplied
    /// by `sqrt(-2 ln s)` — never `sqrt(-2 ln s / s)`, whose intermediate is
    /// unbounded as `s -> 0`. Returns the drawn normal and the cache state at
    /// entry; the second normal is cached.
    fn normal(
        &mut self,
        rng: &mut impl Rng,
    ) -> Result<(Fx, NormalCacheState), DirichletSamplerError> {
        if let Some(cached) = self.cache.take() {
            return Ok((cached, NormalCacheState::Primed));
        }
        let one = Fx::one();
        let two = Fx::from_small_int(2);
        let mut attempts = 0_u32;
        loop {
            attempts = attempts.saturating_add(1);
            if attempts > MAX_ATTEMPTS_POLAR {
                return Err(DirichletSamplerError::PolarExhausted);
            }
            let ux = self.uniform(rng);
            let uy = self.uniform(rng);
            let x = checked(checked(ux.checked_mul(two))?.checked_sub(one))?;
            let y = checked(checked(uy.checked_mul(two))?.checked_sub(one))?;
            let x2 = checked(x.checked_mul(x))?;
            let y2 = checked(y.checked_mul(y))?;
            let s = checked(x2.checked_add(y2))?;
            if !s.is_positive() || s >= one {
                self.polar_rejections = self.polar_rejections.saturating_add(1);
                continue;
            }
            let root_s = s.sqrt();
            let unit_x = checked(x.checked_div(root_s))?;
            let unit_y = checked(y.checked_div(root_s))?;
            let ln_s = s.ln().ok_or(DirichletSamplerError::ArithmeticOverflow)?;
            let neg_ln_s = checked(Fx::zero().checked_sub(ln_s))?;
            let magnitude_sq = checked(neg_ln_s.checked_mul(two))?; // -2 ln s >= 0
            let magnitude = magnitude_sq.sqrt();
            self.cache = Some(checked(unit_y.checked_mul(magnitude))?);
            return Ok((
                checked(unit_x.checked_mul(magnitude))?,
                NormalCacheState::Empty,
            ));
        }
    }

    /// Marsaglia–Tsang `Gamma(alpha, 1)` for `alpha >= 1` (raw Q64.64 shape).
    ///
    /// The squeeze test `u < 1 - 0.0331 * x^4`, the log acceptance test order,
    /// and the constants `1/3`, `0.0331`, `1/2` are frozen. `v = (1 + c*x)^3`
    /// carries an explicit cube-truncation reject guard (Phase-0 risk (c)): a
    /// tiny positive `1 + c*x` can truncate to raw zero and poison `ln(v)`.
    pub fn gamma_raw(
        &mut self,
        rng: &mut impl Rng,
        alpha_raw: i128,
    ) -> Result<GammaDraw, DirichletSamplerError> {
        let alpha = Fx::from_bits(alpha_raw);
        if alpha < Fx::one() {
            return Err(DirichletSamplerError::ShapeBelowOne);
        }
        let one = Fx::one();
        let half = Fx::half();
        let third = Fx::from_bits(THIRD_RAW_F64);
        let c0331 = Fx::from_bits(C0331_RAW_F64);
        let three = Fx::from_small_int(3);
        let d = checked(alpha.checked_sub(third))?;
        let c = checked(one.checked_div(checked(three.checked_mul(d.sqrt()))?))?;
        let mut attempts = 0_u32;
        loop {
            attempts = attempts.saturating_add(1);
            if attempts > MAX_ATTEMPTS_MT {
                return Err(DirichletSamplerError::GammaExhausted);
            }
            let (x, cache_state) = self.normal(rng)?;
            let base = checked(one.checked_add(checked(c.checked_mul(x))?))?;
            if !base.is_positive() {
                self.gamma_rejections = self.gamma_rejections.saturating_add(1);
                continue;
            }
            let base_sq = checked(base.checked_mul(base))?;
            let v = checked(base_sq.checked_mul(base))?;
            if !v.is_positive() {
                // Cube truncated to raw zero: reject (poisons ln(v)).
                self.gamma_rejections = self.gamma_rejections.saturating_add(1);
                continue;
            }
            let u = self.uniform(rng);
            let x2 = checked(x.checked_mul(x))?;
            let x4 = checked(x2.checked_mul(x2))?;
            let squeeze_rhs = checked(one.checked_sub(checked(c0331.checked_mul(x4))?))?;
            if u < squeeze_rhs {
                return accept_gamma(d, v, cache_state);
            }
            // Log acceptance: ln u < 0.5 x^2 + d (1 - v + ln v).
            let ln_u = u.ln().ok_or(DirichletSamplerError::ArithmeticOverflow)?;
            let ln_v = v.ln().ok_or(DirichletSamplerError::ArithmeticOverflow)?;
            let bracket = checked(checked(one.checked_sub(v))?.checked_add(ln_v))?;
            let rhs = checked(
                checked(half.checked_mul(x2))?.checked_add(checked(d.checked_mul(bracket))?),
            )?;
            if ln_u < rhs {
                return accept_gamma(d, v, cache_state);
            }
            self.gamma_rejections = self.gamma_rejections.saturating_add(1);
        }
    }
}

/// Finalizes an accepted Marsaglia–Tsang draw as `d * v`.
///
/// `d, v > 0` and both are bounded on the accept path (`alpha` is capped by
/// construction and large-`x` draws are rejected before reaching here), so the
/// product stays well inside `I64F64`. The multiply is nonetheless checked and
/// surfaces `ArithmeticOverflow` fail-closed rather than saturating: the
/// sampler contract forbids silent probability-mass movement, even on a
/// provably-unreachable path.
fn accept_gamma(
    d: Fx,
    v: Fx,
    cache_state: NormalCacheState,
) -> Result<GammaDraw, DirichletSamplerError> {
    let sample = checked(d.checked_mul(v))?;
    Ok(GammaDraw {
        sample_raw: sample.to_bits(),
        cache_state,
    })
}

/// One accepted `Gamma(alpha, 1)` draw with its versioned known-answer
/// metadata.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct GammaDraw {
    /// Raw Q64.64 bits of the sampled gamma value.
    pub sample_raw: i128,
    /// Polar-normal cache state observed when the accepted normal was drawn.
    pub cache_state: NormalCacheState,
}

/// Maps a checked fixed-point `None` to the typed overflow error.
fn checked(value: Option<Fx>) -> Result<Fx, DirichletSamplerError> {
    value.ok_or(DirichletSamplerError::ArithmeticOverflow)
}

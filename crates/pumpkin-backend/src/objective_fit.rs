// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Fitting objective magnitudes into the backend's `i32` domain.
//!
//! # Why this is a type and not a helper function
//!
//! The backend uses an `i32` solver domain, while objective weights accumulate
//! as `i64`. Fit the aggregate before narrowing so both exact and candidate
//! encoders can handle over-range objectives with a declared error bound.
//!
//!
//! [`ObjectiveFit`] makes that unrepresentable. [`FittedCost`] has a private
//! field and no `From`/`TryFrom`, so an [`ObjectiveFit`] is the only way to
//! obtain one, and encoders accept nothing else. A new encoding path cannot
//! compile without fitting first.
//!
//! # Why fitting is total
//!
//! Quantizing by `q` maps a cost `c` to `max(1, c / q)` (zero stays zero, so
//! "no cost" remains distinguishable from "least cost"). The aggregate is
//! therefore at most `count + total / q`, and `q` can grow without bound, so
//! the aggregate can always be driven down to `count`. Fitting can only fail
//! when `count` alone exceeds the domain -- a *cardinality* limit, not a
//! *magnitude* one. [`TermCount`] discharges that once, up front, which is why
//! [`ObjectiveFit::fit`] returns `Self` rather than a `Result`.
//!
//! Keeping those two failure modes apart matters: a magnitude overflow is
//! repairable by scaling and a cardinality overflow is not, and while they
//! shared one error variant the repairable one was read for months as a
//! backend capability gap.
//!
//! # Error bound
//!
//! Rounding costs down to multiples of `q` loses at most `q - 1` per term, so
//! the objective error is bounded by `count * (q - 1)` -- the `n * q` shape of
//! Michiels, Aarts & Korst, *Theoretical Aspects of Local Search* (2007),
//! Sec. 5.4.3, Eq. 5.5, where a quantum derived from a run-local anchor buys
//! an `(R + eps)`-approximation rather than a refusal.

#![allow(
    clippy::field_scoped_visibility_modifiers,
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "rustfmt rewrites pub(in crate) to pub(crate), while plain pub would leak private-module helpers"
)]

use thiserror::Error;

#[cfg(test)]
#[path = "objective_fit/tests.rs"]
mod tests;

/// Largest term count a fit can accept.
///
/// One below `i32::MAX` so the aggregate still has room for the objective
/// variable's own upper bound after every term has collapsed to `1`.
const MAX_TERM_COUNT: u32 = i32::MAX.unsigned_abs() - 1;

/// A cost proven to fit the backend's `i32` domain.
///
/// The field is private and there is no `From`/`TryFrom`: values come only
/// from [`ObjectiveFit::fit_cost`].
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct FittedCost(i32);

impl FittedCost {
    /// Returns the fitted magnitude.
    pub(crate) const fn get(self) -> i32 {
        self.0
    }
}

/// A term count small enough that fitting is total.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TermCount(u32);

/// The objective has more terms than the backend domain can index.
///
/// Distinct from a magnitude overflow on purpose: no quantum repairs this.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
#[error("objective term count {count} exceeds the {MAX_TERM_COUNT} the backend domain can index")]
pub(crate) struct TermCountOutOfRange {
    count: usize,
}

impl TryFrom<usize> for TermCount {
    type Error = TermCountOutOfRange;

    fn try_from(count: usize) -> Result<Self, Self::Error> {
        u32::try_from(count)
            .ok()
            .filter(|value| *value <= MAX_TERM_COUNT)
            .map(Self)
            .ok_or(TermCountOutOfRange { count })
    }
}

impl TermCount {
    /// Returns the term count.
    pub(crate) const fn get(self) -> u32 {
        self.0
    }
}

/// A whole objective fitted to the backend domain under one shared quantum.
///
/// Fitting the term set as a unit is the point: a per-site helper let the
/// aggregate bound and the individual costs be quantized inconsistently.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[must_use]
pub(crate) struct ObjectiveFit {
    quantum: i64,
    total_bound: FittedCost,
    count: TermCount,
}

impl ObjectiveFit {
    /// Fits an objective whose exact aggregate upper bound is `total_bound`.
    ///
    /// Total by construction; see the module docs.
    pub(crate) fn fit(total_bound: i64, count: TermCount) -> Self {
        let quantum = quantum_for(total_bound, count);
        let fitted = Self {
            quantum,
            // Provisional: replaced below once `fit_cost` is available.
            total_bound: FittedCost(0),
            count,
        };
        // The aggregate bound must dominate the SUM of the fitted terms, not
        // the fitted whole. `fit_cost` floors every nonzero term at 1, so a
        // partition of `total_bound` into `count` parts can fit to as much as
        // `total/q + count` -- strictly more than `total/q` whenever `q > 1`.
        //
        // Declaring the smaller value made the objective variable's domain too
        // narrow, and the encoder posts `sum(terms) == objective`. Assignments
        // near the top of the cost range were then pruned as infeasible, and a
        // problem whose every feasible assignment sits up there became
        // root-infeasible -- the backend reporting a FALSE infeasibility, which
        // is strictly worse than the refusal this type exists to remove.
        //
        // `quantum_for` already reserves exactly this headroom
        // (`i32::MAX - count`), so the sum cannot overflow `i32`.
        //
        // An exact fit needs no headroom: at `quantum == 1` `fit_cost` is the
        // identity, the `.max(1)` floor never fires, and a partition sums to
        // exactly `total`. Adding the reserve there would loosen an otherwise
        // exact bound.
        let scaled_total = fitted.fit_cost(total_bound).get();
        let aggregate = if quantum > 1 {
            scaled_total.saturating_add_unsigned(count.get())
        } else {
            scaled_total
        };
        Self {
            total_bound: FittedCost(aggregate),
            ..fitted
        }
    }

    /// Fits one cost under this objective's quantum.
    ///
    /// Zero stays zero so "no cost" keeps its meaning; every other cost keeps
    /// at least `1` so no objective dimension silently vanishes. The price is
    /// carried by [`Self::absolute_error_bound`].
    pub(crate) fn fit_cost(&self, raw: i64) -> FittedCost {
        if raw <= 0 {
            return FittedCost(0);
        }
        let scaled = if self.quantum > 1 {
            raw.div_euclid(self.quantum).max(1)
        } else {
            raw
        };
        // Saturating rather than fallible: `quantum_for` chose a quantum that
        // holds the aggregate, so an individual cost -- never larger than the
        // aggregate -- is already in range. Saturation keeps that reasoning
        // local instead of propagating a `Result` that cannot occur.
        FittedCost(i32::try_from(scaled).unwrap_or(i32::MAX))
    }

    /// Returns the fitted aggregate upper bound.
    pub(crate) const fn total_bound(&self) -> FittedCost {
        self.total_bound
    }

    /// Returns the divisor applied to every cost. `1` means exact.
    pub(crate) const fn quantum(&self) -> i64 {
        self.quantum
    }

    /// Returns whether the objective was encoded without approximation.
    pub(crate) const fn is_exact(&self) -> bool {
        self.quantum <= 1
    }

    /// Worst-case absolute objective error introduced by quantization.
    ///
    /// Michiels, Aarts & Korst (2007), Sec. 5.4.3, Eq. 5.5. Exact fits are
    /// zero.
    pub(crate) fn absolute_error_bound(&self) -> i64 {
        if self.is_exact() {
            return 0;
        }
        i64::from(self.count.get()).saturating_mul(self.quantum - 1)
    }
}

/// Smallest divisor holding `count + total_bound / q` inside the domain.
fn quantum_for(total_bound: i64, count: TermCount) -> i64 {
    // Every term can collapse to `1`, so the count itself is the floor the
    // aggregate cannot go below; the quantum only has to absorb the rest.
    let headroom = i64::from(i32::MAX) - i64::from(count.get());
    if total_bound <= headroom {
        return 1;
    }
    // `headroom` is at least 1 because `TermCount` caps at `i32::MAX - 1`.
    total_bound.div_euclid(headroom.max(1)) + 1
}

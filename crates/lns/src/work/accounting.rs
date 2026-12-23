// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Small, typed helpers for phase allowance accounting.
//!
//! The phase contract intentionally leaves allowance and used-work shapes in
//! the problem domain. This module only supplies the common failure envelope:
//! if a problem-owned componentwise subtraction cannot produce its exact
//! remaining value, both original operands are retained without converting
//! them to a scalar or a string.

use std::fmt;

/// Exact allowance and used-work values for a rejected phase accounting step.
///
/// The two operands are retained by value so a caller cannot accidentally
/// report a partially-subtracted allowance or a reconstructed, lossy error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PhaseAllowanceExceeded<Allowance, Used> {
    /// Allowance observed before the rejected phase report.
    pub allowance: Allowance,
    /// Exact used-work value that could not be accounted for.
    pub used: Used,
}

impl<Allowance, Used> fmt::Display for PhaseAllowanceExceeded<Allowance, Used>
where
    Allowance: fmt::Debug,
    Used: fmt::Debug,
{
    #[expect(
        clippy::use_debug,
        reason = "heterogeneous phase operands require Debug, not a scalar display contract"
    )]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "phase used work {:?} exceeds allowance {:?}",
            self.used, self.allowance
        )
    }
}

impl<Allowance, Used> std::error::Error for PhaseAllowanceExceeded<Allowance, Used>
where
    Allowance: fmt::Debug,
    Used: fmt::Debug,
{
}

/// Builds a remaining allowance, retaining both exact inputs on failure.
///
/// `remaining` is an `FnOnce` by design: the componentwise mapping is owned by
/// the phase and is evaluated exactly once. Callers should spell every field
/// explicitly inside it, returning `None` from the first failed checked
/// subtraction. Allowance and used-work values are immutable phase facts; the
/// mapping must not mutate them through shared interior state. No scalar work
/// surrogate or generic field introspection is introduced by this helper.
pub fn checked_phase_allowance<Allowance, Used, Remaining, RemainingBuilder>(
    allowance: &Allowance,
    used: &Used,
    remaining: RemainingBuilder,
) -> Result<Remaining, PhaseAllowanceExceeded<Allowance, Used>>
where
    Allowance: Clone,
    Used: Clone,
    RemainingBuilder: FnOnce() -> Option<Remaining>,
{
    remaining().ok_or_else(|| PhaseAllowanceExceeded {
        allowance: allowance.clone(),
        used: used.clone(),
    })
}

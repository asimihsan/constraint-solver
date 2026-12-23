// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Acceptance-policy laws for the full-width employee-scheduling adapter.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

use std::num::NonZeroUsize;

use constraint_solver_example_lns_employee_scheduling::{
    COMPARISON_BUDGET, DIVERSIFIED_HISTORY, comparison_arm,
};
use constraint_solver_lns::AcceptancePolicy;

/// Every comparison reports its denominator alongside accepted non-improving
/// decisions; a lower failure count alone is never presented as improvement.
#[test]
fn comparison_arms_retain_acceptance_denominators() {
    let history = NonZeroUsize::new(DIVERSIFIED_HISTORY).expect("nonzero");
    for seed in 0..3 {
        for policy in [
            AcceptancePolicy::greedy(),
            AcceptancePolicy::late_acceptance(history),
            AcceptancePolicy::diversified_late_acceptance(history),
        ] {
            let outcome = comparison_arm(seed, policy, COMPARISON_BUDGET);
            assert!(outcome.decided > 0, "seed {seed} must execute decisions");
            assert!(outcome.accepted_non_improving <= outcome.decided);
        }
    }
}

/// A longer deterministic run extends the same trajectory and therefore can
/// never discard the shorter run's retained best schedule.
#[test]
fn additional_budget_cannot_worsen_the_retained_best() {
    let history = NonZeroUsize::new(DIVERSIFIED_HISTORY).expect("nonzero");
    let short = comparison_arm(
        2,
        AcceptancePolicy::diversified_late_acceptance(history),
        COMPARISON_BUDGET,
    );
    let long = comparison_arm(
        2,
        AcceptancePolicy::diversified_late_acceptance(history),
        2 * COMPARISON_BUDGET,
    );
    assert!(long.score <= short.score);
}

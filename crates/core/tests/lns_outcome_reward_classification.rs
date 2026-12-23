// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exhaustive outcome and reward-class helper tests.

use constraint_solver_core::{NeighborhoodOutcomeKind, RewardClass};

#[test]
fn every_neighborhood_outcome_has_explicit_helper_classification() {
    let cases = [
        (NeighborhoodOutcomeKind::NewBest, true, false, true),
        (
            NeighborhoodOutcomeKind::AcceptedImprovement,
            true,
            false,
            true,
        ),
        (
            NeighborhoodOutcomeKind::AcceptedNonImprovement,
            true,
            false,
            false,
        ),
        (NeighborhoodOutcomeKind::Rejected, true, false, false),
        (
            NeighborhoodOutcomeKind::RejectedByMemory,
            true,
            false,
            false,
        ),
        (NeighborhoodOutcomeKind::Infeasible, false, false, false),
        (NeighborhoodOutcomeKind::Unsupported, false, true, false),
        (NeighborhoodOutcomeKind::BuildFailed, false, true, false),
        (NeighborhoodOutcomeKind::Timeout, false, true, false),
    ];

    for (outcome, produced_candidate, timeout_or_no_candidate, improves) in cases {
        assert_eq!(
            outcome.produced_repair_candidate(),
            produced_candidate,
            "{outcome:?} produced-candidate classification drifted"
        );
        assert_eq!(
            outcome.timeout_or_no_candidate(),
            timeout_or_no_candidate,
            "{outcome:?} timeout/no-candidate classification drifted"
        );
        assert_eq!(
            outcome.improves_current_score(),
            improves,
            "{outcome:?} improvement classification drifted"
        );
    }
}

#[test]
fn every_reward_class_has_explicit_acceptance_classification() {
    let cases = [
        (RewardClass::NewGlobalBest, true),
        (RewardClass::AcceptedImprovement, true),
        (RewardClass::AcceptedNonImproving, true),
        (RewardClass::Rejected, false),
        (RewardClass::RejectedByMemory, false),
        (RewardClass::Infeasible, false),
        (RewardClass::Unsupported, false),
        (RewardClass::BuildFailed, false),
        (RewardClass::Timeout, false),
        (RewardClass::SampledNotRepaired, false),
    ];

    for (reward_class, accepted) in cases {
        assert_eq!(
            reward_class.accepted(),
            accepted,
            "{reward_class:?} acceptance classification drifted"
        );
    }
}

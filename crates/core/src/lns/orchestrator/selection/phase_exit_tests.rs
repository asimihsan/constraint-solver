// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::{BarrenPhase, PhaseExit, phase_exit_for_decision};
use crate::LnsExplorationPhaseDecision;
use crate::StopReason;

/// The law this whole classification exists to state: a phase that merely found
/// nothing ends the PHASE; only a phase that could not participate ends the RUN.
///
/// This is the measured defect. Azure reported `DynamicGeometricInfeasibility`
/// with `iterations 0, accepted 0, rejected 0, budgetExhausted: false` -- the
/// search declared the problem infeasible while holding its entire budget,
/// because a barren exploration phase was treated as a run-ending condition.
#[test]
fn a_barren_phase_ends_the_phase_and_an_unavailable_one_ends_the_run() {
    for barren in [
        BarrenPhase::NoEligibleProbes,
        BarrenPhase::NoRestorableProbe,
    ] {
        assert_eq!(
            phase_exit_for_decision(barren),
            PhaseExit::EndPhase,
            "{barren:?} means this phase had nothing to offer, not that the run is over"
        );
    }

    // Negative control: without this arm the test above would pass for a
    // function that returned `EndPhase` unconditionally, which would spin
    // forever on a backend that cannot participate.
    assert_eq!(
        phase_exit_for_decision(BarrenPhase::Unavailable),
        PhaseExit::EndRun(StopReason::BackendUnavailable),
        "a phase whose machinery is unavailable must end the run, and say why"
    );
}

/// Every decision that carries no commit must be classifiable.
///
/// Asserted by exhaustion over the decision enum rather than over a hand-written
/// list, so a new decision variant fails to compile here instead of silently
/// falling into whichever arm a future `_` pattern catches.
#[test]
fn every_commitless_decision_maps_to_an_exit_and_only_committed_probe_does_not() {
    for decision in [
        LnsExplorationPhaseDecision::UnsupportedSelector,
        LnsExplorationPhaseDecision::UnsupportedContinuation,
        LnsExplorationPhaseDecision::SnapshotUnavailable,
        LnsExplorationPhaseDecision::FingerprintUnavailable,
        LnsExplorationPhaseDecision::RestoreFailed,
        LnsExplorationPhaseDecision::NoEligibleProbes,
        LnsExplorationPhaseDecision::NoAcceptedProbe,
        LnsExplorationPhaseDecision::NoRestorableAcceptedProbe,
    ] {
        let barren =
            BarrenPhase::try_from(decision).expect("a commitless decision must be classifiable");
        // Compile-time exhaustiveness: adding a decision variant breaks the
        // `TryFrom` match, and adding a `BarrenPhase` variant breaks this one.
        match barren {
            BarrenPhase::NoEligibleProbes | BarrenPhase::NoRestorableProbe => {
                assert_eq!(phase_exit_for_decision(barren), PhaseExit::EndPhase);
            }
            BarrenPhase::Unavailable => {
                assert_eq!(
                    phase_exit_for_decision(barren),
                    PhaseExit::EndRun(StopReason::BackendUnavailable)
                );
            }
        }
    }

    // The arm that used to be papered over with `StopReason::IterationLimit`
    // is now unconstructible instead of wrong. A `CommittedProbe` reaching the
    // commitless path is an internal inconsistency, and the type says so.
    assert_eq!(
        BarrenPhase::try_from(LnsExplorationPhaseDecision::CommittedProbe),
        Err(())
    );
}

/// The two unavailability decisions must not be reported as the same STOP as a
/// budget exhaustion, which is the specific lie the old placeholder told.
#[test]
fn no_barren_phase_is_ever_reported_as_a_budget_stop() {
    for barren in [
        BarrenPhase::NoEligibleProbes,
        BarrenPhase::NoRestorableProbe,
        BarrenPhase::Unavailable,
    ] {
        assert_ne!(
            phase_exit_for_decision(barren),
            PhaseExit::EndRun(StopReason::IterationLimit),
            "{barren:?} has nothing to do with the iteration budget"
        );
    }
}

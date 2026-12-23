// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Terminal classification and remaining-budget memory laws.

use super::*;

#[test]
fn every_stop_reason_maps_to_exactly_one_terminal_disposition() {
    use constraint_solver_core::TerminalDisposition;
    for (reason, expected) in [
        (StopReason::IterationLimit, TerminalDisposition::Truncated),
        (
            StopReason::CheckpointReached,
            TerminalDisposition::Truncated,
        ),
        (StopReason::CallerStopped, TerminalDisposition::Truncated),
        (
            StopReason::TargetScoreReached,
            TerminalDisposition::Terminated,
        ),
        (StopReason::NoAcceptedMove, TerminalDisposition::Terminated),
        (StopReason::BackendUnavailable, TerminalDisposition::Errored),
    ] {
        assert_eq!(reason.disposition(), expected);
        assert_eq!(
            reason.is_truncation(),
            expected == TerminalDisposition::Truncated
        );
    }
}

// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn executed_realization_pass_is_charged_and_stops_the_suffix() {
    let binding = WorkPermitBinding;
    let stop = realization_stage(&binding)
        .pass(CountedWork(3))
        .unwrap_or_else(|_| panic!("realization pass fits"));

    assert_eq!(stop.remaining.selection(), &CountedWork(7));
    assert_eq!(stop.remaining.realization(), &CountedWork(5));
    assert_eq!(
        stop.receipt.first_stop(),
        Some((PhaseKind::Realization, PhaseStopClass::ExecutedPass))
    );
    assert!(matches!(
        stop.receipt.realization().outcome(),
        PhaseWorkOutcome::Executed {
            used: CountedWork(3),
            disposition: crate::work::ExecutionDisposition::Passed,
        }
    ));
    assert!(matches!(
        stop.receipt.repair_construction().outcome(),
        PhaseWorkOutcome::Unavailable(PhaseUnavailableCause::BlockedBy(PhaseKind::Realization))
    ));
}

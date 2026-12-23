// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Sampled-child bound runtime contract.

use super::*;

#[test]
fn sampled_child_request_above_declared_capability_never_reaches_backend() {
    let action =
        LnsOperatorAction::new("op:sampled", DestroyOperatorKind::domain("destroy:sampled"));
    let mut selector = LnsOperatorSelector::round_robin("sampled-bound")
        .with_slot(OperatorSelectionSlot::new(action, SampledSelector).expect("slot"))
        .expect("portfolio");
    let backend = CountingBackend::default();
    let mut problem = MultiRepairProblem::new(0).with_fingerprints();
    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(1, 1).with_archive(LnsArchiveOptions::disabled()),
    )
    .expect("LNS run");
    assert_eq!(backend.calls.get(), 0);
    assert_eq!(problem.applied_values, Vec::<i64>::new());
    assert!(matches!(
        report.iterations[0].repair_status,
        LnsRepairStatus::Built {
            outcome: constraint_solver_core::LnsBuiltRepairStatus::InvalidBatch {
                error: RepairBatchValidationError::RequestedPoolExceedsFinalizedMaximum {
                    requested: 3,
                    finalized_maximum: 2,
                }
            },
            ..
        }
    ));
}

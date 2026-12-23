// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Browser-WASM parity for phase-root configured-action evidence.

#![cfg(target_arch = "wasm32")]

use constraint_solver_core::{
    CpSolveBudget, DestroyOperatorKind, DestroySeverity, LnsOperatorAction,
    LnsPhaseRootActionEntry, NeighborhoodSizeBucket, RepairMode, RepairPoolOptions,
};

wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test::wasm_bindgen_test]
fn browser_matches_the_native_phase_root_action_evidence() {
    let mut action =
        LnsOperatorAction::new("operator:base", DestroyOperatorKind::domain("destroy:base"));
    action.repair_operator_id = "repair:base".into();
    action.repair_config_id = "repair-config:base".into();
    action.size_bucket = Some(NeighborhoodSizeBucket::Small);
    action.destroy_severity = Some(DestroySeverity::Light);
    action.repair_mode = Some(RepairMode::Feasibility);
    action.repair_budget = Some(CpSolveBudget::assignment_limit(1));
    action.repair_pool = Some(RepairPoolOptions::one());
    let entry = LnsPhaseRootActionEntry::new(0, action.clone());
    assert_eq!(entry.canonical_ordinal, 0);
    assert_eq!(entry.action, action);
}

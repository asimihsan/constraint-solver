// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

#![expect(
    clippy::expect_used,
    clippy::redundant_pub_crate,
    reason = "shared native/browser proof fixture fails loudly and exports bounded helpers"
)]

use constraint_solver_core::{
    LNS_CONFIG_COMMON_USIZE_MAX, LnsOperatorId, LnsSearchConfig, MultiLevelAcceptancePolicyConfig,
    PreLnsOperatorScheduleEntry, ProposalRefinementScheduleEntry,
};

pub(super) fn canonical_lns_search_config_json() -> Vec<u8> {
    proof_config()
        .validate()
        .expect("proof config validates")
        .canonical_json()
}

pub(super) fn common_boundary_is_valid_and_oversized_json_is_rejected() -> bool {
    let config = proof_config();
    if config.validate().is_err() {
        return false;
    }
    let Ok(mut value) = serde_json::to_value(config) else {
        return false;
    };
    value["memory"]["repeat_window"] = serde_json::json!(LNS_CONFIG_COMMON_USIZE_MAX + 1);
    match serde_json::from_value::<LnsSearchConfig>(value) {
        Ok(decoded) => decoded.validate().is_err(),
        Err(_error) => true,
    }
}

fn proof_config() -> LnsSearchConfig {
    let mut config = LnsSearchConfig::synthetic(0x5eed, 37);
    config.checkpoint.completed_iterations = Some(11);
    let common_maximum = usize::try_from(LNS_CONFIG_COMMON_USIZE_MAX)
        .expect("all supported targets represent the common maximum");
    config.evidence.max_final_violations = LNS_CONFIG_COMMON_USIZE_MAX;
    config.memory.repeat_window = common_maximum;
    config.restart.archive.capacity = common_maximum;
    config.trajectory.acceptance = MultiLevelAcceptancePolicyConfig::Late {
        history_len: common_maximum,
    };
    config.pre_lns_operators.entries = vec![PreLnsOperatorScheduleEntry::enabled(
        LnsOperatorId::from("seed:greedy"),
        2,
        3,
    )];
    config.proposal_refiners.entries = vec![ProposalRefinementScheduleEntry::enabled(
        LnsOperatorId::from("refine:continuous"),
        3,
        5,
    )];
    config
}

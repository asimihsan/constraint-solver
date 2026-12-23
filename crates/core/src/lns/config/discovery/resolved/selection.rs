// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Per-variant operator-selection policy occurrences for the resolved matrix.

use super::support::{applicability, configured, variant_path};
use super::{Occurrence, segmented_occurrences, ucb_occurrences};
use crate::{
    DirichletTsConfig, OperatorSelectionDebugMode, OperatorSelectionPolicy,
    OperatorSelectionPolicyConfig, OperatorSelectionPolicyKind,
};

use crate::lns::config::discovery::dirichlet_ts::DirichletTsField;

/// Per-variant configuration occurrences for the active operator-selection
/// policy, tagged applicable only when that variant is the effective one.
pub(super) fn selection_policy_occurrences(
    operator_selection: &OperatorSelectionPolicy,
    debug_mode: OperatorSelectionDebugMode,
) -> Vec<Occurrence> {
    let effective_kind = operator_selection.kind(debug_mode);
    match operator_selection.policy_config() {
        OperatorSelectionPolicyConfig::Segmented(policy) => segmented_occurrences(
            policy,
            matches!(
                effective_kind,
                OperatorSelectionPolicyKind::SegmentedRoulette
            ),
        ),
        OperatorSelectionPolicyConfig::Ucb(policy) => ucb_occurrences(
            policy,
            matches!(effective_kind, OperatorSelectionPolicyKind::Ucb),
        ),
        OperatorSelectionPolicyConfig::DirichletTs(policy) => dirichlet_ts_occurrences(
            policy,
            matches!(effective_kind, OperatorSelectionPolicyKind::DirichletTs),
        ),
        OperatorSelectionPolicyConfig::None => Vec::new(),
    }
}

fn dirichlet_ts_occurrences(
    policy: &DirichletTsConfig,
    effective_dirichlet_ts: bool,
) -> Vec<Occurrence> {
    let defaults = DirichletTsConfig::robust_default();
    let owner = &["neighborhood", "operator_selection"];
    let variant = OperatorSelectionPolicyKind::DirichletTs.label();
    DirichletTsField::ALL
        .into_iter()
        .filter_map(|descriptor| {
            // Disabled optional knobs have no serialized leaf, so they produce
            // no occurrence (mirroring the serde-leaf contract).
            let value = descriptor.configured_value(policy)?;
            Some(configured(
                variant_path(owner, variant, &["config", descriptor.name()]),
                value,
                Some(descriptor.documented_default(&defaults)),
                applicability(effective_dirichlet_ts),
            ))
        })
        .collect()
}

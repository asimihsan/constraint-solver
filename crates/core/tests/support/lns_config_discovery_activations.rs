// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent exact activation-metadata contract for the discovery schema.

#![allow(
    clippy::duplicate_mod,
    clippy::expect_used,
    dead_code,
    unreachable_pub,
    reason = "path-imported test support shares fixtures that are valid by construction"
)]

use std::collections::BTreeMap;

use super::{Activation, LnsConfigPath, entry, p, threshold_level, v};

fn insert_selection_variant_activations(
    expected: &mut BTreeMap<LnsConfigPath, Activation>,
    variant: &str,
    fields: &[&str],
) {
    let selector = p(&["neighborhood", "operator_selection"]);
    for field in fields {
        expected.insert(
            v(
                &["neighborhood", "operator_selection"],
                variant,
                &["config", field],
            ),
            Activation::VariantSelected {
                path: selector.clone(),
                variant: variant.into(),
            },
        );
    }
}

pub fn expected_activations() -> BTreeMap<LnsConfigPath, Activation> {
    let mut expected = BTreeMap::new();
    insert_selection_variant_activations(
        &mut expected,
        "segmented-roulette",
        &[
            "decay_per_mille",
            "initial_weight",
            "minimum_probability_per_mille",
            "minimum_weight",
            "quality_importance_per_mille",
            "reliability_importance_per_mille",
            "segment_length",
        ],
    );
    insert_selection_variant_activations(
        &mut expected,
        "ucb",
        &[
            "coefficient_ppm",
            "cold_start_min_pulls",
            "decay_half_life_decisions",
            "epsilon_floor_per_mille",
        ],
    );
    insert_selection_variant_activations(
        &mut expected,
        "dirichlet-ts",
        &[
            "cold_start_min_pulls",
            "decay_half_life_decisions",
            "class_priors",
        ],
    );
    expected.insert(
        threshold_level(),
        Activation::OptionalPresent {
            path: p(&["neighborhood", "phase_exploration", "acceptance_thresholds"]),
        },
    );
    for (root, output) in [
        ("pre_lns_operators", "max_drafts_per_visit"),
        ("proposal_refiners", "max_outputs_per_input"),
    ] {
        let owner = p(&[root, "entries"]);
        for payload in [
            vec!["operator_id"],
            vec!["enabled"],
            vec![output],
            vec!["max_draft_attempts_per_invocation"],
            vec!["draft_attempt_reset_scope"],
            vec!["outcomes", "unsupported"],
            vec!["outcomes", "work_exhausted"],
            vec!["outcomes", "failed"],
        ] {
            expected.insert(
                entry(root, &payload),
                Activation::CollectionEntryPresent {
                    path: owner.clone(),
                },
            );
        }
    }
    let limit = p(&["termination", "limit"]);
    for (variant, maximum) in [
        ("deterministic-iterations", "max_iterations"),
        ("preview-wall-clock", "max_milliseconds"),
    ] {
        for field in ["seed", maximum] {
            expected.insert(
                v(&["termination", "limit"], variant, &[field]),
                Activation::VariantSelected {
                    path: limit.clone(),
                    variant: variant.into(),
                },
            );
        }
    }
    expected.insert(
        v(&["trajectory", "acceptance"], "Late", &["history_len"]),
        Activation::VariantSelected {
            path: p(&["trajectory", "acceptance"]),
            variant: "Late".into(),
        },
    );
    expected
}

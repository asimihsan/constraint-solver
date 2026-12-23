// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared rich LNS run fixture for observability tests.

#![allow(dead_code, reason = "some importing test crates use only one helper")]
#![expect(
    clippy::panic,
    unreachable_pub,
    reason = "shared integration-test support exposes helpers per importing test crate"
)]

use constraint_solver_core::{
    CheckerStatus, EntityId, LnsObservabilityOptions, LnsOptions, LnsReport, Neighborhood,
    NeighborhoodSelector, RegionKey, RunMetadata, RunTier, RuntimeMetrics, run_lns,
};

use crate::lns_memory_support::FOCUS;
use crate::lns_multi_repair_support::{
    BatchBackend, CandidateSpec, MultiRepairProblem, value_tabu_key,
};

/// Runs one seeded LNS iteration with a tabu and a viable candidate plus an
/// archive insertion, giving observability tests every row kind.
pub fn rich_lns_report() -> LnsReport {
    let mut problem = MultiRepairProblem::new(5)
        .with_value_tabu_keys()
        .with_fingerprints();
    let mut selector = RichSelector::default();
    let backend = BatchBackend::new(vec![(
        "rich-neighborhood",
        vec![
            CandidateSpec::new("candidate:tabu", 6, 0),
            CandidateSpec::new("candidate:viable", 0, 1),
        ],
    )]);
    run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(29, 1)
            .with_tabu_tenure(3)
            .with_initial_tabu_key(value_tabu_key(6)),
    )
    .unwrap_or_else(|error| panic!("LNS run should succeed: {error}"))
}

/// Observability options matching [`rich_lns_report`]'s candidates.
pub fn rich_lns_options() -> LnsObservabilityOptions {
    let run = RunMetadata::new(
        "lns-repair",
        "multi-repair",
        "hash:lns-rich",
        29,
        RunTier::Dev,
    );
    LnsObservabilityOptions::new(run)
        .with_candidate_checker_status(
            0,
            "candidate:tabu",
            CheckerStatus::Invalid { failure_count: 1 },
        )
        .with_candidate_checker_status(0, "candidate:viable", CheckerStatus::Valid)
        .with_runtime(RuntimeMetrics::unavailable().with_wall_time_ms(25))
}

/// Selector yielding exactly one focused neighborhood.
#[derive(Default)]
pub struct RichSelector {
    selected: bool,
}

impl NeighborhoodSelector<MultiRepairProblem> for RichSelector {
    fn selector_id(&self) -> &str {
        "rich-selector"
    }

    fn select(
        &mut self,
        _problem: &MultiRepairProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        if self.selected {
            return None;
        }
        self.selected = true;
        Some(
            Neighborhood::new("rich-neighborhood", vec![EntityId::from(FOCUS)])
                .with_selector_id(self.selector_id())
                .with_frozen_entities(vec![EntityId::from("entity:context")])
                .with_dirty_regions(vec![RegionKey::from("region:focus")])
                .with_source_label("source:rich"),
        )
    }
}

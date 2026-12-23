// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The shadow must preserve the full canonical solver report and work.

#![cfg(feature = "search-study")]
#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "fixtures are valid and the test checks one work evidence variant"
)]

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_conflict_graph_backend::{
    ConfiguredConflictGraphCandidateSelectionBackend, mac_support_study,
};
use constraint_solver_model::{
    BackendEvidence, CandidateConflict, CandidateRef, CandidateSelectionBackend as _,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionLogicalTransition,
    CandidateSelectionPoolPolicy, CandidateSelectionPoolRequest, CandidateSelectionProblem,
    CandidateSelectionRetainedContradiction, CandidateSelectionSolveRequest, CpSolveBudget,
    ValidatedCandidateModel,
};

#[path = "support/mac_support_fixture.rs"]
mod fixture;

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn shadow_preserves_the_exact_report_on_wide_restore_and_budgets() {
    let problem = fixture::wide_model();
    let capacity = NonZeroUsize::new(512).expect("whole frontier");
    let request = |budget| {
        CandidateSelectionSolveRequest::builder()
            .model(ValidatedCandidateModel::new(&problem).expect("valid fixture"))
            .budget(budget)
            .pool(CandidateSelectionPoolRequest::new(
                capacity,
                CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
            ))
            .build()
    };
    let baseline = ConfiguredConflictGraphCandidateSelectionBackend::maintaining_arc_consistency();
    let broad = NonZeroU64::new(10_000).expect("broad split half");
    let narrow = NonZeroU64::new(9).expect("narrow total or split half");
    for budget in [
        CpSolveBudget::Unbounded,
        CpSolveBudget::search_cycle_limit(narrow),
        CpSolveBudget::split_search_cycle_limit(narrow, broad),
        CpSolveBudget::split_search_cycle_limit(broad, narrow),
    ] {
        let plain = baseline
            .solve_request(request(budget))
            .into_pool_report()
            .deterministic_projection();
        let (shadow_outcome, work) = mac_support_study::solve(request(budget));
        let observed = shadow_outcome.into_pool_report().deterministic_projection();
        assert_eq!(
            observed, plain,
            "the shadow must leave the {budget:?} report unchanged"
        );
        let traversal = plain
            .evidence
            .iter()
            .find_map(|evidence| match evidence {
                BackendEvidence::CandidateSelectionSearchWork {
                    work: traversal, ..
                } => Some(traversal),
                _ => None,
            })
            .expect("MAC search work");
        assert_eq!(traversal.support_words_examined, work.full_scan_words);
        assert_eq!(
            traversal.arc_revisions,
            work.inactive_sources + work.cold_scans + work.hits + work.stale_misses
        );
        assert_eq!(work.liveness_probes, work.hits + work.stale_misses);
        assert_eq!(
            work.first_supported_word_counts.values().sum::<u64>() + work.unsupported_scans,
            work.cold_scans + work.hits + work.stale_misses
        );
        if budget == CpSolveBudget::Unbounded {
            assert!(work.hits > 0 && work.stale_misses > 0);
            assert!(work.first_supported_word_counts.contains_key(&2));
            assert!(traversal.backtracks > 0);
        }
    }
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn shadow_retains_the_same_replayable_no_support_chain() {
    #[derive(serde::Deserialize)]
    struct Fixture {
        problem: CandidateSelectionProblem,
    }
    let fixture = serde_json::from_str::<Fixture>(include_str!(
        "../../../benchmarks/candidate-selection/mac-campaign/mac-lifted-five-cycle-small.json"
    ))
    .expect("synthetic lifted-cycle fixture");
    let request = || {
        CandidateSelectionSolveRequest::builder()
            .model(ValidatedCandidateModel::new(&fixture.problem).expect("valid lifted fixture"))
            .budget(CpSolveBudget::Unbounded)
            .pool(CandidateSelectionPoolRequest::new(
                NonZeroUsize::MIN,
                CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
            ))
            .build()
    };
    let backend = ConfiguredConflictGraphCandidateSelectionBackend::maintaining_arc_consistency();
    let plain = backend
        .solve_request(request())
        .into_pool_report()
        .deterministic_projection();
    let (outcome, _) = mac_support_study::solve(request());
    let observed = outcome.into_pool_report().deterministic_projection();
    assert_eq!(observed, plain);
    let witness = observed
        .evidence
        .iter()
        .filter_map(BackendEvidence::candidate_selection_retained_contradiction)
        .find_map(|retained| match retained {
            CandidateSelectionRetainedContradiction::Replayable { chain, .. } => {
                Some(chain.as_ref())
            }
            CandidateSelectionRetainedContradiction::Absent(_) => None,
        })
        .expect("lifted contradiction retains a chain");
    assert!(witness.transitions().any(|transition| matches!(
        transition,
        CandidateSelectionLogicalTransition::NoSupportElimination { .. }
    )));
    request()
        .replay_contradiction(witness)
        .expect("shadow chain replays");
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn root_revisions_keep_disjoint_source_value_supports_in_distinct_slots() {
    let item = |name, values: &[&str]| {
        CandidateSelectionItem::new(
            name,
            values
                .iter()
                .copied()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        )
    };
    let mut problem = CandidateSelectionProblem::new("disjoint-source-supports")
        .with_item(item("a", &["a0", "a1"]))
        .with_item(item("b", &["b0", "b1", "b2", "b3"]));
    // Both domains stay open at the root: a0 can use b0/b1 and a1 can
    // use b2/b3. With an item-pair slot, a0's live witness is a false hit for a1.
    for (source, target) in [("a0", "b2"), ("a0", "b3"), ("a1", "b0"), ("a1", "b1")] {
        problem = problem.with_conflict(CandidateConflict::new(
            CandidateRef::new("a", source),
            CandidateRef::new("b", target),
        ));
    }
    let root_arcs = NonZeroU64::new(6).expect("two forward and four reverse arcs");
    let request = CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(&problem).expect("valid disjoint support fixture"))
        .budget(CpSolveBudget::search_cycle_limit(root_arcs))
        .pool(CandidateSelectionPoolRequest::new(
            NonZeroUsize::new(8).expect("campaign pool"),
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build();
    let (outcome, shadow) = mac_support_study::solve(request);
    let report = outcome.into_pool_report().deterministic_projection();
    let traversal = report
        .evidence
        .iter()
        .find_map(|evidence| match evidence {
            BackendEvidence::CandidateSelectionSearchWork { work, .. } => Some(work),
            _ => None,
        })
        .expect("MAC search work");
    assert_eq!(traversal.branching_cycles, 0);
    assert_eq!(traversal.arc_revisions, root_arcs.get());
    assert_eq!(shadow.inactive_sources, 0);
    assert_eq!(shadow.slots, root_arcs.get());
    assert_eq!(
        shadow.cold_scans,
        root_arcs.get(),
        "each source-value arc must start cold"
    );
    assert_eq!(shadow.hits + shadow.stale_misses, 0);
    assert_eq!(
        shadow.first_supported_word_counts,
        [(0, root_arcs.get())].into()
    );
}

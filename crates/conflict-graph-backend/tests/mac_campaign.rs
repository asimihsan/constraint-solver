// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Campaign replay models and cross-platform late-contradiction controls.

#![allow(
    clippy::expect_used,
    clippy::wildcard_enum_match_arm,
    reason = "known-answer test setup and focused evidence extraction"
)]

#[cfg(not(target_arch = "wasm32"))]
#[path = "support/mac_campaign.rs"]
mod fixture_generator;
#[path = "support/mod.rs"]
#[expect(
    dead_code,
    reason = "this campaign uses the shared pool and request helpers"
)]
mod request_support;

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_conflict_graph_backend::{
    ConflictGraphCandidateSelectionBackend, InferencePolicy,
};
use constraint_solver_model::{
    BackendEvidence, CandidateRef, CandidateSelectionLogicalTransition,
    CandidateSelectionPoolReport, CandidateSelectionProblem,
    CandidateSelectionRetainedContradiction, CandidateSelectionSearchTermination,
    CandidateSelectionSearchWork, CandidateSelectionSolution, CandidateSelectionStatus,
    CandidateSelectionTerminationDisposition, CpSolveBudget, EntityId, ExhaustedSearchCycleLimit,
};

const LIFTED_SMALL: &str = include_str!(
    "../../../benchmarks/candidate-selection/mac-campaign/mac-lifted-five-cycle-small.json"
);

fn problem_of_fixture(contents: &str) -> CandidateSelectionProblem {
    #[derive(serde::Deserialize)]
    struct Fixture {
        problem: CandidateSelectionProblem,
    }
    serde_json::from_str::<Fixture>(contents)
        .expect("archived replay problem")
        .problem
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn archived_inputs_are_the_exact_generator_instances() {
    let generated = fixture_generator::mac_campaign_models();
    for problem in generated {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../benchmarks/candidate-selection/mac-campaign")
            .join(format!("{}.json", problem.name));
        let contents = std::fs::read_to_string(fixture).expect("archived replay");
        assert_eq!(problem_of_fixture(&contents), problem);
    }
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn lifted_cycle_has_portable_stops_restoration_and_replayed_no_support() {
    let problem = problem_of_fixture(LIFTED_SMALL);
    let unrestricted = NonZeroU64::new(1_000).expect("split control bound");
    let one = NonZeroU64::MIN;
    let capacity = NonZeroUsize::new(8).expect("campaign pool capacity");

    for policy in [
        InferencePolicy::SingletonClosure,
        InferencePolicy::MaintainingArcConsistency,
    ] {
        let backend = ConflictGraphCandidateSelectionBackend::with_inference(policy);
        let report =
            request_support::solve_pool(&backend, &problem, CpSolveBudget::Unbounded, capacity);
        assert_eq!(
            report.deterministic_projection().status,
            CandidateSelectionStatus::Infeasible
        );
        assert_eq!(
            report.deterministic_projection().solutions,
            Vec::<CandidateSelectionSolution>::new()
        );
        let work = checked_work(
            &report,
            CpSolveBudget::Unbounded,
            CandidateSelectionSearchTermination::FrontierExhausted,
        );
        assert!(work.candidate_trials > 0, "root remains arc-consistent");
        assert_eq!(
            work.backtracks, work.candidate_trials,
            "every opened branch is restored"
        );
        assert_eq!(work.completed_assignments, 0);

        let cycle_pin = match policy {
            InferencePolicy::SingletonClosure => (60, 60, 0, 0),
            InferencePolicy::MaintainingArcConsistency => {
                check_replayed_witness(&report, &problem, capacity);
                (4, 168, 160, 108)
            }
        };
        assert_eq!(work_pin(work), cycle_pin);

        let cases = [
            (
                CpSolveBudget::search_cycle_limit(one),
                ExhaustedSearchCycleLimit::Total(one),
                [(1, 0, 0, 0), (0, 1, 1, 1)],
            ),
            (
                CpSolveBudget::split_search_cycle_limit(one, unrestricted),
                ExhaustedSearchCycleLimit::Branching(one),
                [(1, 1, 0, 0), (1, 71, 69, 57)],
            ),
            (
                CpSolveBudget::split_search_cycle_limit(unrestricted, one),
                ExhaustedSearchCycleLimit::Propagation(one),
                [(2, 1, 0, 0), (0, 1, 1, 1)],
            ),
        ];
        for (budget, exhausted, [baseline_pin, mac_pin]) in cases {
            let bounded = request_support::solve_pool(&backend, &problem, budget, capacity);
            assert_eq!(
                bounded.deterministic_projection().status,
                CandidateSelectionStatus::Unknown
            );
            assert_eq!(
                bounded.deterministic_projection().solutions,
                Vec::<CandidateSelectionSolution>::new()
            );
            let bounded_work = checked_work(
                &bounded,
                budget,
                CandidateSelectionSearchTermination::SearchCycleBudgetExhausted { exhausted },
            );
            assert_eq!(
                work_pin(bounded_work),
                match policy {
                    InferencePolicy::SingletonClosure => baseline_pin,
                    InferencePolicy::MaintainingArcConsistency => mac_pin,
                },
            );
            let charged = match exhausted {
                ExhaustedSearchCycleLimit::Total(_) => {
                    bounded_work.branching_cycles + bounded_work.propagation_cycles
                }
                ExhaustedSearchCycleLimit::Branching(_) => bounded_work.branching_cycles,
                ExhaustedSearchCycleLimit::Propagation(_) => bounded_work.propagation_cycles,
            };
            assert_eq!(charged, exhausted.limit().get(), "{policy:?}, {budget:?}");
            assert_eq!(
                bounded_work.backtracks, bounded_work.candidate_trials,
                "{policy:?}, {budget:?}"
            );
            assert_eq!(bounded_work.completed_assignments, 0);
        }
    }
}

fn work_pin(work: &CandidateSelectionSearchWork) -> (u64, u64, u64, u64) {
    (
        work.branching_cycles,
        work.propagation_cycles,
        work.arc_revisions,
        work.support_words_examined,
    )
}

fn check_replayed_witness(
    report: &CandidateSelectionPoolReport,
    problem: &CandidateSelectionProblem,
    capacity: NonZeroUsize,
) {
    let witness = report
        .evidence()
        .iter()
        .filter_map(BackendEvidence::candidate_selection_retained_contradiction)
        .find_map(|retained| match retained {
            CandidateSelectionRetainedContradiction::Replayable { chain, .. } => {
                Some(chain.as_ref())
            }
            CandidateSelectionRetainedContradiction::Absent(_) => None,
        })
        .expect("MAC must retain a replayable contradiction");
    assert_eq!(
        witness.contradicted_item(),
        &EntityId::new("v2"),
        "contradicted item"
    );
    assert_eq!(
        witness.transitions().next(),
        Some(&CandidateSelectionLogicalTransition::Decision {
            selected: CandidateRef::new("v0", "c0:0"),
        }),
        "first explored raw branch",
    );
    assert_eq!(
        witness.transitions().find(|transition| matches!(
            transition,
            CandidateSelectionLogicalTransition::NoSupportElimination { .. }
        )),
        Some(&CandidateSelectionLogicalTransition::NoSupportElimination {
            removed: CandidateRef::new("v2", "c1:0"),
            support_item: EntityId::new("v1"),
        }),
        "first typed no-support elimination",
    );
    let wire = serde_json::to_vec(witness).expect("portable typed witness");
    let restored = serde_json::from_slice(&wire).expect("decode portable typed witness");
    assert_eq!(witness, &restored, "wire round trip preserves the chain");
    request_support::request(problem, CpSolveBudget::Unbounded, capacity)
        .replay_contradiction(&restored)
        .expect("no-support operands independently replay on this request");
}

fn checked_work(
    report: &CandidateSelectionPoolReport,
    budget: CpSolveBudget,
    expected: CandidateSelectionSearchTermination,
) -> &CandidateSelectionSearchWork {
    assert!(
        report
            .evidence()
            .contains(&BackendEvidence::SolveBudgetScope {
                scope: budget.scope(),
            }),
        "reported scope matches the accepted budget",
    );
    assert!(
        report.evidence().iter().any(|item| match item {
            BackendEvidence::CandidateSelectionSearchTermination { disposition, .. } => {
                disposition == &CandidateSelectionTerminationDisposition::Terminated(expected)
            }
            _ => false,
        }),
        "expected {expected:?} in {:?}",
        report.evidence()
    );
    report
        .evidence()
        .iter()
        .find_map(|item| match item {
            BackendEvidence::CandidateSelectionSearchWork { work, .. } => Some(work),
            _ => None,
        })
        .expect("work evidence")
}

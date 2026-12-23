// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(missing_docs, reason = "integration test module has no public API")]
#![expect(
    clippy::expect_used,
    reason = "generated laws require valid small models and non-zero products"
)]
#![cfg(not(target_arch = "wasm32"))]

use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroUsize,
};

use constraint_solver_conflict_graph_backend::{
    ConfiguredConflictGraphCandidateSelectionBackend, ConflictGraphCandidateSelectionBackend,
    InferencePolicy,
};
use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionBackend, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionPoolReport, CandidateSelectionProblem,
    CandidateSelectionReport, CandidateSelectionStatus, CpSolveBudget,
    SmallCandidateSelectionBackend, ValidatedCandidateModel,
};
use proptest::prelude::*;

fn problem(bits: &[bool], item_count: usize) -> CandidateSelectionProblem {
    let mut problem =
        CandidateSelectionProblem::new("mac-law").with_items((0..item_count).map(|item| {
            CandidateSelectionItem::new(
                format!("i{item}"),
                ["c0", "c1"]
                    .into_iter()
                    .map(CandidateSelectionCandidate::new)
                    .collect(),
            )
        }));
    let mut bit = 0;
    for left in 0..item_count {
        for right in (left + 1)..item_count {
            for left_candidate in 0_usize..2_usize {
                for right_candidate in 0_usize..2_usize {
                    if bits.get(bit).copied().unwrap_or(false) {
                        problem = problem.with_conflict(CandidateConflict::new(
                            CandidateRef::new(format!("i{left}"), format!("c{left_candidate}")),
                            CandidateRef::new(format!("i{right}"), format!("c{right_candidate}")),
                        ));
                    }
                    bit += 1;
                }
            }
        }
    }
    problem
}

fn solve_pool<B: CandidateSelectionBackend>(
    backend: &B,
    problem: &CandidateSelectionProblem,
    requested: NonZeroUsize,
) -> CandidateSelectionPoolReport {
    backend
        .solve_request(
            constraint_solver_model::CandidateSelectionSolveRequest::builder()
                .model(ValidatedCandidateModel::new(problem).expect("valid model"))
                .budget(CpSolveBudget::Unbounded)
                .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
                    requested,
                    constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
                ))
                .build(),
        )
        .into_pool_report()
}

fn solve<B: CandidateSelectionBackend>(
    backend: &B,
    problem: &CandidateSelectionProblem,
) -> CandidateSelectionReport {
    backend
        .solve_request(
            constraint_solver_model::CandidateSelectionSolveRequest::builder()
                .model(ValidatedCandidateModel::new(problem).expect("valid model"))
                .budget(CpSolveBudget::Unbounded)
                .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
                    NonZeroUsize::MIN,
                    constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
                ))
                .build(),
        )
        .into_report()
}

fn contradiction(
    report: &CandidateSelectionPoolReport,
) -> Option<constraint_solver_model::CandidateSelectionContradiction> {
    report.evidence().iter().find_map(|evidence| {
        let retained = evidence.candidate_selection_retained_contradiction()?;
        match retained {
            constraint_solver_model::CandidateSelectionRetainedContradiction::Replayable {
                chain: witness,
                ..
            } => Some(witness.as_ref().clone()),
            constraint_solver_model::CandidateSelectionRetainedContradiction::Absent(_) => None,
        }
    })
}

fn replay(
    problem: &CandidateSelectionProblem,
    witness: &constraint_solver_model::CandidateSelectionContradiction,
) -> Result<(), String> {
    let model = ValidatedCandidateModel::new(problem).map_err(|error| format!("{error:?}"))?;
    constraint_solver_model::CandidateSelectionSolveRequest::builder()
        .model(model)
        .budget(CpSolveBudget::Unbounded)
        .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
            NonZeroUsize::MIN,
            constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build()
        .replay_contradiction(witness)
        .map_err(|error| format!("{error:?}"))
}

fn fully_permuted(problem: &CandidateSelectionProblem) -> CandidateSelectionProblem {
    CandidateSelectionProblem::new(problem.name.clone())
        .with_items(problem.items.iter().rev().cloned().map(|mut item| {
            item.candidates.reverse();
            item
        }))
        .with_conflicts(
            problem.conflicts.iter().rev().map(|conflict| {
                CandidateConflict::new(conflict.right.clone(), conflict.left.clone())
            }),
        )
}

fn independently_replay_supports(
    problem: &CandidateSelectionProblem,
    witness: &constraint_solver_model::CandidateSelectionContradiction,
) -> Result<(), String> {
    let mut active = problem
        .items
        .iter()
        .flat_map(|item| {
            item.candidates
                .iter()
                .map(|candidate| CandidateRef::new(item.id.clone(), candidate.id.clone()))
        })
        .collect::<BTreeSet<_>>();
    for conflict in &problem.conflicts {
        if conflict.left == conflict.right {
            active.remove(&conflict.left);
        }
    }
    let mut decisions = BTreeMap::new();
    for transition in witness.transitions() {
        match transition {
            constraint_solver_model::CandidateSelectionLogicalTransition::Decision {
                selected,
            } => {
                if !active.contains(selected) {
                    return Err(format!("decision selected removed candidate {selected:?}"));
                }
                if decisions.insert(selected.item.clone(), selected.clone()).is_some() {
                    return Err(format!("item {} was decided twice", selected.item));
                }
            }
            constraint_solver_model::CandidateSelectionLogicalTransition::ExactOneElimination {
                selected,
                removed,
            } => {
                if selected.item != removed.item
                    || decisions
                        .get(&selected.item)
                        .is_none_or(|value| value != selected)
                    || !active.remove(removed)
                {
                    return Err(format!("invalid exact-one removal {removed:?}"));
                }
            }
            constraint_solver_model::CandidateSelectionLogicalTransition::PairConflictElimination {
                selected,
                removed,
            } => {
                let declared = problem.conflicts.iter().any(|conflict| {
                    (conflict.left == *selected && conflict.right == *removed)
                        || (conflict.left == *removed && conflict.right == *selected)
                });
                if !active.contains(selected) || !declared || !active.remove(removed) {
                    return Err(format!("invalid pair removal {removed:?}"));
                }
            }
            constraint_solver_model::CandidateSelectionLogicalTransition::NoSupportElimination {
                removed,
                support_item,
            } => {
                let has_support = active.iter().any(|support| {
                    support.item == *support_item
                        && !problem.conflicts.iter().any(|conflict| {
                            (conflict.left == *removed && conflict.right == *support)
                                || (conflict.left == *support && conflict.right == *removed)
                        })
                });
                if !active.contains(removed) || has_support || !active.remove(removed) {
                    return Err(format!("candidate {removed:?} retained invalid support"));
                }
            }
        }
    }
    if active
        .iter()
        .any(|candidate| candidate.item == *witness.contradicted_item())
    {
        return Err(format!(
            "contradicted item {} still has an active candidate",
            witness.contradicted_item()
        ));
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn maintaining_arc_consistency_matches_small_and_is_permutation_stable(
        bits in prop::collection::vec(any::<bool>(), 0..25),
        item_count in 1_usize..=4_usize,
    ) {
        let problem = problem(&bits, item_count);
        let requested = NonZeroUsize::new(1_usize << item_count).expect("nonzero product");
        let mac = ConflictGraphCandidateSelectionBackend::with_inference(
            InferencePolicy::MaintainingArcConsistency,
        );
        let small = SmallCandidateSelectionBackend;
        let mac_report = solve_pool(&mac, &problem, requested);
        let small_report = solve_pool(&small, &problem, requested);
        prop_assert_eq!(mac_report.status(), small_report.status());
        prop_assert_eq!(mac_report.pool_status(), small_report.pool_status());
        prop_assert_eq!(mac_report.solutions(), small_report.solutions());
        if let Some(witness) = contradiction(&mac_report) {
            prop_assert!(
                replay(&problem, &witness).is_ok(),
                "every retained MAC contradiction must replay against its inventory"
            );
            prop_assert!(
                independently_replay_supports(&problem, &witness).is_ok(),
                "an independent domain oracle must justify every retained elimination"
            );
        }

        let permuted = fully_permuted(&problem);
        let permuted_report = solve_pool(&mac, &permuted, requested);
        prop_assert_eq!(mac_report.status(), permuted_report.status());
        prop_assert_eq!(mac_report.pool_status(), permuted_report.pool_status());
        prop_assert_eq!(mac_report.solutions(), permuted_report.solutions());

        let portable = serde_json::to_string(&mac_report)
            .expect("generated MAC report serializes");
        let restored: CandidateSelectionPoolReport =
            serde_json::from_str(&portable).expect("generated MAC report deserializes");
        prop_assert_eq!(restored, mac_report);
    }
}

#[test]
fn australia_map_coloring_has_a_readable_mac_solution() {
    let mut problem = CandidateSelectionProblem::new("australia-map-coloring");
    for region in ["wa", "nt", "sa", "q", "nsw", "v", "t"] {
        problem = problem.with_item(CandidateSelectionItem::new(
            region,
            ["red", "green", "blue"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ));
    }
    for (left, right) in [
        ("wa", "nt"),
        ("wa", "sa"),
        ("nt", "sa"),
        ("nt", "q"),
        ("sa", "q"),
        ("sa", "nsw"),
        ("sa", "v"),
        ("q", "nsw"),
        ("nsw", "v"),
    ] {
        for color in ["red", "green", "blue"] {
            problem = problem.with_conflict(CandidateConflict::new(
                CandidateRef::new(left, color),
                CandidateRef::new(right, color),
            ));
        }
    }
    let mac = ConflictGraphCandidateSelectionBackend::with_inference(
        InferencePolicy::MaintainingArcConsistency,
    );
    let report = solve(&mac, &problem);
    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert!(
        report.assignment().is_some(),
        "MAC must produce a map coloring"
    );
}

#[test]
fn compatibility_version_matrix_matches_the_small_reference() {
    let parser = CandidateSelectionItem::new(
        "parser",
        ["v1-json", "v2-json"]
            .into_iter()
            .map(CandidateSelectionCandidate::new)
            .collect(),
    );
    let renderer = CandidateSelectionItem::new(
        "renderer",
        ["v1-svg", "v2-svg"]
            .into_iter()
            .map(CandidateSelectionCandidate::new)
            .collect(),
    );
    let problem = CandidateSelectionProblem::new("compatibility-version-matrix")
        .with_item(parser)
        .with_item(renderer)
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("parser", "v1-json"),
            CandidateRef::new("renderer", "v2-svg"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("parser", "v2-json"),
            CandidateRef::new("renderer", "v1-svg"),
        ));
    let requested = NonZeroUsize::new(4).expect("four solutions");
    let mac = ConfiguredConflictGraphCandidateSelectionBackend::maintaining_arc_consistency();
    let mac_report = solve_pool(&mac, &problem, requested);
    let small_report = solve_pool(&SmallCandidateSelectionBackend, &problem, requested);
    assert_eq!(mac_report.status(), small_report.status());
    assert_eq!(mac_report.solutions(), small_report.solutions());
    assert_eq!(mac_report.solutions().len(), 2);
}

#[test]
fn maintaining_arc_consistency_report_has_native_portable_parity() {
    let problem = problem(&[true, false, true, false], 2);
    let backend = ConfiguredConflictGraphCandidateSelectionBackend::maintaining_arc_consistency();
    let report = solve_pool(
        &backend,
        &problem,
        NonZeroUsize::new(4).expect("four solutions"),
    );
    let portable = serde_json::to_string(&report).expect("MAC report serializes");
    let restored: CandidateSelectionPoolReport =
        serde_json::from_str(&portable).expect("MAC report deserializes");
    assert_eq!(restored, report);
}

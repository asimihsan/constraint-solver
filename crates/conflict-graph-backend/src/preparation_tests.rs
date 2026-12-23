// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_model::candidate_selection::backend_index::{
    CandidateSelectionIndex, ItemKey,
};
use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem, CandidateSelectionSolveRequest, CpSolveBudget,
    ValidatedCandidateModel,
};

use super::{PrepareInvariant, PrepareOutcome, PreparedConflictGraph};

#[test]
fn sparse_adjacency_stores_only_actual_neighbor_entries() {
    let mut problem = CandidateSelectionProblem::new("sparse");
    for item in 0_usize..20_usize {
        problem = problem.with_item(CandidateSelectionItem::new(
            format!("i{item}"),
            vec![
                CandidateSelectionCandidate::new("c0"),
                CandidateSelectionCandidate::new("c1"),
            ],
        ));
    }
    problem = problem.with_conflict(CandidateConflict::new(
        CandidateRef::new("i0", "c0"),
        CandidateRef::new("i19", "c1"),
    ));
    let index = CandidateSelectionIndex::new(&problem).expect("index");
    let PrepareOutcome::Ready(graph) = PreparedConflictGraph::prepare(index).expect("prepare")
    else {
        panic!("sparse graph should be feasible")
    };
    assert_eq!(graph.normalized_neighbor_entry_count(), 2);
    let left = graph.index().item_key_by_str("i0").expect("left key");
    let right = graph.index().item_key_by_str("i19").expect("right key");
    assert_eq!(graph.item_neighbors(left), &[right]);
    assert_eq!(graph.incoming_arcs(right).len(), 1);
}

#[test]
fn prepared_graph_owns_index_after_source_index_is_dropped() {
    fn prepare_owned() -> PreparedConflictGraph {
        let problem = CandidateSelectionProblem::new("owned").with_item(
            constraint_solver_model::CandidateSelectionItem::new(
                "item",
                vec![CandidateSelectionCandidate::new("candidate")],
            ),
        );
        let index = CandidateSelectionIndex::new(&problem).expect("index");
        let PrepareOutcome::Ready(graph) = PreparedConflictGraph::prepare(index).expect("prepare")
        else {
            panic!("one candidate should be feasible")
        };
        graph
    }

    let graph = prepare_owned();
    assert_eq!(graph.index().problem().name, "owned");
    assert_eq!(graph.domains().len(), 1);
}

#[test]
fn solve_request_is_consumed_into_the_owned_prepared_graph() {
    let problem =
        CandidateSelectionProblem::new("consuming-request").with_item(CandidateSelectionItem::new(
            "item",
            vec![
                CandidateSelectionCandidate::new("first"),
                CandidateSelectionCandidate::new("second"),
            ],
        ));
    let request = CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(&problem).expect("valid model"))
        .budget(CpSolveBudget::Unbounded)
        .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
            std::num::NonZeroUsize::MIN,
            constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build();
    let model = request.into_model();
    let index = model.into_index();
    let PrepareOutcome::Ready(graph) = PreparedConflictGraph::prepare(index).expect("prepare")
    else {
        panic!("consuming fixture should be feasible")
    };
    assert_eq!(graph.index().problem().name, "consuming-request");
}

#[test]
fn multiword_neighbor_masks_preserve_high_bits_and_conflict_order() {
    fn prepared(reverse: bool) -> Vec<u64> {
        let candidates = (0_usize..65_usize)
            .map(|ordinal| CandidateSelectionCandidate::new(format!("c{ordinal}")))
            .collect();
        let mut problem = CandidateSelectionProblem::new("multiword").with_item(
            CandidateSelectionItem::new("left", vec![CandidateSelectionCandidate::new("l")]),
        );
        problem = problem.with_item(CandidateSelectionItem::new("right", candidates));
        let conflicts = [
            CandidateConflict::new(
                CandidateRef::new("left", "l"),
                CandidateRef::new("right", "c0"),
            ),
            CandidateConflict::new(
                CandidateRef::new("left", "l"),
                CandidateRef::new("right", "c64"),
            ),
        ];
        if reverse {
            problem = problem
                .with_conflict(conflicts[1].clone())
                .with_conflict(conflicts[0].clone());
        } else {
            problem = problem
                .with_conflict(conflicts[0].clone())
                .with_conflict(conflicts[1].clone());
        }
        let index = CandidateSelectionIndex::new(&problem).expect("index");
        let PrepareOutcome::Ready(graph) = PreparedConflictGraph::prepare(index).expect("prepare")
        else {
            panic!("graph should be feasible")
        };
        let left = graph.index().item_key_at(0).expect("left");
        let right = graph.index().item_key_at(1).expect("right");
        graph.conflict_mask(left, 0, right).expect("neighbor mask")
    }

    let forward = prepared(false);
    let reverse = prepared(true);
    assert_eq!(forward, reverse);
    assert_eq!(forward.len(), 2, "65 candidates require two retained words");
    assert_eq!(forward[0] & 1, 1, "low conflict bit retained");
    assert_eq!(forward[1] & 1, 1, "high conflict bit retained");
}

#[test]
fn invariant_causes_are_closed_and_typed() {
    let causes = [
        PrepareInvariant::MissingItem { item: 0 },
        PrepareInvariant::CandidateOrdinal {
            item: 0,
            ordinal: 0,
        },
        PrepareInvariant::SharedItemKey { left: 0, right: 0 },
        PrepareInvariant::MissingSingleton { item: 0 },
    ];
    assert_eq!(causes.len(), 4);
    let problem = CandidateSelectionProblem::new("fault-item").with_item(
        CandidateSelectionItem::new("i", vec![CandidateSelectionCandidate::new("c")]),
    );
    let index = CandidateSelectionIndex::new(&problem).expect("index");
    let item = index.item_key_at(0).expect("item");
    let mut masks = vec![Vec::new()];
    assert!(matches!(
        super::add_neighbor(&mut masks, 4, 0, item, vec![1]),
        Err(PrepareInvariant::MissingItem { .. })
    ));
    assert!(matches!(
        super::add_neighbor(&mut masks, 0, 4, item, vec![1]),
        Err(PrepareInvariant::CandidateOrdinal { .. })
    ));
}

#[test]
fn every_injected_preparation_invariant_maps_to_unknown() {
    let problem = CandidateSelectionProblem::new("fault").with_item(CandidateSelectionItem::new(
        "i",
        vec![CandidateSelectionCandidate::new("c")],
    ));
    let index = CandidateSelectionIndex::new(&problem).expect("index");
    let context = crate::report::ReportContext::builder()
        .index(&index)
        .budget(CpSolveBudget::Unbounded)
        .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
            std::num::NonZeroUsize::MIN,
            constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build();
    for cause in [
        PrepareInvariant::MissingItem { item: 0 },
        PrepareInvariant::CandidateOrdinal {
            item: 0,
            ordinal: 0,
        },
        PrepareInvariant::SharedItemKey { left: 0, right: 0 },
        PrepareInvariant::MissingSingleton { item: 0 },
    ] {
        let report = crate::report::preparation_failure(&context, cause).into_report();
        assert!(matches!(
            report.status(),
            constraint_solver_model::CandidateSelectionStatus::Unknown
        ));
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the test deliberately enumerates every independent input permutation"
)]
fn directed_arcs_and_incoming_order_are_invariant_under_full_input_permutations() {
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "the helper enumerates four independent permutation dimensions"
    )]
    fn prepared(
        reverse_items: bool,
        reverse_candidates: bool,
        reverse_conflicts: bool,
        reverse_endpoints: bool,
    ) -> PreparedConflictGraph {
        let left_candidates = if reverse_candidates {
            vec![
                CandidateSelectionCandidate::new("l1"),
                CandidateSelectionCandidate::new("l0"),
            ]
        } else {
            vec![
                CandidateSelectionCandidate::new("l0"),
                CandidateSelectionCandidate::new("l1"),
            ]
        };
        let right_candidates = if reverse_candidates {
            vec![
                CandidateSelectionCandidate::new("r1"),
                CandidateSelectionCandidate::new("r0"),
            ]
        } else {
            vec![
                CandidateSelectionCandidate::new("r0"),
                CandidateSelectionCandidate::new("r1"),
            ]
        };
        let left = CandidateSelectionItem::new("left", left_candidates);
        let right = CandidateSelectionItem::new("right", right_candidates);
        let mut problem = CandidateSelectionProblem::new("permutations");
        if reverse_items {
            problem = problem.with_item(right).with_item(left);
        } else {
            problem = problem.with_item(left).with_item(right);
        }
        let conflicts = [("l0", "r0"), ("l1", "r1")];
        let mut indexed_conflicts = conflicts
            .into_iter()
            .map(|(left_candidate, right_candidate)| {
                let (source, target) = if reverse_endpoints {
                    (
                        CandidateRef::new("right", right_candidate),
                        CandidateRef::new("left", left_candidate),
                    )
                } else {
                    (
                        CandidateRef::new("left", left_candidate),
                        CandidateRef::new("right", right_candidate),
                    )
                };
                CandidateConflict::new(source, target)
            })
            .collect::<Vec<_>>();
        if reverse_conflicts {
            indexed_conflicts.reverse();
        }
        for conflict in indexed_conflicts {
            problem = problem.with_conflict(conflict);
        }
        let index = CandidateSelectionIndex::new(&problem).expect("permuted index");
        let PrepareOutcome::Ready(graph) = PreparedConflictGraph::prepare(index).expect("prepare")
        else {
            panic!("permuted graph should be feasible")
        };
        graph
    }

    fn forbidden_ids(graph: &PreparedConflictGraph, target: ItemKey, words: &[u64]) -> Vec<String> {
        let bits_per_word = usize::try_from(u64::BITS).expect("u64 bit width fits usize");
        words
            .iter()
            .enumerate()
            .flat_map(|(word_index, word)| {
                (0..bits_per_word).filter_map(move |bit| {
                    if word & (1_u64 << bit) == 0 {
                        return None;
                    }
                    graph
                        .index()
                        .candidate_key_at(target, word_index * bits_per_word + bit)
                        .map(|candidate| graph.index().candidate_id(candidate).to_string())
                })
            })
            .collect()
    }

    fn arc_facts(graph: &PreparedConflictGraph) -> Vec<(String, String, String, Vec<String>)> {
        graph
            .arcs()
            .iter()
            .map(|arc| {
                (
                    graph.index().item_id(arc.source).to_string(),
                    graph
                        .index()
                        .candidate_key_at(arc.source, arc.source_ordinal)
                        .map(|candidate| graph.index().candidate_id(candidate).to_string())
                        .expect("arc source candidate"),
                    graph.index().item_id(arc.target).to_string(),
                    forbidden_ids(graph, arc.target, &arc.forbidden),
                )
            })
            .collect()
    }

    type IncomingFact = (String, String, Vec<String>);

    fn incoming_facts(graph: &PreparedConflictGraph) -> Vec<Vec<IncomingFact>> {
        graph
            .index()
            .canonical_item_keys()
            .map(|item| {
                graph
                    .incoming_arcs(item)
                    .iter()
                    .map(|arc_index| {
                        let arc = &graph.arcs()[*arc_index];
                        (
                            graph.index().item_id(arc.source).to_string(),
                            graph.index().item_id(arc.target).to_string(),
                            forbidden_ids(graph, arc.target, &arc.forbidden),
                        )
                    })
                    .collect()
            })
            .collect()
    }

    let reference = prepared(false, false, false, false);
    for reverse_items in [false, true] {
        for reverse_candidates in [false, true] {
            for reverse_conflicts in [false, true] {
                for reverse_endpoints in [false, true] {
                    let graph = prepared(
                        reverse_items,
                        reverse_candidates,
                        reverse_conflicts,
                        reverse_endpoints,
                    );
                    assert_eq!(arc_facts(&graph), arc_facts(&reference));
                    assert_eq!(incoming_facts(&graph), incoming_facts(&reference));
                }
            }
        }
    }
}

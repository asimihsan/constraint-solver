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
    reason = "the MAC fixtures use expect for intentionally valid test models"
)]
#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "the MAC fixtures extract only search-work evidence"
)]

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_conflict_graph_backend::{
    ConfiguredConflictGraphCandidateSelectionBackend, ConflictGraphCandidateSelectionBackend,
    InferencePolicy, PrepareOutcome, PreparedConflictGraph,
};
use constraint_solver_model::candidate_selection::backend_index::CandidateSelectionIndex;
use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionBackend, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionProblem, CandidateSelectionReport,
    CandidateSelectionSolveRequest, CandidateSelectionStatus, CpSolveBudget,
    ValidatedCandidateModel,
};

fn item(id: &str, candidates: usize) -> CandidateSelectionItem {
    CandidateSelectionItem::new(
        id,
        (0..candidates)
            .map(|n| CandidateSelectionCandidate::new(format!("c{n}")))
            .collect(),
    )
}

fn basic() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("basic")
        .with_item(item("a", 2))
        .with_item(item("b", 2))
}

#[test]
fn inference_configuration_has_named_closed_constructors() {
    assert_eq!(
        ConfiguredConflictGraphCandidateSelectionBackend::default().policy(),
        InferencePolicy::SingletonClosure
    );
    assert_eq!(
        ConfiguredConflictGraphCandidateSelectionBackend::maintaining_arc_consistency().policy(),
        InferencePolicy::MaintainingArcConsistency
    );
}

/// Configuration evidence must name every knob that decides search behaviour.
///
/// The learned-nogood policy is included because omitting it would publish
/// identical evidence for a learning and a non-learning solve, so a run could
/// not be reproduced or audited from its own evidence. Schema version 3 was
/// that addition; version 4 was the capability payload gaining
/// `SplitSearchCycleLimit`; version 5 is the contradiction-retention rule,
/// which decides which chain a solve publishes. Each is a payload-shape change
/// and so a version change.
#[cfg(feature = "diagnostics")]
#[test]
fn diagnostics_evidence_records_every_search_affecting_policy() {
    let backend = ConfiguredConflictGraphCandidateSelectionBackend::maintaining_arc_consistency();
    let fragment = constraint_solver_model::EvidenceContributor::contribute(&backend)
        .expect("configured backend evidence serializes");
    assert_eq!(fragment.schema_version, 5);
    assert_eq!(
        fragment.payload["contradiction_retention"],
        serde_json::json!("FirstObserved")
    );
    assert_eq!(
        fragment.payload["inference_policy"],
        serde_json::json!("maintaining_arc_consistency")
    );
    assert_eq!(
        fragment.payload["learned_nogood_policy"],
        serde_json::json!("disabled")
    );

    let learning = backend.with_learned_nogoods(
        constraint_solver_conflict_graph_backend::LearnedNogoodPolicy::DecisionCut {
            bound: constraint_solver_conflict_graph_backend::NogoodSizeBound::UnitAndBinary,
        },
    );
    let learned_fragment = constraint_solver_model::EvidenceContributor::contribute(&learning)
        .expect("learning backend evidence serializes");
    assert_ne!(
        learned_fragment.payload["learned_nogood_policy"],
        fragment.payload["learned_nogood_policy"],
        "two configurations that search differently must publish different evidence"
    );
}

#[test]
fn mac_does_not_skip_a_conflicting_root_singleton() {
    let problem = CandidateSelectionProblem::new("root-singleton-conflict")
        .with_item(item("a", 1))
        .with_item(item("b", 1))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("b", "c0"),
        ));
    let backend = ConfiguredConflictGraphCandidateSelectionBackend::maintaining_arc_consistency();
    let report = solve(&backend, &problem, CpSolveBudget::Unbounded);
    assert_eq!(report.status(), CandidateSelectionStatus::Infeasible);
    let work = report
        .evidence()
        .iter()
        .find_map(|evidence| match evidence {
            constraint_solver_model::BackendEvidence::CandidateSelectionSearchWork {
                work, ..
            } => Some(work),
            _ => None,
        })
        .expect("work evidence");
    assert_eq!(work.decisions, 0);
}

#[test]
fn mac_root_singleton_wipes_out_an_open_neighbor() {
    let problem = CandidateSelectionProblem::new("root-singleton-open")
        .with_item(item("a", 1))
        .with_item(item("b", 2))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("b", "c0"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("b", "c1"),
        ));
    let backend = ConfiguredConflictGraphCandidateSelectionBackend::maintaining_arc_consistency();
    let report = solve(&backend, &problem, CpSolveBudget::Unbounded);
    assert_eq!(report.status(), CandidateSelectionStatus::Infeasible);
    let work = report
        .evidence()
        .iter()
        .find_map(|evidence| match evidence {
            constraint_solver_model::BackendEvidence::CandidateSelectionSearchWork {
                work, ..
            } => Some(work),
            _ => None,
        })
        .expect("work evidence");
    assert_eq!(work.decisions, 0);
    assert!(work.empty_domain_prunes > 0);
}

#[test]
fn mac_preserves_high_word_conflicts_through_configured_inference() {
    for width in [65_usize, 129_usize] {
        let candidates = |prefix: &str| {
            (0..width)
                .map(|ordinal| CandidateSelectionCandidate::new(format!("{prefix}{ordinal}")))
                .collect::<Vec<_>>()
        };
        let mut problem = CandidateSelectionProblem::new(format!("mac-width-{width}"))
            .with_item(CandidateSelectionItem::new("left", candidates("l")))
            .with_item(CandidateSelectionItem::new("right", candidates("r")));
        for ordinal in 0..width.saturating_sub(1) {
            problem = problem
                .with_conflict(CandidateConflict::new(
                    CandidateRef::new("left", format!("l{ordinal}")),
                    CandidateRef::new("left", format!("l{ordinal}")),
                ))
                .with_conflict(CandidateConflict::new(
                    CandidateRef::new("right", format!("r{ordinal}")),
                    CandidateRef::new("right", format!("r{ordinal}")),
                ));
        }
        let high = width.saturating_sub(1);
        let complete_problem = problem.with_conflict(CandidateConflict::new(
            CandidateRef::new("left", format!("l{high}")),
            CandidateRef::new("right", format!("r{high}")),
        ));
        let backend =
            ConfiguredConflictGraphCandidateSelectionBackend::maintaining_arc_consistency();
        assert_eq!(
            solve(&backend, &complete_problem, CpSolveBudget::Unbounded).status(),
            CandidateSelectionStatus::Infeasible,
            "configured MAC must preserve the {width}th candidate"
        );
    }
}

#[test]
fn replay_rejects_a_transition_after_the_first_wipeout() {
    let problem = basic()
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("b", "c0"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("b", "c1"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c1"),
            CandidateRef::new("b", "c0"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c1"),
            CandidateRef::new("b", "c1"),
        ));
    let backend = ConfiguredConflictGraphCandidateSelectionBackend::maintaining_arc_consistency();
    let report = solve(&backend, &problem, CpSolveBudget::Unbounded);
    let witness = report
        .evidence()
        .iter()
        .find_map(|evidence| evidence.candidate_selection_retained_contradiction())
        .and_then(|retained| match retained {
            constraint_solver_model::CandidateSelectionRetainedContradiction::Replayable {
                chain: witness,
                ..
            } => Some(witness.as_ref()),
            constraint_solver_model::CandidateSelectionRetainedContradiction::Absent(_) => None,
        })
        .expect("MAC contradiction witness");
    let mut transitions = witness.transitions().cloned().collect::<Vec<_>>();
    let first = transitions
        .first()
        .cloned()
        .expect("non-empty contradiction chain");
    transitions.push(first);
    let first_transition = transitions.remove(0);
    let mutated = constraint_solver_model::CandidateSelectionContradiction::builder()
        .inventory(witness.inventory().clone())
        .contradicted_item(witness.contradicted_item().clone())
        .first_transition(first_transition)
        .remaining_transitions(transitions)
        .build();
    let error = request(&problem, CpSolveBudget::Unbounded, NonZeroUsize::MIN)
        .replay_contradiction(&mutated)
        .expect_err("replay must stop at the first wipeout");
    assert!(matches!(
        error,
        constraint_solver_model::CandidateSelectionContradictionReplayError::
            UnexpectedTransitionAfterWipeout { .. }
    ));
}

fn request(
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
    requested: NonZeroUsize,
) -> CandidateSelectionSolveRequest {
    CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).expect("valid test model"))
        .budget(budget)
        .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
            requested,
            constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build()
}

fn solve(
    backend: &impl CandidateSelectionBackend,
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
) -> CandidateSelectionReport {
    backend
        .solve_request(request(problem, budget, NonZeroUsize::MIN))
        .into_report()
}

#[test]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "test extracts one work evidence variant"
)]
fn maintaining_arc_consistency_kills_missing_arc_direction_mutant() {
    let problem = basic()
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("b", "c0"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("b", "c1"),
        ));
    let backend = ConflictGraphCandidateSelectionBackend::with_inference(
        InferencePolicy::MaintainingArcConsistency,
    );
    let report = solve(&backend, &problem, CpSolveBudget::Unbounded);
    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        report
            .assignment()
            .expect("root propagation assignment")
            .get("a")
            .map(std::convert::AsRef::as_ref),
        Some("c1")
    );
    let work = report
        .evidence()
        .iter()
        .find_map(|evidence| match evidence {
            constraint_solver_model::BackendEvidence::CandidateSelectionSearchWork {
                work, ..
            } => Some(work),
            _ => None,
        })
        .expect("work evidence");
    assert!(work.arc_revisions > 0);
    assert!(work.support_words_examined > 0);
    assert!(work.arc_queue_insertions > 0);
    assert!(work.removed_values > 0);
}

#[test]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "test extracts one work evidence variant"
)]
fn maintaining_arc_consistency_kills_no_support_evidence_mutant() {
    let problem = basic()
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("b", "c0"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("b", "c1"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c1"),
            CandidateRef::new("b", "c0"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c1"),
            CandidateRef::new("b", "c1"),
        ));
    let backend = ConflictGraphCandidateSelectionBackend::with_inference(
        InferencePolicy::MaintainingArcConsistency,
    );
    let report = solve(&backend, &problem, CpSolveBudget::Unbounded);
    assert_eq!(report.status(), CandidateSelectionStatus::Infeasible);
    let work = report
        .evidence()
        .iter()
        .find_map(|evidence| match evidence {
            constraint_solver_model::BackendEvidence::CandidateSelectionSearchWork {
                work, ..
            } => Some(work),
            _ => None,
        })
        .expect("work evidence");
    assert_eq!(work.decisions, 0);
    assert!(work.removed_values >= 2);
    let witness = report
        .evidence()
        .iter()
        .find_map(|evidence| evidence.candidate_selection_retained_contradiction())
        .and_then(|retained| match retained {
            constraint_solver_model::CandidateSelectionRetainedContradiction::Replayable {
                chain: witness,
                ..
            } => Some(witness.as_ref()),
            constraint_solver_model::CandidateSelectionRetainedContradiction::Absent(_) => None,
        })
        .expect("MAC contradiction retains no-support evidence");
    let replay_request = request(&problem, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
    replay_request
        .replay_contradiction(witness)
        .expect("no-support contradiction replays structurally");
}

#[test]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "test extracts one work evidence variant"
)]
fn maintaining_arc_consistency_kills_omitted_reenqueue_mutant() {
    let problem = basic()
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("b", "c0"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("b", "c0"),
            CandidateRef::new("a", "c1"),
        ));
    let index = CandidateSelectionIndex::new(&problem).expect("valid index");
    let prepared = PreparedConflictGraph::prepare(index).expect("prepared");
    let PrepareOutcome::Ready(graph) = prepared else {
        panic!("fixture should be initially feasible")
    };
    let arc_count = graph.arcs().len();
    let backend = ConflictGraphCandidateSelectionBackend::with_inference(
        InferencePolicy::MaintainingArcConsistency,
    );
    let report = solve(&backend, &problem, CpSolveBudget::Unbounded);
    let work = report
        .evidence()
        .iter()
        .find_map(|evidence| match evidence {
            constraint_solver_model::BackendEvidence::CandidateSelectionSearchWork {
                work, ..
            } => Some(work),
            _ => None,
        })
        .expect("work evidence");
    assert!(
        work.arc_revisions > u64::try_from(arc_count).expect("arc count fits"),
        "a changed support domain must re-enqueue an already processed arc"
    );
}

#[test]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "test extracts one work evidence variant"
)]
fn maintaining_arc_consistency_kills_premature_sat_mutant() {
    let mut problem = CandidateSelectionProblem::new("triangle");
    for item_id in ["a", "b", "c"] {
        problem = problem.with_item(item(item_id, 2));
    }
    for (left, right) in [("a", "b"), ("b", "c"), ("a", "c")] {
        for color in ["c0", "c1"] {
            problem = problem.with_conflict(CandidateConflict::new(
                CandidateRef::new(left, color),
                CandidateRef::new(right, color),
            ));
        }
    }
    let backend = ConflictGraphCandidateSelectionBackend::with_inference(
        InferencePolicy::MaintainingArcConsistency,
    );
    let report = solve(&backend, &problem, CpSolveBudget::Unbounded);
    assert_eq!(report.status(), CandidateSelectionStatus::Infeasible);
    let work = report
        .evidence()
        .iter()
        .find_map(|evidence| match evidence {
            constraint_solver_model::BackendEvidence::CandidateSelectionSearchWork {
                work, ..
            } => Some(work),
            _ => None,
        })
        .expect("work evidence");
    assert!(
        work.decisions > 0,
        "root arc consistency is not global search"
    );
}

#[test]
fn maintaining_arc_consistency_budget_stop_is_unknown_without_assignment() {
    let problem = basic().with_conflict(CandidateConflict::new(
        CandidateRef::new("a", "c0"),
        CandidateRef::new("b", "c0"),
    ));
    let backend = ConflictGraphCandidateSelectionBackend::with_inference(
        InferencePolicy::MaintainingArcConsistency,
    );
    let report = solve(
        &backend,
        &problem,
        CpSolveBudget::search_cycle_limit(NonZeroU64::MIN),
    );
    assert_eq!(report.status(), CandidateSelectionStatus::Unknown);
    assert!(report.assignment().is_none());
}

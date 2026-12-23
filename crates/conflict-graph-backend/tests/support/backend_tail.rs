// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::num::NonZeroUsize;

use constraint_solver_conflict_graph_backend::ConflictGraphCandidateSelectionBackend;
use constraint_solver_model::{
    CandidateConflict, CandidateCost, CandidateRef, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionProblem, CandidateSelectionSolveRequest,
    CandidateSelectionStatus, CpSolveBudget, FeatureKey,
};
use proptest::prelude::*;

use super::{basic, item, request_support};

fn replayable_contradiction(
    report: &constraint_solver_model::CandidateSelectionReport,
) -> Option<&constraint_solver_model::CandidateSelectionContradiction> {
    report.evidence().iter().find_map(|evidence| {
        let retained = evidence.candidate_selection_retained_contradiction()?;
        if let constraint_solver_model::CandidateSelectionRetainedContradiction::Replayable {
            chain: witness,
            ..
        } = retained
        {
            Some(witness.as_ref())
        } else {
            None
        }
    })
}

fn infeasible_problem() -> CandidateSelectionProblem {
    basic()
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
        ))
}

fn permuted_infeasible_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("basic")
        .with_item(CandidateSelectionItem::new(
            "b",
            vec![
                CandidateSelectionCandidate::new("c1"),
                CandidateSelectionCandidate::new("c0"),
            ],
        ))
        .with_item(CandidateSelectionItem::new(
            "a",
            vec![
                CandidateSelectionCandidate::new("c1"),
                CandidateSelectionCandidate::new("c0"),
            ],
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("b", "c1"),
            CandidateRef::new("a", "c1"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("b", "c0"),
            CandidateRef::new("a", "c1"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("b", "c1"),
            CandidateRef::new("a", "c0"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("b", "c0"),
            CandidateRef::new("a", "c0"),
        ))
}

fn assert_witness_is_deterministic(
    problem: &CandidateSelectionProblem,
    witness: &constraint_solver_model::CandidateSelectionContradiction,
) {
    let repeated = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        problem,
        CpSolveBudget::Unbounded,
    );
    assert_eq!(
        Some(witness),
        replayable_contradiction(&repeated),
        "repeated solve must retain the same canonical witness"
    );
    let permuted_report = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &permuted_infeasible_problem(),
        CpSolveBudget::Unbounded,
    );
    assert_eq!(
        Some(witness),
        replayable_contradiction(&permuted_report),
        "source permutation must retain the same canonical witness"
    );
}

fn assert_witness_mutations_are_rejected(
    request: &CandidateSelectionSolveRequest,
    witness: &constraint_solver_model::CandidateSelectionContradiction,
) {
    let changed = constraint_solver_model::CandidateSelectionContradiction::builder()
        .inventory(witness.inventory().clone())
        .contradicted_item(witness.contradicted_item().clone())
        .first_transition(
            constraint_solver_model::CandidateSelectionLogicalTransition::Decision {
                selected: CandidateRef::new("a", "missing"),
            },
        )
        .remaining_transitions(witness.transitions().skip(1).cloned().collect())
        .build();
    assert!(matches!(
        request.replay_contradiction(&changed),
        Err(
            constraint_solver_model::CandidateSelectionContradictionReplayError::MissingCandidate { .. }
        )
    ), "changed candidate operand must fail replay");

    let transitions = witness.transitions().cloned().collect::<Vec<_>>();
    assert!(
        transitions.len() > 1,
        "fixture must retain multiple antecedents for the deletion control"
    );
    let shortened = constraint_solver_model::CandidateSelectionContradiction::builder()
        .inventory(witness.inventory().clone())
        .contradicted_item(witness.contradicted_item().clone())
        .first_transition(transitions[0].clone())
        .remaining_transitions(transitions[1..transitions.len() - 1].to_vec())
        .build();
    assert!(matches!(
        request.replay_contradiction(&shortened),
        Err(
            constraint_solver_model::CandidateSelectionContradictionReplayError::ContradictionNotReproduced { .. }
        )
    ), "deleted antecedent must fail replay");

    let foreign_request = request_support::request(
        &CandidateSelectionProblem::new("foreign-fingerprint").with_item(
            CandidateSelectionItem::new(
                "a",
                vec![
                    CandidateSelectionCandidate::new("c0"),
                    CandidateSelectionCandidate::new("c1"),
                ],
            ),
        ),
        CpSolveBudget::Unbounded,
        NonZeroUsize::MIN,
    );
    assert!(matches!(
        foreign_request.replay_contradiction(witness),
        Err(
            constraint_solver_model::CandidateSelectionContradictionReplayError::InventoryMismatch { .. }
        )
    ), "foreign inventory must fail replay");
}

#[test]
fn retained_contradiction_replays_and_rejects_a_changed_antecedent() {
    let problem = infeasible_problem();
    let request = request_support::request(&problem, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
    let report = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
    );
    let maybe_witness = replayable_contradiction(&report);
    assert!(
        maybe_witness.is_some(),
        "infeasible traversal retains one contradiction"
    );
    let Some(witness) = maybe_witness else {
        return;
    };
    assert_eq!(
        request.replay_contradiction(witness),
        Ok(()),
        "unmodified sealed witness must replay"
    );
    assert_witness_is_deterministic(&problem, witness);
    assert_witness_mutations_are_rejected(&request, witness);
}

#[test]
fn replay_rejects_two_decisions_for_one_item_and_a_removed_decision() {
    let problem = basic();
    let request = request_support::request(&problem, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
    let double_decision = constraint_solver_model::CandidateSelectionContradiction::builder()
        .inventory(request.model().problem().clone())
        .contradicted_item("b".into())
        .first_transition(
            constraint_solver_model::CandidateSelectionLogicalTransition::Decision {
                selected: CandidateRef::new("a", "c0"),
            },
        )
        .remaining_transitions(vec![
            constraint_solver_model::CandidateSelectionLogicalTransition::Decision {
                selected: CandidateRef::new("a", "c1"),
            },
        ])
        .build();
    assert!(matches!(
        request.replay_contradiction(&double_decision),
        Err(
            constraint_solver_model::CandidateSelectionContradictionReplayError::ItemAlreadyDecided { .. }
        )
    ));

    let self_conflict = basic().with_conflict(CandidateConflict::new(
        CandidateRef::new("a", "c0"),
        CandidateRef::new("a", "c0"),
    ));
    let self_conflict_request =
        request_support::request(&self_conflict, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
    let removed_decision = constraint_solver_model::CandidateSelectionContradiction::builder()
        .inventory(self_conflict_request.model().problem().clone())
        .contradicted_item("b".into())
        .first_transition(
            constraint_solver_model::CandidateSelectionLogicalTransition::Decision {
                selected: CandidateRef::new("a", "c0"),
            },
        )
        .build();
    assert!(matches!(
        self_conflict_request.replay_contradiction(&removed_decision),
        Err(
            constraint_solver_model::CandidateSelectionContradictionReplayError::DecisionCandidateAbsent { .. }
        )
    ));
}

#[test]
fn replay_rejects_self_elimination_and_removed_antecedent_reuse() {
    use constraint_solver_model::CandidateSelectionLogicalTransition::{
        Decision, ExactOneElimination, PairConflictElimination,
    };

    let problem = basic()
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("b", "c0"),
            CandidateRef::new("a", "c0"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("a", "c1"),
        ));
    let request = request_support::request(&problem, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
    let self_elimination = constraint_solver_model::CandidateSelectionContradiction::builder()
        .inventory(request.model().problem().clone())
        .contradicted_item("a".into())
        .first_transition(Decision {
            selected: CandidateRef::new("a", "c0"),
        })
        .remaining_transitions(vec![ExactOneElimination {
            selected: CandidateRef::new("a", "c0"),
            removed: CandidateRef::new("a", "c0"),
        }])
        .build();
    assert!(matches!(
        request.replay_contradiction(&self_elimination),
        Err(constraint_solver_model::CandidateSelectionContradictionReplayError::InvalidAntecedent { .. })
    ));

    let removed_antecedent = constraint_solver_model::CandidateSelectionContradiction::builder()
        .inventory(request.model().problem().clone())
        .contradicted_item("a".into())
        .first_transition(Decision {
            selected: CandidateRef::new("b", "c0"),
        })
        .remaining_transitions(vec![
            ExactOneElimination {
                selected: CandidateRef::new("b", "c0"),
                removed: CandidateRef::new("b", "c1"),
            },
            PairConflictElimination {
                selected: CandidateRef::new("b", "c0"),
                removed: CandidateRef::new("a", "c0"),
            },
            PairConflictElimination {
                selected: CandidateRef::new("a", "c0"),
                removed: CandidateRef::new("a", "c1"),
            },
        ])
        .build();
    assert!(matches!(
        request.replay_contradiction(&removed_antecedent),
        Err(constraint_solver_model::CandidateSelectionContradictionReplayError::InvalidAntecedent { .. })
    ));
}

#[test]
fn generated_witness_replays_after_root_self_conflict_prunes_an_open_domain() {
    let mut problem = CandidateSelectionProblem::new("root-self-pruned")
        .with_item(CandidateSelectionItem::new(
            "a",
            vec![
                CandidateSelectionCandidate::new("c0"),
                CandidateSelectionCandidate::new("c1"),
                CandidateSelectionCandidate::new("c2"),
            ],
        ))
        .with_item(item("b", 2))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("a", "c0"),
        ));
    for candidate in ["c1", "c2"] {
        for other in ["c0", "c1"] {
            problem = problem.with_conflict(CandidateConflict::new(
                CandidateRef::new("a", candidate),
                CandidateRef::new("b", other),
            ));
        }
    }
    let request = request_support::request(&problem, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
    let report = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
    );
    let witness = replayable_contradiction(&report).expect("infeasible search retains a witness");
    assert_eq!(request.replay_contradiction(witness), Ok(()));
}

#[test]
fn cost_free_pool_reports_the_canonical_prefix_after_the_first_omission() {
    let report = request_support::solve_pool(
        &ConflictGraphCandidateSelectionBackend,
        &basic(),
        CpSolveBudget::Unbounded,
        NonZeroUsize::new(2).expect("nonzero"),
    );
    assert_eq!(
        report.pool_status(),
        constraint_solver_model::CandidateSelectionPoolStatus::Truncated
    );
    assert_eq!(report.returned_count(), 2);
    assert_eq!(report.observed_count(), 3);
}

#[test]
fn negative_unary_costs_fail_closed_as_unsupported() {
    let problem = basic().with_cost(CandidateCost::new(
        CandidateRef::new("a", "c0"),
        FeatureKey::new("cost"),
        -1,
        1,
        "test",
    ));
    let report = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
    );
    assert!(matches!(
        report.status(),
        CandidateSelectionStatus::Unsupported { .. }
    ));
    assert!(
        problem
            .required_features()
            .contains(&constraint_solver_model::CapabilityFeature::NegativeCandidateCosts)
    );
}

#[test]
fn zero_weight_negative_value_is_supported_consistently() {
    let problem = basic().with_cost(CandidateCost::new(
        CandidateRef::new("a", "c0"),
        FeatureKey::new("cost"),
        0,
        -1,
        "zero contribution",
    ));
    assert!(
        !problem
            .required_features()
            .contains(&constraint_solver_model::CapabilityFeature::NegativeCandidateCosts)
    );
    let report = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
    );
    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
}

proptest! {
    #[test]
    fn tiny_models_match_independent_exhaustive_oracle(bits in prop::collection::vec(any::<bool>(), 0..16)) {
        let item_count = bits.len().checked_rem(4_usize).unwrap_or(0_usize) + 1_usize;
        let mut problem = CandidateSelectionProblem::new("property");
        for item_index in 0..item_count {
            problem = problem.with_item(item(&format!("i{item_index}"), 2));
        }
        let mut bit_index = 0;
        for left in 0..item_count {
            for right in (left + 1)..item_count {
                    for left_candidate in 0_usize..2_usize {
                    for right_candidate in 0_usize..2_usize {
                        if bits.get(bit_index).copied().unwrap_or(false) {
                            problem = problem.with_conflict(CandidateConflict::new(
                                CandidateRef::new(format!("i{left}"), format!("c{left_candidate}")),
                                CandidateRef::new(format!("i{right}"), format!("c{right_candidate}")),
                            ));
                        }
                        bit_index += 1;
                    }
                }
            }
        }
        let specialized = request_support::solve(
            &ConflictGraphCandidateSelectionBackend,
            &problem,
            CpSolveBudget::Unbounded,
        );
        let oracle = request_support::solve(
            &constraint_solver_model::SmallCandidateSelectionBackend,
            &problem,
            CpSolveBudget::Unbounded,
        );
        prop_assert_eq!(specialized.status(), oracle.status());
        prop_assert_eq!(specialized.assignment(), oracle.assignment());
    }
}

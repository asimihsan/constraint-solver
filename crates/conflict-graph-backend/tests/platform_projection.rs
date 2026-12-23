// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Native/executed-WASM known-answer deterministic projection proof.

#![allow(
    clippy::expect_used,
    clippy::shadow_unrelated,
    clippy::too_many_lines,
    clippy::wildcard_enum_match_arm,
    reason = "known-answer test asserts setup and extracts one evidence variant"
)]

#[path = "support/mod.rs"]
mod request_support;

#[cfg(test)]
mod tests {
    use super::request_support;
    use std::num::NonZeroUsize;

    use constraint_solver_conflict_graph_backend::ConflictGraphCandidateSelectionBackend;
    use constraint_solver_model::{
        BackendEvidence, CandidateCost, CandidateCostSource, CandidateRef,
        CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionPoolReport,
        CandidateSelectionPoolStatus, CandidateSelectionProblem,
        CandidateSelectionSearchTermination, CandidateSelectionSolution, CandidateSelectionStatus,
        CandidateSelectionTerminationDisposition, CandidateTupleCost, CpSolveBudget,
        SolveBudgetScope,
    };

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn conflict_graph_pool_projection_matches_platform_pin() {
        let problem = CandidateSelectionProblem::new("platform-pool")
            .with_item(CandidateSelectionItem::new(
                "a",
                ["c0", "c1", "c2"]
                    .into_iter()
                    .map(CandidateSelectionCandidate::new)
                    .collect(),
            ))
            .with_item(CandidateSelectionItem::new(
                "b",
                ["c0", "c1"]
                    .into_iter()
                    .map(CandidateSelectionCandidate::new)
                    .collect(),
            ));
        let report = request_support::solve_pool(
            &ConflictGraphCandidateSelectionBackend,
            &problem,
            CpSolveBudget::Unbounded,
            NonZeroUsize::new(3).expect("three"),
        );
        let projection = report.deterministic_projection();

        assert_eq!(projection.problem, "platform-pool");
        assert_eq!(
            projection.backend,
            constraint_solver_model::BackendSlot::new(2)
        );
        assert_eq!(projection.status, CandidateSelectionStatus::Optimal);
        assert_eq!(
            projection.pool_status,
            CandidateSelectionPoolStatus::Truncated
        );
        assert_eq!(projection.requested_count, 3);
        assert_eq!(projection.returned_count, 3);
        assert_eq!(projection.observed_solutions, 4);
        assert_eq!(projection.assignments_visited, Some(4));
        let choices = projection
            .solutions
            .iter()
            .map(|solution| {
                (
                    solution
                        .assignment
                        .get("a")
                        .map(ToString::to_string)
                        .expect("a choice"),
                    solution
                        .assignment
                        .get("b")
                        .map(ToString::to_string)
                        .expect("b choice"),
                    solution.rank,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            choices,
            vec![
                ("c0".to_owned(), "c0".to_owned(), 0),
                ("c0".to_owned(), "c1".to_owned(), 1),
                ("c1".to_owned(), "c0".to_owned(), 2),
            ]
        );
        assert!(
            projection
                .evidence
                .contains(&BackendEvidence::SolveBudgetScope {
                    scope: SolveBudgetScope::WholeRequest,
                })
        );
        let work = projection
            .evidence
            .iter()
            .find_map(|evidence| match evidence {
                BackendEvidence::CandidateSelectionSearchWork { work, .. } => Some(work),
                _ => None,
            })
            .expect("work evidence");
        assert_eq!(work.decisions, 3);
        assert_eq!(work.candidate_trials, 6);
        assert_eq!(work.singleton_propagations, 6);
        assert_eq!(work.completed_assignments, 4);
        assert_eq!(work.backtracks, 6);
        assert!(has_termination(
            &projection.evidence,
            CandidateSelectionSearchTermination::GoalSatisfied
        ));
        assert_complete_pool_matches_prefix(&problem, &projection.solutions);
        assert_rejects_forged_visits(&report);
    }

    fn assert_rejects_forged_visits(report: &CandidateSelectionPoolReport) {
        let mut wire = serde_json::to_value(report).expect("pool report serializes");
        let visits = wire["evidence"]
            .as_array_mut()
            .expect("array of evidence")
            .iter_mut()
            .find_map(|event| event.get_mut("AssignmentsVisited"))
            .expect("counted assignment visits");
        visits["count"] = serde_json::json!(5_u64);
        wire["assignments_visited"] = serde_json::json!(5_u64);
        wire["observed_solutions"] = serde_json::json!(5_u64);
        let error = serde_json::from_value::<CandidateSelectionPoolReport>(wire)
            .expect_err("the count in portable work is authoritative");
        assert!(
            error
                .to_string()
                .contains("work counted 4 assignments but report declared Some(5)")
        );
    }

    fn assert_complete_pool_matches_prefix(
        problem: &CandidateSelectionProblem,
        prefix: &[CandidateSelectionSolution],
    ) {
        let complete = request_support::solve_pool(
            &ConflictGraphCandidateSelectionBackend,
            problem,
            CpSolveBudget::Unbounded,
            NonZeroUsize::new(6).expect("full assignment capacity"),
        );
        assert_eq!(complete.status(), CandidateSelectionStatus::Optimal);
        assert_eq!(
            complete.pool_status(),
            CandidateSelectionPoolStatus::Exhausted
        );
        assert_eq!(complete.observed_count(), 6);
        assert_eq!(&complete.solutions()[..prefix.len()], prefix);
        assert!(has_termination(
            complete.evidence(),
            CandidateSelectionSearchTermination::FrontierExhausted
        ));
    }

    fn has_termination(
        evidence: &[BackendEvidence],
        expected: CandidateSelectionSearchTermination,
    ) -> bool {
        evidence.iter().any(|item| match item {
            BackendEvidence::CandidateSelectionSearchTermination { disposition, .. } => {
                disposition == &CandidateSelectionTerminationDisposition::Terminated(expected)
            }
            _ => false,
        })
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn conflict_graph_wide_restore_and_common_evidence_projection() {
        let wide = (0_usize..129_usize)
            .map(|index| CandidateSelectionCandidate::new(format!("candidate:{index}")))
            .collect::<Vec<_>>();
        let mut problem = CandidateSelectionProblem::new("platform-wide")
            .with_item(CandidateSelectionItem::new("left", wide))
            .with_item(CandidateSelectionItem::new(
                "right",
                ["candidate:0", "candidate:1"]
                    .into_iter()
                    .map(CandidateSelectionCandidate::new)
                    .collect(),
            ))
            // This item is intentionally absent from the contradiction's cited
            // transitions. Exact replay still requires its complete inventory.
            .with_item(CandidateSelectionItem::new(
                "uncited",
                vec![CandidateSelectionCandidate::new("only")],
            ));
        for ordinal in 0_usize..128_usize {
            let candidate = CandidateRef::new("left", format!("candidate:{ordinal}"));
            problem = problem.with_conflict(constraint_solver_model::CandidateConflict::new(
                candidate.clone(),
                candidate,
            ));
        }
        for ordinal in 0_usize..2_usize {
            problem = problem.with_conflict(constraint_solver_model::CandidateConflict::new(
                CandidateRef::new("left", "candidate:128"),
                CandidateRef::new("right", format!("candidate:{ordinal}")),
            ));
        }
        let tuple_cost = CandidateTupleCost::builder()
            .candidates([
                CandidateRef::new("left", "candidate:128"),
                CandidateRef::new("right", "candidate:0"),
            ])
            .feature("platform-tuple")
            .weight(1)
            .value(1)
            .description("platform tuple")
            .sources([CandidateCostSource::new("platform")])
            .build();
        let request =
            request_support::request(&problem, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
        let report = request_support::solve(
            &ConflictGraphCandidateSelectionBackend,
            &problem,
            CpSolveBudget::Unbounded,
        );
        assert_eq!(report.status(), CandidateSelectionStatus::Infeasible);
        assert!(report.evidence().iter().any(|evidence| matches!(
            evidence,
            BackendEvidence::CandidateSelectionProblemShape { .. }
        )));
        assert!(report.evidence().iter().any(|evidence| matches!(
            evidence,
            BackendEvidence::CandidateSelectionSearchWork { .. }
        )));
        let witness = report
            .evidence()
            .iter()
            .find_map(|evidence| {
                let retained = evidence.candidate_selection_retained_contradiction()?;
                match retained {
                    constraint_solver_model::CandidateSelectionRetainedContradiction::Replayable {
                        chain: witness,
                        ..
                    } => Some(witness.as_ref()),
                    constraint_solver_model::CandidateSelectionRetainedContradiction::Absent(_) => None,
                }
            })
            .expect("wide infeasible model retains a witness");
        assert_eq!(request.replay_contradiction(witness), Ok(()));

        let encoded = serde_json::to_vec(witness).expect("portable contradiction encoding");
        let restored: constraint_solver_model::CandidateSelectionContradiction =
            serde_json::from_slice(&encoded).expect("portable contradiction decoding");
        assert_eq!(request.replay_contradiction(&restored), Ok(()));

        let mut incomplete_inventory = restored.inventory().clone();
        incomplete_inventory
            .items
            .retain(|item| item.id.as_str() != "uncited");
        let mut transitions = restored.transitions().cloned();
        let first_transition = transitions.next().expect("contradiction first transition");
        let incomplete = constraint_solver_model::CandidateSelectionContradiction::builder()
            .inventory(incomplete_inventory)
            .contradicted_item(restored.contradicted_item().clone())
            .first_transition(first_transition)
            .remaining_transitions(transitions.collect())
            .build();
        let error = request
            .replay_contradiction(&incomplete)
            .expect_err("uncited inventory facts remain part of exact equality");
        let constraint_solver_model::CandidateSelectionContradictionReplayError::InventoryMismatch {
            mismatch,
        } = error
        else {
            panic!("expected exact inventory mismatch");
        };
        let constraint_solver_model::CandidateSelectionStructuralMismatch::MissingItem { item } =
            *mismatch
        else {
            panic!("expected missing uncited inventory item");
        };
        assert_eq!(item.id.as_str(), "uncited");
        assert_eq!(item.candidates[0].id.as_str(), "only");

        let tuple_problem = problem.with_tuple_cost(tuple_cost.clone());
        let tuple_request =
            request_support::request(&tuple_problem, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
        let tuple_inventory = restored.inventory().clone().with_tuple_cost(tuple_cost);
        let mut tuple_transitions = restored.transitions().cloned();
        let tuple_first_transition = tuple_transitions
            .next()
            .expect("contradiction first transition");
        let tuple_proof = constraint_solver_model::CandidateSelectionContradiction::builder()
            .inventory(tuple_inventory)
            .contradicted_item(restored.contradicted_item().clone())
            .first_transition(tuple_first_transition)
            .remaining_transitions(tuple_transitions.collect())
            .build();
        assert_eq!(tuple_request.replay_contradiction(&tuple_proof), Ok(()));

        let duplicate_tuple_cost = CandidateTupleCost::builder()
            .candidates([
                CandidateRef::new("left", "candidate:128"),
                CandidateRef::new("right", "candidate:0"),
            ])
            .feature("platform-tuple")
            .weight(1)
            .value(2)
            .description("duplicate platform tuple")
            .sources([CandidateCostSource::new("platform")])
            .build();
        let mut expected_duplicate_tuple = duplicate_tuple_cost.clone();
        expected_duplicate_tuple.candidates.sort();
        expected_duplicate_tuple.sources.sort();
        let mut duplicate_inventory = tuple_proof.inventory().clone();
        duplicate_inventory.tuple_costs.push(duplicate_tuple_cost);
        let mut duplicate_transitions = tuple_proof.transitions().cloned();
        let duplicate_first_transition = duplicate_transitions
            .next()
            .expect("contradiction first transition");
        let duplicate_proof = constraint_solver_model::CandidateSelectionContradiction::builder()
            .inventory(duplicate_inventory)
            .contradicted_item(restored.contradicted_item().clone())
            .first_transition(duplicate_first_transition)
            .remaining_transitions(duplicate_transitions.collect())
            .build();
        let duplicate_error = tuple_request
            .replay_contradiction(&duplicate_proof)
            .expect_err("duplicate tuple key must be rejected");
        let constraint_solver_model::CandidateSelectionContradictionReplayError::InventoryMismatch {
            mismatch: duplicate_mismatch,
        } = duplicate_error
        else {
            panic!("expected exact duplicate tuple mismatch");
        };
        let constraint_solver_model::CandidateSelectionStructuralMismatch::UnexpectedTupleCost {
            cost,
        } = *duplicate_mismatch
        else {
            panic!("expected unexpected duplicate tuple cost");
        };
        assert_eq!(*cost, expected_duplicate_tuple);
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn conflict_graph_unary_ranking_and_typed_unsupported_projection() {
        let problem = CandidateSelectionProblem::new("platform-unary")
            .with_item(CandidateSelectionItem::new(
                "item",
                ["expensive", "cheap"]
                    .into_iter()
                    .map(CandidateSelectionCandidate::new)
                    .collect(),
            ))
            .with_cost(CandidateCost::new(
                CandidateRef::new("item", "expensive"),
                "fixture:expensive",
                1,
                10,
                "expensive unary cost",
            ));
        let report = request_support::solve_pool(
            &ConflictGraphCandidateSelectionBackend,
            &problem,
            CpSolveBudget::Unbounded,
            NonZeroUsize::new(2).expect("two"),
        );
        assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
        assert_eq!(
            report.solutions()[0].assignment().get("item"),
            Some(&"cheap".into())
        );

        let unsupported = CandidateSelectionProblem::new("platform-unsupported")
            .with_item(CandidateSelectionItem::new(
                "item",
                std::iter::once("candidate")
                    .map(CandidateSelectionCandidate::new)
                    .collect(),
            ))
            .with_cost(CandidateCost::new(
                CandidateRef::new("item", "candidate"),
                "fixture:negative",
                1,
                -1,
                "negative unary cost",
            ));
        let unsupported_report = request_support::solve(
            &ConflictGraphCandidateSelectionBackend,
            &unsupported,
            CpSolveBudget::Unbounded,
        );
        assert!(matches!(
            unsupported_report.status(),
            CandidateSelectionStatus::Unsupported { .. }
        ));
        assert!(
            unsupported_report
                .evidence()
                .iter()
                .any(|evidence| matches!(
                    evidence,
                    BackendEvidence::CandidateSelectionTerminalCause { .. }
                ))
        );
        assert!(
            unsupported_report
                .evidence()
                .iter()
                .any(|evidence| matches!(
                    evidence,
                    BackendEvidence::CandidateSelectionProblemShape { .. }
                ))
        );
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn dense_components_canonical_json_matches_platform_pin() {
        use constraint_solver_model::{
            DenseComponentBuffer, DenseComponentError, DenseComponents, DenseJoin,
        };

        let mut components = DenseComponents::try_new(9).expect("bounded non-domain graph");
        for (left, right) in [(6, 4), (3, 1), (8, 6), (5, 3), (4, 8), (1, 1), (4, 6)] {
            components
                .join(DenseJoin::new(left, right))
                .expect("valid undirected edge");
        }
        let before = components.partition();
        assert_eq!(
            serde_json::to_string(&before).expect("canonical portable CSR facts"),
            r#"{"component_of":[0,1,2,1,3,1,3,4,3],"offsets":[0,1,4,5,8,9],"members":[0,1,3,5,2,4,6,8,7]}"#,
            "native and executed wasm32 must serialize the same readable component facts"
        );
        let join = DenseJoin::new(8, 9);
        let refused = components.join(join).expect_err("invalid second endpoint");
        assert_eq!(
            serde_json::to_string(&refused).expect("whole join cause"),
            r#"{"InvalidJoin":{"vertex_count":9,"join":{"left":8,"right":9}}}"#,
            "both join operands survive portable cause serialization"
        );
        assert_eq!(
            components.partition(),
            before,
            "refusal preserves the prior partition"
        );
        assert_eq!(
            before.component_of(8),
            Ok(3),
            "dense index follows minimum-member component order"
        );
        assert_eq!(
            serde_json::to_string(&before.component_of(9).expect_err("invalid vertex"))
                .expect("whole vertex cause"),
            r#"{"InvalidVertex":{"vertex_count":9,"vertex":9}}"#,
            "vertex query refusal is identical on native and wasm32"
        );
        let full_count = u64::from(u32::MAX) + 1;
        let count_error =
            DenseComponents::try_new(full_count + 1).expect_err("outside dense slot universe");
        assert_eq!(
            serde_json::to_string(&count_error).expect("whole count cause"),
            r#"{"CountOutsideSlotDomain":{"requested_count":4294967297,"max_count":4294967296}}"#,
            "cardinality must not narrow to a u32 slot on either target"
        );
        let restored: DenseComponentError = serde_json::from_str(
            r#"{"UnaddressableBuffer":{"vertex_count":268435455,"buffer":"Offsets","entries":268435456,"element_bytes":8,"addressable_bytes":2147483647}}"#,
        ).expect("all capacity operands decode portably");
        assert_eq!(
            restored,
            DenseComponentError::UnaddressableBuffer {
                vertex_count: 0x0FFF_FFFF,
                buffer: DenseComponentBuffer::Offsets,
                entries: 0x1000_0000,
                element_bytes: 8,
                addressable_bytes: 0x7FFF_FFFF,
            },
            "whole capacity cause remains typed across targets"
        );
        #[cfg(target_pointer_width = "32")]
        {
            // These are definitely invalid on wasm32. Never allocate the valid
            // huge native buffers to test the target's admission arithmetic.
            assert_eq!(
                DenseComponents::try_new(full_count).expect_err("unaddressable wasm32 universe"),
                DenseComponentError::UnaddressableBuffer {
                    vertex_count: full_count,
                    buffer: DenseComponentBuffer::Parents,
                    entries: full_count,
                    element_bytes: 4,
                    addressable_bytes: 0x7FFF_FFFF,
                },
                "executed wasm32 checks addressability before any huge allocation"
            );
            assert_eq!(
                DenseComponents::try_new(0x0FFF_FFFF)
                    .expect_err("CSR final extent exceeds wasm32 layout"),
                restored,
                "executed wasm32 includes n+1 CSR admission before allocation"
            );
        }
    }
}

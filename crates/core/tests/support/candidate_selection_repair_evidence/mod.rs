// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-selection repair batch evidence contracts.

#![allow(
    clippy::definition_in_module_root,
    reason = "shared integration-test fixture roots expose one reusable helper API"
)]

use std::num::NonZeroUsize;

use constraint_solver_core::{
    BackendEvidence, BackendSlot, CandidateSelectionAssignment, CandidateSelectionBackend,
    CandidateSelectionCandidate, CandidateSelectionCommonEvidence, CandidateSelectionItem,
    CandidateSelectionNonEmptySolutions, CandidateSelectionProblem,
    CandidateSelectionRepairBackend, CandidateSelectionResidualEvidence,
    CandidateSelectionSearchTermination, CandidateSelectionSearchWork, CandidateSelectionSolution,
    CandidateSelectionSolveRequest, CpSolveBudget, EntityId, EvidenceContributor, EvidenceError,
    EvidenceFragment, EvidenceNamespace, RepairBatchBackend as _, RepairBatchStatus,
    RepairEvidence, RepairMode, RepairModel, RepairPoolOptions, lns::extract_subproblem,
};

const LEFT: &str = "label:left";
const RIGHT: &str = "label:right";
const LEFT_CHOICE: &str = "candidate:left";
const RIGHT_CHOICE: &str = "candidate:right";

#[path = "../normalized_score.rs"]
mod normalized_score_support;
use normalized_score_support::normalized_score;

#[test]
fn common_backend_evidence_is_batch_owned_once_for_k_one_and_k_many() {
    for requested in [1, 2] {
        let backend = CandidateSelectionRepairBackend::new(ReportedPoolBackend {
            terminal: ReportedPoolTerminal::Started(ReportedStartedTerminal::Optimal),
        });
        let subproblem = candidate_subproblem().with_repair_pool(repair_pool_up_to(requested));

        let batch = backend.repair_batch(&subproblem);
        assert_eq!(batch.status(), RepairBatchStatus::Repaired);
        assert_eq!(
            batch
                .evidence()
                .iter()
                .filter(|evidence| is_backend_shape_or_work(evidence))
                .count(),
            1,
            "backend search work belongs to the batch exactly once for K={requested}"
        );
        let backend_slots = batch
            .evidence()
            .iter()
            .filter_map(|evidence| {
                if let RepairEvidence::Backend {
                    evidence:
                        BackendEvidence::CandidateSelectionSearchWork {
                            backend: evidence_backend,
                            ..
                        },
                } = evidence
                {
                    Some(*evidence_backend)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(
            backend_slots,
            vec![BackendSlot::new(102)],
            "backend identity evidence must occur exactly once for K={requested}"
        );
        for candidate in batch.candidates().expect("reported pool has candidates") {
            assert!(
                candidate
                    .evidence
                    .iter()
                    .all(|evidence| !is_backend_shape_or_work(evidence)),
                "common backend evidence must not be cloned into pool candidates"
            );
        }
    }
}

#[test]
fn backend_evidence_survives_every_non_repaired_terminal_status() {
    let cases = [
        (
            ReportedPoolTerminal::Started(ReportedStartedTerminal::Infeasible),
            RepairBatchStatus::Infeasible,
        ),
        (
            ReportedPoolTerminal::Started(ReportedStartedTerminal::Unknown),
            RepairBatchStatus::Timeout,
        ),
        (
            ReportedPoolTerminal::Unsupported("unsupported fixture"),
            RepairBatchStatus::Unsupported,
        ),
    ];
    for (terminal, expected_batch_status) in cases {
        let expected_search_work =
            usize::from(matches!(terminal, ReportedPoolTerminal::Started(_)));
        let backend = CandidateSelectionRepairBackend::new(ReportedPoolBackend { terminal });
        let batch = backend.repair_batch(&candidate_subproblem());

        assert_eq!(batch.status(), expected_batch_status);
        assert_eq!(
            batch
                .evidence()
                .iter()
                .filter(|evidence| is_backend_shape_or_work(evidence))
                .count(),
            expected_search_work,
            "only terminals that started search may retain work for {expected_batch_status:?}"
        );
    }
}

#[test]
fn batch_evidence_round_trips_as_backend_neutral_json() {
    let backend = CandidateSelectionRepairBackend::new(ReportedPoolBackend {
        terminal: ReportedPoolTerminal::Started(ReportedStartedTerminal::Unknown),
    });
    let batch = backend.repair_batch(&candidate_subproblem());
    let encoded = serde_json::to_value(&batch).expect("repair batch evidence serializes");
    let decoded: constraint_solver_core::RepairBatch =
        serde_json::from_value(encoded).expect("repair batch evidence deserializes");

    assert_eq!(decoded, batch);
    assert!(decoded.evidence().iter().any(|evidence| matches!(
        evidence,
        RepairEvidence::Backend {
            evidence: BackendEvidence::CandidateSelectionSearchWork { .. }
        }
    )));
}

#[test]
fn pre_search_failure_does_not_invent_search_work() {
    let backend = CandidateSelectionRepairBackend::new(ReportedPoolBackend {
        terminal: ReportedPoolTerminal::Unsupported("pre-search fixture"),
    });
    let batch = backend.repair_batch(&candidate_subproblem());

    assert!(!batch.evidence().iter().any(|evidence| matches!(
        evidence,
        RepairEvidence::Backend {
            evidence: BackendEvidence::CandidateSelectionSearchWork { .. }
        }
    )));
}

#[derive(Clone, Debug)]
struct ReportedPoolBackend {
    terminal: ReportedPoolTerminal,
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
enum ReportedPoolTerminal {
    Started(ReportedStartedTerminal),
    Unsupported(&'static str),
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
enum ReportedStartedTerminal {
    Optimal,
    Infeasible,
    Unknown,
}

const REPORTED_POOL_NAMESPACE: EvidenceNamespace =
    EvidenceNamespace::new("constraint-solver.test.reported-pool");

impl EvidenceContributor for ReportedPoolBackend {
    fn evidence_namespace(&self) -> EvidenceNamespace {
        REPORTED_POOL_NAMESPACE
    }

    fn contribute(&self) -> Result<EvidenceFragment, EvidenceError> {
        EvidenceFragment::new(REPORTED_POOL_NAMESPACE, 1, &self.terminal)
    }
}

impl CandidateSelectionBackend for ReportedPoolBackend {
    fn backend_slot(&self) -> BackendSlot {
        BackendSlot::new(102)
    }

    fn solve_request(
        &self,
        request: CandidateSelectionSolveRequest,
    ) -> constraint_solver_core::CandidateSelectionOutcome {
        let backend = self.backend_slot();
        let problem = request.model().problem().name.clone();
        let residual = CandidateSelectionResidualEvidence::none();
        match self.terminal {
            ReportedPoolTerminal::Unsupported(_reason) => {
                let cause = constraint_solver_core::CandidateSelectionTerminalCause::WorkNotStarted;
                let common = CandidateSelectionCommonEvidence::not_started()
                    .backend(backend)
                    .problem_shape(request.model().index().problem_shape())
                    .pool_request(request.pool())
                    .budget(request.budget())
                    .call();
                constraint_solver_core::CandidateSelectionOutcome::unsupported_from_common()
                    .problem(problem)
                    .common(common)
                    .cause(cause)
                    .call()
            }
            ReportedPoolTerminal::Started(terminal) => {
                let common = CandidateSelectionCommonEvidence::terminated_with_work()
                    .backend(backend)
                    .problem_shape(request.model().index().problem_shape())
                    .pool_request(request.pool())
                    .budget(request.budget())
                    .termination(CandidateSelectionSearchTermination::FrontierExhausted)
                    .work(
                        CandidateSelectionSearchWork::builder()
                            .decisions(1)
                            .completed_assignments(1)
                            .build(),
                    )
                    .call();
                reported_outcome(problem, common, residual, terminal)
            }
        }
    }
}

fn reported_solution() -> CandidateSelectionSolution {
    let mut assignment = CandidateSelectionAssignment::default();
    assignment.insert(EntityId::from(LEFT), EntityId::from(LEFT_CHOICE));
    assignment.insert(EntityId::from(RIGHT), EntityId::from(RIGHT_CHOICE));
    let schema = constraint_solver_core::ScoreSchema::new(
        "constraint-solver:test-reported-pool",
        1,
        ["violations", "cost"],
    )
    .unwrap_or_else(|_| std::process::abort());
    let score = constraint_solver_core::MultiLevelScore::from_values(schema, [0, 0])
        .unwrap_or_else(|_| std::process::abort());
    CandidateSelectionSolution {
        assignment,
        score,
        rank: 0,
    }
}

fn reported_outcome(
    problem: String,
    common: CandidateSelectionCommonEvidence,
    residual: CandidateSelectionResidualEvidence,
    terminal: ReportedStartedTerminal,
) -> constraint_solver_core::CandidateSelectionOutcome {
    match terminal {
        ReportedStartedTerminal::Optimal => {
            let solution = reported_solution();
            constraint_solver_core::CandidateSelectionOutcome::optimal_from_common()
                .problem(problem)
                .common(common)
                .residual_evidence(residual)
                .observed_solutions(1)
                .solutions(CandidateSelectionNonEmptySolutions::one(solution))
                .call()
        }
        ReportedStartedTerminal::Infeasible => {
            constraint_solver_core::CandidateSelectionOutcome::infeasible_from_common()
                .problem(problem)
                .common(common)
                .residual_evidence(residual)
                .call()
        }
        ReportedStartedTerminal::Unknown => {
            constraint_solver_core::CandidateSelectionOutcome::unknown_without_solution_from_common(
            )
            .problem(problem)
            .common(common)
            .residual_evidence(residual)
            .call()
        }
    }
}

const fn is_backend_shape_or_work(evidence: &RepairEvidence) -> bool {
    matches!(
        evidence,
        RepairEvidence::Backend {
            evidence: BackendEvidence::CandidateSelectionSearchWork { .. }
        }
    )
}

fn candidate_subproblem() -> constraint_solver_core::RepairSubproblem {
    extract_subproblem(
        "label-repair",
        vec![EntityId::from(LEFT), EntityId::from(RIGHT)],
        normalized_score(1, 0),
    )
    .with_mode(RepairMode::Feasibility)
    .with_budget(CpSolveBudget::assignment_limit(16))
    .with_model(RepairModel::CandidateSelection(
        CandidateSelectionProblem::new("label-placement-repair")
            .with_item(CandidateSelectionItem::new(
                LEFT,
                vec![CandidateSelectionCandidate::new(LEFT_CHOICE)],
            ))
            .with_item(CandidateSelectionItem::new(
                RIGHT,
                vec![CandidateSelectionCandidate::new(RIGHT_CHOICE)],
            )),
    ))
}

const fn repair_pool_up_to(max_candidate_count: usize) -> RepairPoolOptions {
    let requested_max = match NonZeroUsize::new(max_candidate_count) {
        Some(non_zero_max) => non_zero_max,
        None => NonZeroUsize::MIN,
    };
    RepairPoolOptions::up_to(requested_max)
}

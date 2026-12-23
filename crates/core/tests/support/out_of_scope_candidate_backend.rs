// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_core::{
    BackendSlot, CandidateSelectionAssignment, CandidateSelectionBackend,
    CandidateSelectionCommonEvidence, CandidateSelectionNonEmptySolutions,
    CandidateSelectionResidualEvidence, CandidateSelectionSearchTermination,
    CandidateSelectionSearchWork, CandidateSelectionSolveRequest, CpSolveBudget, EntityId,
};

#[derive(Clone, Debug)]
/// Fixture backend used to test assignment scoping.
pub struct OutOfScopeCandidateBackend;

#[cfg(feature = "diagnostics")]
const OUT_OF_SCOPE_NAMESPACE: constraint_solver_core::EvidenceNamespace =
    constraint_solver_core::EvidenceNamespace::new("constraint-solver.test.out-of-scope");

#[cfg(feature = "diagnostics")]
impl constraint_solver_core::EvidenceContributor for OutOfScopeCandidateBackend {
    fn evidence_namespace(&self) -> constraint_solver_core::EvidenceNamespace {
        OUT_OF_SCOPE_NAMESPACE
    }

    fn contribute(
        &self,
    ) -> Result<constraint_solver_core::EvidenceFragment, constraint_solver_core::EvidenceError>
    {
        constraint_solver_core::EvidenceFragment::new(
            OUT_OF_SCOPE_NAMESPACE,
            1,
            &self.capabilities(),
        )
    }
}

impl CandidateSelectionBackend for OutOfScopeCandidateBackend {
    fn backend_slot(&self) -> BackendSlot {
        BackendSlot::new(101)
    }

    fn solve_request(
        &self,
        request: CandidateSelectionSolveRequest,
    ) -> constraint_solver_core::CandidateSelectionOutcome {
        let problem = request.model().problem();
        let mut assignment = CandidateSelectionAssignment::default();
        assignment.insert(
            EntityId::from("label:left"),
            EntityId::from("candidate:left-ok"),
        );
        assignment.insert(
            EntityId::from("label:right"),
            EntityId::from("candidate:right-bad"),
        );
        let score = problem
            .score_assignment(&assignment)
            .unwrap_or_else(|_| std::process::abort());
        assignment.insert(
            EntityId::from("label:outside"),
            EntityId::from("candidate:outside-choice"),
        );
        let backend = self.backend_slot();
        let CpSolveBudget::AssignmentLimit(limit) = request.budget() else {
            std::process::abort();
        };
        let common = CandidateSelectionCommonEvidence::terminated_with_work()
            .backend(backend)
            .problem_shape(request.model().index().problem_shape())
            .pool_request(request.pool())
            .budget(request.budget())
            .termination(CandidateSelectionSearchTermination::AssignmentBudgetExhausted { limit })
            .work(
                CandidateSelectionSearchWork::builder()
                    .completed_assignments(1)
                    .build(),
            )
            .call();
        constraint_solver_core::CandidateSelectionOutcome::feasible_from_common()
            .problem(problem.name.as_str())
            .common(common)
            .residual_evidence(CandidateSelectionResidualEvidence::none())
            .observed_solutions(1)
            .solutions(CandidateSelectionNonEmptySolutions::one(
                constraint_solver_core::CandidateSelectionSolution {
                    assignment,
                    score,
                    rank: 0,
                },
            ))
            .call()
    }
}

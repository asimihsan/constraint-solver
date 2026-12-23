// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exhaustive candidate-selection backend used by proof fixtures.

use crate::{
    BackendCapabilities, BackendEvidence, BackendSlot, BackendTarget, BudgetKind,
    CandidateSelectionBackend, CandidateSelectionCommonEvidence, CandidateSelectionOutcome,
    CandidateSelectionSolveRequest, CandidateSelectionTerminalCause, CapabilityFeature,
    StatusFamily,
};

use super::exhaustive::ExhaustiveSelectionSearch;
use crate::candidate_selection::support::max_assignments_from_budget;

const BACKEND_SLOT: BackendSlot = BackendSlot::new(0);

/// Exhaustive candidate-selection backend for tiny proof fixtures.
#[derive(Clone, Debug, Default)]
pub struct SmallCandidateSelectionBackend;

#[cfg(feature = "diagnostics")]
const SMALL_BACKEND_NAMESPACE: crate::EvidenceNamespace =
    crate::EvidenceNamespace::new("constraint-solver.candidate-selection.small");

#[cfg(feature = "diagnostics")]
impl crate::EvidenceContributor for SmallCandidateSelectionBackend {
    fn evidence_namespace(&self) -> crate::EvidenceNamespace {
        SMALL_BACKEND_NAMESPACE
    }

    fn contribute(&self) -> Result<crate::EvidenceFragment, crate::EvidenceError> {
        crate::EvidenceFragment::new(SMALL_BACKEND_NAMESPACE, 1, &self.capabilities())
    }
}

impl CandidateSelectionBackend for SmallCandidateSelectionBackend {
    fn backend_slot(&self) -> BackendSlot {
        BACKEND_SLOT
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities::new(
            "small-candidate-selection",
            BackendTarget::CandidateSelection,
        )
        .with_features([
            CapabilityFeature::ExactOneChoices,
            CapabilityFeature::CandidateConflicts,
            CapabilityFeature::CandidateCosts,
            CapabilityFeature::CandidateTupleCosts,
            CapabilityFeature::NegativeCandidateCosts,
            CapabilityFeature::HardConstraints,
            CapabilityFeature::WeightedObjective,
            CapabilityFeature::DeterministicEvidence,
            CapabilityFeature::DeterministicLimits,
            CapabilityFeature::AssignmentCountEvidence,
        ])
        .with_budgets([BudgetKind::Unbounded, BudgetKind::AssignmentLimit])
        .with_status_families([
            StatusFamily::Optimal,
            StatusFamily::Feasible,
            StatusFamily::Infeasible,
            StatusFamily::Unknown,
            StatusFamily::Unsupported,
        ])
        .with_evidence([BackendEvidence::capability_claim(
            BACKEND_SLOT,
            BackendTarget::CandidateSelection,
        )])
        .with_adapter_limitation(crate::AdapterLimitation::UnsupportedTimeBudgets)
    }

    fn solve_request(&self, request: CandidateSelectionSolveRequest) -> CandidateSelectionOutcome {
        let budget = request.budget();
        let index = request.model().index();
        let parsed_budget = match max_assignments_from_budget(budget) {
            Ok(parsed_budget) => parsed_budget,
            Err(_reason) => {
                let cause = CandidateSelectionTerminalCause::UnsupportedBudget { budget };
                let common = CandidateSelectionCommonEvidence::not_started()
                    .backend(BACKEND_SLOT)
                    .problem_shape(index.problem_shape())
                    .pool_request(request.pool())
                    .budget(budget)
                    .call();
                return CandidateSelectionOutcome::unsupported_from_common()
                    .problem(index.problem().name.as_str())
                    .common(common)
                    .cause(cause)
                    .call();
            }
        };
        let mut search = ExhaustiveSelectionSearch::new(
            BACKEND_SLOT,
            index,
            parsed_budget.max_assignments,
            parsed_budget.budget,
            request.pool(),
        );
        search.enumerate(0);
        search.into_outcome()
    }
}

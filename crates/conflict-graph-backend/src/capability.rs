// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Static capability declaration for the propagation backend.

use constraint_solver_model::{
    AdapterLimitation, BackendCapabilities, BackendEvidence, BackendSlot, BackendTarget,
    BudgetKind, CapabilityFeature, StatusFamily,
};

/// Stable backend identifier.
pub const BACKEND_NAME: &str = "conflict-graph-candidate-selection";
/// Dense backend identity carried through warm search and evidence.
pub const BACKEND_SLOT: BackendSlot = BackendSlot::new(2);

/// Declared feature and budget vocabulary.
#[must_use]
pub fn capabilities() -> BackendCapabilities {
    BackendCapabilities::new(BACKEND_NAME, BackendTarget::CandidateSelection)
        .with_features([
            CapabilityFeature::ExactOneChoices,
            CapabilityFeature::CandidateConflicts,
            CapabilityFeature::HardConstraints,
            CapabilityFeature::WeightedObjective,
            CapabilityFeature::CandidateCosts,
            CapabilityFeature::CandidateTupleCosts,
            CapabilityFeature::DeterministicEvidence,
            CapabilityFeature::DeterministicLimits,
            CapabilityFeature::AssignmentCountEvidence,
        ])
        .with_budgets([
            BudgetKind::Unbounded,
            BudgetKind::AssignmentLimit,
            BudgetKind::SearchCycleLimit,
            BudgetKind::SplitSearchCycleLimit,
        ])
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
        .with_adapter_limitation(AdapterLimitation::UnsupportedTimeBudgets)
}

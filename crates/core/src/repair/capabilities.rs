// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "rustfmt rewrites pub(in super) to pub(super), while plain pub would leak helper functions"
)]

//! Machine-readable repair capability conversion and preflight support.

use crate::{
    BackendCapabilities, BackendEvidence, BackendTarget, BudgetKind, CapabilityFeature,
    CapabilityIssue, CapabilityIssueKind, ModelSupportReport, StatusFamily,
};
use constraint_solver_model::BackendSlot;

use super::{RepairCapabilities, RepairMode, RepairModel, RepairSubproblem};

pub(super) fn repair_backend_capabilities(
    backend_name: &str,
    backend_slot: BackendSlot,
    capabilities: RepairCapabilities,
    budgets: impl IntoIterator<Item = BudgetKind>,
    modes: impl IntoIterator<Item = CapabilityFeature>,
    statuses: impl IntoIterator<Item = StatusFamily>,
) -> BackendCapabilities {
    let mut features = modes.into_iter().collect::<Vec<_>>();
    if capabilities.finite_domain_variables {
        features.push(CapabilityFeature::FiniteDomainVariables);
    }
    if capabilities.candidate_selection_variables {
        features.push(CapabilityFeature::ExactOneChoices);
    }
    if capabilities.candidate_selection_variables && capabilities.hard_constraints {
        features.push(CapabilityFeature::CandidateConflicts);
    }
    if capabilities.hard_constraints {
        features.push(CapabilityFeature::HardConstraints);
    }
    if capabilities.weighted_objective {
        features.push(CapabilityFeature::WeightedObjective);
    }
    if capabilities.weighted_objective && capabilities.candidate_selection_variables {
        features.push(CapabilityFeature::CandidateCosts);
    }
    if capabilities.weighted_objective
        && capabilities.candidate_selection_variables
        && capabilities.candidate_tuple_costs
    {
        features.push(CapabilityFeature::CandidateTupleCosts);
    }
    if capabilities.assumptions {
        features.push(CapabilityFeature::Assumptions);
    }
    if capabilities.unsat_cores {
        features.push(CapabilityFeature::UnsatCores);
    }
    if capabilities.warm_starts {
        features.push(CapabilityFeature::WarmStarts);
    }
    if capabilities.evidence {
        features.push(CapabilityFeature::DeterministicEvidence);
    }
    if capabilities.deterministic_limits {
        features.push(CapabilityFeature::DeterministicLimits);
    }
    let result = BackendCapabilities::new(backend_name, BackendTarget::Repair)
        .with_features(features)
        .with_budgets(budgets)
        .with_status_families(statuses);
    result.with_evidence([BackendEvidence::capability_claim(
        backend_slot,
        BackendTarget::Repair,
    )])
}

pub(super) fn repair_support_report(
    backend_name: &str,
    capabilities: BackendCapabilities,
    subproblem: &RepairSubproblem,
) -> ModelSupportReport {
    let mut report = ModelSupportReport::new(
        backend_name,
        BackendTarget::Repair,
        &subproblem.name,
        subproblem.budget,
    );
    let mode_feature = repair_mode_feature(subproblem.mode);
    if !capabilities.supports_feature(mode_feature) {
        report.push_issue(CapabilityIssue::new(
            CapabilityIssueKind::UnsupportedFeature,
            format!(
                "backend {backend_name} does not support repair mode {:?}",
                subproblem.mode
            ),
            Some(mode_feature),
        ));
    }
    if let Some(RepairModel::CandidateSelection(problem)) = &subproblem.model {
        if !capabilities.supports_feature(CapabilityFeature::ExactOneChoices) {
            report.push_issue(CapabilityIssue::new(
                CapabilityIssueKind::UnsupportedFeature,
                format!(
                    "backend {backend_name} does not support candidate-selection repair models"
                ),
                Some(CapabilityFeature::ExactOneChoices),
            ));
        }
        if let Err(error) = problem.validate() {
            report.push_issue(CapabilityIssue::new(
                CapabilityIssueKind::InvalidModel,
                error.to_string(),
                Some(CapabilityFeature::ExactOneChoices),
            ));
        }
    }
    report.with_capabilities(&capabilities)
}

const fn repair_mode_feature(mode: RepairMode) -> CapabilityFeature {
    match mode {
        RepairMode::Feasibility => CapabilityFeature::RepairFeasibility,
        RepairMode::BoundedImprovement => CapabilityFeature::RepairBoundedImprovement,
        RepairMode::LocalOptimalityProof => CapabilityFeature::RepairLocalOptimalityProof,
    }
}

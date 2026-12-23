// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "rustfmt rewrites pub(in crate) to pub(crate), while plain pub would leak private-module helpers"
)]

use std::collections::BTreeMap;

use constraint_solver_core::{
    AdapterLimitation, BackendCapabilities, BackendEncodingKind, BackendEvidence, BackendTarget,
    BudgetKind, CapabilityFeature, CapabilityIssue, CapabilityIssueKind, CpModel, CpSolveBudget,
    EntityId, ModelSupportReport, StatusFamily,
};

use crate::exact_encoding::{
    ExactDomainEncodingIssue, analyze_exact_domain_encodings, analyze_exact_objective_limits,
    native_objective_domains,
};
use constraint_solver_core::BackendSlot;

pub(crate) fn pumpkin_exact_capabilities(backend_name: &str) -> BackendCapabilities {
    BackendCapabilities::new(backend_name, BackendTarget::FiniteDomainCp)
        .with_features([
            CapabilityFeature::FiniteDomainVariables,
            CapabilityFeature::SparseFiniteDomains,
            CapabilityFeature::AllDifferent,
            CapabilityFeature::EqualsConstant,
            CapabilityFeature::NotEqual,
            CapabilityFeature::MinimizeAbsObjective,
            CapabilityFeature::DenseFiniteDomainValueCodes,
            CapabilityFeature::HardConstraints,
            CapabilityFeature::WeightedObjective,
            CapabilityFeature::DeterministicEvidence,
            CapabilityFeature::DeterministicLimits,
        ])
        .with_budgets([
            BudgetKind::Unbounded,
            BudgetKind::SearchCycleLimit,
            BudgetKind::TimeLimit,
        ])
        .with_status_families(all_status_families())
        .with_evidence([BackendEvidence::capability_claim(
            super::candidate_selection::BACKEND_SLOT,
            BackendTarget::FiniteDomainCp,
        )])
        .with_adapter_limitation(AdapterLimitation::PumpkinFiniteDomainI32Encoding)
        .with_adapter_limitation(AdapterLimitation::PumpkinDenseValueCodeCardinalityLimit)
        .with_adapter_limitation(AdapterLimitation::PumpkinDenseValueCodeObjectiveEncoding)
        .with_adapter_limitation(AdapterLimitation::AssignmentCountUnavailable)
}

pub(crate) fn pumpkin_candidate_capabilities(backend_name: &str) -> BackendCapabilities {
    BackendCapabilities::new(backend_name, BackendTarget::CandidateSelection)
        .with_features([
            CapabilityFeature::ExactOneChoices,
            CapabilityFeature::CandidateConflicts,
            CapabilityFeature::CandidateCosts,
            CapabilityFeature::CandidateTupleCosts,
            CapabilityFeature::NegativeCandidateCosts,
            CapabilityFeature::DenseBackendOrdinals,
            CapabilityFeature::HardConstraints,
            CapabilityFeature::WeightedObjective,
            CapabilityFeature::DeterministicEvidence,
            CapabilityFeature::DeterministicLimits,
        ])
        .with_budgets([
            BudgetKind::Unbounded,
            BudgetKind::SearchCycleLimit,
            BudgetKind::TimeLimit,
        ])
        .with_status_families(all_status_families())
        .with_evidence([BackendEvidence::capability_claim(
            super::candidate_selection::BACKEND_SLOT,
            BackendTarget::CandidateSelection,
        )])
        .with_adapter_limitation(AdapterLimitation::PumpkinCandidateI32Encoding)
        .with_adapter_limitation(AdapterLimitation::PumpkinCandidateTupleCostEncoding)
        .with_adapter_limitation(AdapterLimitation::AssignmentCountUnavailable)
}

pub(crate) fn pumpkin_exact_support_report(
    backend_name: &str,
    capabilities: &BackendCapabilities,
    model: &CpModel,
    budget: CpSolveBudget,
) -> ModelSupportReport {
    let mut report = ModelSupportReport::new(
        backend_name,
        BackendTarget::FiniteDomainCp,
        &model.name,
        budget,
    );
    if let Err(error) = model.validate() {
        report.push_issue(CapabilityIssue::new(
            CapabilityIssueKind::InvalidModel,
            error.to_string(),
            None,
        ));
    } else {
        report.require_features(capabilities, model.required_features());
        validate_exact_adapter_limits(model, &mut report, super::candidate_selection::BACKEND_SLOT);
    }
    finish_support_report(capabilities, report)
}

fn finish_support_report(
    capabilities: &BackendCapabilities,
    report: ModelSupportReport,
) -> ModelSupportReport {
    report.with_capabilities(capabilities)
}

fn validate_exact_adapter_limits(
    model: &CpModel,
    report: &mut ModelSupportReport,
    backend: BackendSlot,
) {
    let domain_analysis = analyze_exact_domain_encodings(model);
    report.push_evidence(BackendEvidence::EncodingKind {
        backend,
        kind: if domain_analysis.uses_dense_value_codes {
            BackendEncodingKind::DenseValueCodes
        } else {
            BackendEncodingKind::NativeI32
        },
    });
    let has_dense_objective_issue = domain_analysis.issues.iter().any(|issue| {
        matches!(
            issue,
            ExactDomainEncodingIssue::DenseObjectiveUnsupported { .. }
        )
    });
    for issue in domain_analysis.issues {
        match issue {
            ExactDomainEncodingIssue::DenseCardinalityOutOfRange { .. } => push_adapter_issue(
                report,
                issue.message(),
                CapabilityFeature::FiniteDomainVariables,
                AdapterLimitation::PumpkinDenseValueCodeCardinalityLimit,
            ),
            ExactDomainEncodingIssue::DenseObjectiveUnsupported { .. } => push_adapter_issue(
                report,
                issue.message(),
                CapabilityFeature::MinimizeAbsObjective,
                AdapterLimitation::PumpkinDenseValueCodeObjectiveEncoding,
            ),
        }
    }
    if !has_dense_objective_issue && !model.objective_terms.is_empty() {
        validate_exact_objective_limits(
            model,
            &native_objective_domains(&domain_analysis.variables),
            report,
        );
    }
}

fn validate_exact_objective_limits(
    model: &CpModel,
    domains: &BTreeMap<EntityId, Vec<i32>>,
    report: &mut ModelSupportReport,
) {
    let analysis = analyze_exact_objective_limits(model, domains);
    for issue in analysis.issues {
        push_adapter_issue(
            report,
            issue.message(),
            CapabilityFeature::MinimizeAbsObjective,
            AdapterLimitation::PumpkinFiniteDomainI32Encoding,
        );
    }
}

fn push_adapter_issue(
    report: &mut ModelSupportReport,
    message: impl Into<String>,
    feature: CapabilityFeature,
    limitation: AdapterLimitation,
) {
    report.push_issue(CapabilityIssue::adapter_limitation(
        message,
        Some(feature),
        limitation,
    ));
}

const fn all_status_families() -> [StatusFamily; 5] {
    [
        StatusFamily::Optimal,
        StatusFamily::Feasible,
        StatusFamily::Infeasible,
        StatusFamily::Unknown,
        StatusFamily::Unsupported,
    ]
}

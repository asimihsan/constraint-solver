// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, you can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Typed capability diagnostics.

use serde::{Deserialize, Serialize};

use crate::{BackendEvidence, CpSolveBudget};

use super::{
    AdapterLimitation, BudgetKind, CandidateSelectionDomainWidth, CapabilityFeature,
    CapabilityIssueKind,
};

/// One machine-readable capability diagnostic.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct CapabilityIssue {
    /// Diagnostic kind.
    pub kind: CapabilityIssueKind,
    /// Human-readable diagnostic message.
    pub message: String,
    /// Feature involved in the diagnostic when one applies.
    pub feature: Option<CapabilityFeature>,
    /// Adapter limitation involved in the diagnostic when one applies.
    pub adapter_limitation: Option<AdapterLimitation>,
    /// Backend evidence for this diagnostic.
    pub evidence: Vec<BackendEvidence>,
}

impl CapabilityIssue {
    /// Creates a capability diagnostic.
    #[must_use]
    pub fn new(
        kind: CapabilityIssueKind,
        message: impl Into<String>,
        feature: Option<CapabilityFeature>,
    ) -> Self {
        Self {
            kind,
            message: message.into(),
            feature,
            adapter_limitation: None,
            evidence: Vec::new(),
        }
    }

    /// Creates a deterministic adapter-limitation diagnostic.
    #[must_use]
    pub fn adapter_limitation(
        message: impl Into<String>,
        feature: Option<CapabilityFeature>,
        limitation: AdapterLimitation,
    ) -> Self {
        Self {
            kind: CapabilityIssueKind::AdapterLimitation,
            message: message.into(),
            feature,
            adapter_limitation: Some(limitation),
            evidence: Vec::new(),
        }
    }

    /// Creates a local-domain-width limitation with its typed operands.
    #[must_use]
    pub fn candidate_selection_domain_width(
        backend: crate::BackendSlot,
        message: impl Into<String>,
        feature: Option<CapabilityFeature>,
        width: CandidateSelectionDomainWidth,
    ) -> Self {
        Self {
            kind: CapabilityIssueKind::AdapterLimitation,
            message: message.into(),
            feature,
            adapter_limitation: Some(AdapterLimitation::CandidateSelectionLocalDomainWidthLimit),
            evidence: vec![BackendEvidence::CandidateSelectionDomainWidth {
                backend,
                limit: width,
            }],
        }
    }

    /// Adds deterministic evidence to the diagnostic.
    #[must_use]
    pub fn with_evidence(mut self, evidence: BackendEvidence) -> Self {
        self.evidence.push(evidence);
        self
    }

    /// Creates a deterministic unsupported-budget diagnostic.
    #[must_use]
    pub fn unsupported_budget(backend_name: &str, budget: CpSolveBudget) -> Self {
        Self::new(
            CapabilityIssueKind::UnsupportedBudget,
            format!(
                "backend {backend_name} does not support {:?} budget",
                BudgetKind::from_budget(budget)
            ),
            None,
        )
    }
}

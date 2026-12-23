// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Public lowering reports and diagnostics.

use serde::{Deserialize, Serialize};

use crate::{CandidateSelectionProblem, CpModel, EntityId};

use super::maps::ModelSourceId;
use super::numeric::NumericEncodingEvidence;

/// Lowering target family for a normalized model.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum LoweringTarget {
    /// Existing portable finite-domain CP model.
    FiniteDomainCp,
    /// Existing exact-one candidate-selection problem.
    CandidateSelection,
}

impl LoweringTarget {
    /// Stable diagnostic label for the lowering target.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::FiniteDomainCp => "finite-domain-cp",
            Self::CandidateSelection => "candidate-selection",
        }
    }
}

/// Backend-neutral typed evidence emitted by successful model lowering.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum LoweringEvidence {
    /// A normalized IR was lowered to a target family.
    Lowered {
        /// Lowering target family.
        target: LoweringTarget,
    },
    /// A domain measurement was explicitly encoded before lowering.
    NumericEncoded {
        /// Structured encoding evidence.
        evidence: NumericEncodingEvidence,
    },
}

impl LoweringEvidence {
    /// Stable text label for human-readable reports and set membership checks.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Lowered { target } => format!("lowering:{}", target.label()),
            Self::NumericEncoded { evidence } => format!(
                "numeric-encoding:{}:{}:{}",
                evidence.encoding, evidence.source_id, evidence.encoded
            ),
        }
    }
}

/// Machine-readable lowering issue kind.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum LoweringDiagnosticKind {
    /// The source `ModelIr` is invalid.
    InvalidModel,
    /// A feature is not supported by the selected lowering target.
    UnsupportedFeature,
    /// The model mixes families that cannot lower to the selected target.
    UnsupportedMixedModel,
    /// Lowering would silently drop information.
    LossyConversion,
    /// A bounded domain cannot be safely materialized into the existing target.
    UnsafeDomainMaterialization,
}

/// Deterministic diagnostic emitted by model lowering.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct LoweringDiagnostic {
    /// Machine-readable issue kind.
    pub kind: LoweringDiagnosticKind,
    /// Stable human-readable diagnostic text.
    pub message: String,
    /// Source IDs associated with this issue when provenance is available.
    pub source_ids: Vec<ModelSourceId>,
    /// Model entity IDs associated with this issue.
    pub entity_ids: Vec<EntityId>,
}

impl LoweringDiagnostic {
    pub(in crate::model) fn new(
        kind: LoweringDiagnosticKind,
        message: impl Into<String>,
        source_ids: Vec<ModelSourceId>,
        entity_ids: Vec<EntityId>,
    ) -> Self {
        Self {
            kind,
            message: message.into(),
            source_ids,
            entity_ids,
        }
    }
}

/// Error returned when a model cannot lower to a requested target.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error(
    "{model} cannot lower to {target:?}: {count} diagnostic(s)",
    count = diagnostics.len()
)]
pub struct UnsupportedLowering {
    /// Source model name.
    pub model: String,
    /// Requested target family.
    pub target: LoweringTarget,
    /// Deterministic lowering diagnostics.
    pub diagnostics: Vec<LoweringDiagnostic>,
}

/// Successful finite-domain CP lowering result.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CpLowering {
    /// Lowered backend-facing model.
    pub model: CpModel,
    /// Deterministic lowering evidence.
    pub report: CpLoweringReport,
}

/// Successful candidate-selection lowering result.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CandidateSelectionLowering {
    /// Lowered backend-facing problem.
    pub problem: CandidateSelectionProblem,
    /// Deterministic lowering evidence.
    pub report: CandidateSelectionLoweringReport,
}

/// Evidence for a successful finite-domain CP lowering.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CpLoweringReport {
    /// Source model name.
    pub source_model: String,
    /// Lowering target.
    pub target: LoweringTarget,
    /// Number of variables emitted.
    pub variable_count: usize,
    /// Number of hard constraints emitted.
    pub constraint_count: usize,
    /// Number of objective terms emitted.
    pub objective_term_count: usize,
    /// Backend-neutral typed lowering evidence.
    pub evidence: Vec<LoweringEvidence>,
}

/// Evidence for a successful candidate-selection lowering.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CandidateSelectionLoweringReport {
    /// Source model name.
    pub source_model: String,
    /// Lowering target.
    pub target: LoweringTarget,
    /// Number of choice items emitted.
    pub item_count: usize,
    /// Number of hard conflicts emitted.
    pub conflict_count: usize,
    /// Number of soft costs emitted.
    pub cost_count: usize,
    /// Number of soft tuple costs emitted.
    pub tuple_cost_count: usize,
    /// Backend-neutral typed lowering evidence.
    pub evidence: Vec<LoweringEvidence>,
}

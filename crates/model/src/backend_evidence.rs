// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Typed evidence emitted by backend capability and solve reports.

use serde::{Deserialize, Serialize};

pub use crate::candidate_selection_search_work::{
    CandidateSelectionSearchWork, CandidateSelectionSearchWorkCounter,
    CandidateSelectionSearchWorkError,
};
use crate::{
    CandidateSelectionDomainWidth, CandidateSelectionProblemShape,
    CandidateSelectionRetainedContradiction, CandidateSelectionTerminationDisposition,
    CpSolveBudget, SolveBudgetScope, capabilities::BackendTarget,
};

#[path = "backend_failure_cause.rs"]
mod failure_cause;
pub use failure_cause::{
    CandidateSelectionOutcomeProjectionCause, CandidateSelectionPreparationCause,
    CandidateSelectionRestorationCause, CandidateSelectionRestorationObservation,
    CandidateSelectionSearchCause, CandidateSelectionSearchInvariant,
};

/// Dense identity for a registered backend.
///
/// The slot is the backend identity carried through dispatch and hot evidence
/// paths. Human-readable names are deliberately kept out of this value; each
/// owning backend resolves its slot at the presentation boundary.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct BackendSlot(u32);

impl BackendSlot {
    /// Creates a slot from a dense registry ordinal.
    #[must_use]
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    /// Returns the dense registry ordinal.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl std::fmt::Display for BackendSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Count-like backend encoding metric.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum BackendEncodingMetric {
    /// Number of finite-domain variables encoded.
    Variables,
    /// Number of finite-domain constraints encoded.
    Constraints,
    /// Number of candidate-selection items encoded.
    Items,
    /// Number of candidate-selection conflicts encoded.
    Conflicts,
    /// Number of candidate-selection candidates encoded.
    Candidates,
    /// Number of candidate-selection costs encoded.
    Costs,
    /// Number of candidate-selection tuple costs encoded.
    TupleCosts,
}

impl BackendEncodingMetric {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Variables => "variables",
            Self::Constraints => "constraints",
            Self::Items => "items",
            Self::Conflicts => "conflicts",
            Self::Candidates => "candidates",
            Self::Costs => "costs",
            Self::TupleCosts => "tuple-costs",
        }
    }
}

/// Backend encoding family evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum BackendEncodingKind {
    /// Finite-domain values were encoded directly as native backend `i32` values.
    NativeI32,
    /// Finite-domain public values were encoded as dense backend-local value codes.
    DenseValueCodes,
    /// Candidate choices were encoded as dense backend ordinals.
    DenseOrdinals,
}

impl BackendEncodingKind {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::NativeI32 => "native-i32",
            Self::DenseValueCodes => "dense-value-codes",
            Self::DenseOrdinals => "dense-ordinals",
        }
    }
}

/// Proof state for deterministic candidate-selection tie canonicalization.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CandidateSelectionCanonicalizationState {
    /// The semantic optimum and every public-ID tie-break level were proven.
    Complete,
    /// The semantic objective could not be proven optimal within the budget.
    PrimaryIncomplete,
    /// A public-ID tie-break level could not be proven within the budget.
    TieBreakIncomplete,
    /// A proven feasible prefix became infeasible, indicating a backend defect.
    BackendInconsistent,
}

/// Lifecycle phase in which a candidate-selection backend failed closed.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CandidateSelectionBackendFailurePhase {
    /// Validated model preparation or lowering.
    Preparation,
    /// Reversible propagation or search traversal.
    Search,
    /// Public report construction or terminal mapping.
    Report,
}

impl CandidateSelectionCanonicalizationState {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::PrimaryIncomplete => "primary-incomplete",
            Self::TieBreakIncomplete => "tie-break-incomplete",
            Self::BackendInconsistent => "backend-inconsistent",
        }
    }
}

/// Typed evidence emitted by backend capability, support, and solve reports.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum BackendEvidence {
    /// Backend declared capabilities for a target family.
    CapabilityClaim {
        /// Stable backend name.
        backend: BackendSlot,
        /// Backend target family.
        target: BackendTarget,
    },
    /// Budget accepted by a backend solve.
    SolveBudget {
        /// Requested solve budget.
        budget: CpSolveBudget,
    },
    /// Scope at which the accepted solve budget is applied.
    SolveBudgetScope {
        /// Requested budget scope.
        scope: SolveBudgetScope,
    },
    /// Number of complete assignments a backend visited.
    AssignmentsVisited {
        /// Stable backend name.
        backend: BackendSlot,
        /// Complete assignments visited.
        count: u64,
    },
    /// Backend cannot report assignment visits.
    AssignmentsVisitedUnavailable {
        /// Stable backend name.
        backend: BackendSlot,
    },
    /// Numeric backend encoding metric.
    EncodingMetric {
        /// Stable backend name.
        backend: BackendSlot,
        /// Metric family.
        metric: BackendEncodingMetric,
        /// Metric count.
        count: usize,
    },
    /// Deterministic structural shape of the candidate-selection problem.
    CandidateSelectionProblemShape {
        /// Stable backend name.
        backend: BackendSlot,
        /// Validated problem shape.
        shape: CandidateSelectionProblemShape,
    },
    /// Complete bounded candidate-pool request used by the terminal.
    CandidateSelectionPoolRequest {
        /// Stable backend name.
        backend: BackendSlot,
        /// Capacity and equal-score retention policy.
        request: crate::CandidateSelectionPoolRequest,
    },
    /// Independent supported-search termination lifecycle.
    CandidateSelectionSearchTermination {
        /// Stable backend identity carrying the request.
        backend: BackendSlot,
        /// Search-start/termination disposition.
        disposition: CandidateSelectionTerminationDisposition,
    },
    /// Bounded retained logical contradiction, independent from termination.
    CandidateSelectionRetainedContradiction {
        /// Stable backend identity carrying the request.
        backend: BackendSlot,
        /// One replayable witness or an explicit absence reason.
        retained: CandidateSelectionRetainedContradiction,
    },
    /// Deterministic search-work counters for a candidate-selection traversal.
    CandidateSelectionSearchWork {
        /// Stable backend name.
        backend: BackendSlot,
        /// Exact checked counters.
        work: CandidateSelectionSearchWork,
    },
    /// Candidate-selection search did not start for a typed terminal cause.
    CandidateSelectionSearchWorkNotStarted {
        /// Stable backend identity.
        backend: BackendSlot,
    },
    /// Backend completed candidate-selection search without portable work counters.
    CandidateSelectionSearchWorkUnavailable {
        /// Stable backend identity.
        backend: BackendSlot,
    },
    /// Operand-bearing cause for a backend failure.
    CandidateSelectionBackendFailureCause {
        /// Stable backend name.
        backend: BackendSlot,
        /// Lifecycle phase that detected the failure.
        phase: CandidateSelectionBackendFailurePhase,
        /// Structured cause and operands.
        cause: CandidateSelectionSearchCause,
    },
    /// Typed terminal cause retained alongside common shape/budget/work
    /// evidence for unsupported or invalid requests.
    CandidateSelectionTerminalCause {
        /// Stable backend identity.
        backend: BackendSlot,
        /// Typed cause and its operands.
        cause: CandidateSelectionTerminalCause,
    },
    /// Typed local-domain-width operands for candidate-selection adapters.
    CandidateSelectionDomainWidth {
        /// Stable backend or adapter name.
        backend: BackendSlot,
        /// Public item whose local domain exceeded the backend limit.
        limit: CandidateSelectionDomainWidth,
    },
    /// Whether a backend objective was encoded.
    ObjectivePresence {
        /// Stable backend name.
        backend: BackendSlot,
        /// Whether an objective was encoded.
        present: bool,
    },
    /// Backend encoding family.
    EncodingKind {
        /// Stable backend name.
        backend: BackendSlot,
        /// Encoding family.
        kind: BackendEncodingKind,
    },
    /// Proof progress for canonical public-ID candidate-selection ties.
    CandidateSelectionCanonicalization {
        /// Stable backend name.
        backend: BackendSlot,
        /// Terminal proof state.
        state: CandidateSelectionCanonicalizationState,
        /// Number of public-ID decision levels proven and fixed.
        completed_levels: usize,
        /// Total number of public-ID decision levels.
        total_levels: usize,
        /// Number of semantic-objective optimization subsolves issued.
        semantic_subsolves: usize,
        /// Number of public-ID tie-break optimization subsolves issued.
        tie_break_subsolves: usize,
    },
    /// Objective weights were quantized to fit the backend's integer encoding.
    ///
    /// Absent means the objective was encoded exactly. Present means the
    /// backend solved a rounded objective whose worst-case absolute error is
    /// `absolute_error_bound`, in the caller's own objective units
    /// (Michiels, Aarts & Korst, *Theoretical Aspects of Local Search* 2007,
    /// Sec. 5.4.3). A caller that cannot accept an approximate objective must
    /// reject on this evidence rather than on a silent difference in results.
    ObjectiveWeightQuantization {
        /// Stable backend name.
        backend: BackendSlot,
        /// Divisor applied to every objective weight; always greater than one.
        weight_quantum: i64,
        /// Worst-case absolute objective error in the caller's units.
        absolute_error_bound: i64,
    },
    /// Backend-specific diagnostic evidence not yet promoted to a structured variant.
    BackendDiagnostic {
        /// Stable backend identity.
        backend: BackendSlot,
        /// Operand-bearing diagnostic classification.
        cause: BackendDiagnosticCause,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BackendEvidenceIdentity {
    Global,
    Backend(BackendSlot),
}

/// Typed backend diagnostic classification retained in evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum BackendDiagnosticCause {
    /// Translation rejected a model before search started.
    TranslationUnsupported {
        /// Phase that rejected the model.
        phase: BackendDiagnosticPhase,
    },
    /// Translation proved the model infeasible before search started.
    TranslationInfeasible {
        /// Phase that proved infeasibility.
        phase: BackendDiagnosticPhase,
    },
    /// A solved assignment could not be decoded or scored.
    AssignmentUnsupported {
        /// Phase that rejected the assignment.
        phase: BackendDiagnosticPhase,
    },
}

/// Typed phase operand for backend diagnostics.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum BackendDiagnosticPhase {
    /// Exact finite-domain model translation.
    ExactTranslation,
    /// Exact assignment decoding or scoring.
    ExactAssignment,
    /// Candidate-selection model translation.
    CandidateSelectionTranslation,
    /// Candidate-selection assignment exclusion.
    CandidateSelectionExclusion,
    /// Candidate-selection canonicalization.
    CandidateSelectionCanonicalization,
}

impl BackendEvidence {
    /// Returns declared objective quantization operands when this is that evidence family.
    #[must_use]
    pub const fn objective_weight_quantization(&self) -> Option<(i64, i64)> {
        if let Self::ObjectiveWeightQuantization {
            weight_quantum,
            absolute_error_bound,
            ..
        } = self
        {
            Some((*weight_quantum, *absolute_error_bound))
        } else {
            None
        }
    }

    /// Returns retained candidate contradiction evidence when this is that family.
    #[must_use]
    pub const fn candidate_selection_retained_contradiction(
        &self,
    ) -> Option<&CandidateSelectionRetainedContradiction> {
        if let Self::CandidateSelectionRetainedContradiction { retained, .. } = self {
            Some(retained)
        } else {
            None
        }
    }

    pub(crate) const fn identity(&self) -> BackendEvidenceIdentity {
        match self {
            Self::SolveBudget { .. } | Self::SolveBudgetScope { .. } => {
                BackendEvidenceIdentity::Global
            }
            Self::CapabilityClaim { backend, .. }
            | Self::AssignmentsVisited { backend, .. }
            | Self::AssignmentsVisitedUnavailable { backend }
            | Self::EncodingMetric { backend, .. }
            | Self::CandidateSelectionProblemShape { backend, .. }
            | Self::CandidateSelectionPoolRequest { backend, .. }
            | Self::CandidateSelectionSearchTermination { backend, .. }
            | Self::CandidateSelectionRetainedContradiction { backend, .. }
            | Self::CandidateSelectionSearchWork { backend, .. }
            | Self::CandidateSelectionSearchWorkNotStarted { backend }
            | Self::CandidateSelectionSearchWorkUnavailable { backend }
            | Self::CandidateSelectionBackendFailureCause { backend, .. }
            | Self::CandidateSelectionTerminalCause { backend, .. }
            | Self::CandidateSelectionDomainWidth { backend, .. }
            | Self::ObjectivePresence { backend, .. }
            | Self::EncodingKind { backend, .. }
            | Self::CandidateSelectionCanonicalization { backend, .. }
            | Self::ObjectiveWeightQuantization { backend, .. }
            | Self::BackendDiagnostic { backend, .. } => BackendEvidenceIdentity::Backend(*backend),
        }
    }

    pub(crate) const fn is_candidate_selection_terminal_cause(&self) -> bool {
        matches!(self, Self::CandidateSelectionTerminalCause { .. })
    }

    /// Consumes this value as a candidate-selection terminal cause when it is one.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "variant-owned classification keeps new evidence variants localized here"
    )]
    pub fn into_candidate_selection_terminal_cause(
        self,
    ) -> Result<(BackendSlot, CandidateSelectionTerminalCause), Box<Self>> {
        match self {
            Self::CandidateSelectionTerminalCause { backend, cause } => Ok((backend, cause)),
            other => Err(Box::new(other)),
        }
    }

    /// Creates a capability-claim evidence value.
    #[must_use]
    pub const fn capability_claim(backend: BackendSlot, target: BackendTarget) -> Self {
        Self::CapabilityClaim { backend, target }
    }

    /// Creates backend-specific diagnostic evidence.
    #[must_use]
    pub const fn backend_diagnostic(backend: BackendSlot, cause: BackendDiagnosticCause) -> Self {
        Self::BackendDiagnostic { backend, cause }
    }

    /// Stable text label for human-readable reports and set membership checks.
    #[must_use]
    pub fn label(&self) -> String {
        labels::label(self)
    }
}

#[path = "backend_evidence_candidate.rs"]
mod candidate_selection;
#[path = "backend_evidence_labels.rs"]
mod labels;
pub(crate) use candidate_selection::CandidateSelectionCommonEvidenceField;
#[path = "backend_terminal_cause.rs"]
mod terminal_cause;
pub use terminal_cause::{
    CandidateSelectionObjectiveEncodingCause, CandidateSelectionTerminalCause,
    PortableRankOverflowOperands,
};

#[cfg(test)]
#[path = "backend_evidence_tests.rs"]
mod tests;

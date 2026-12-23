// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Machine-readable backend capability and preflight support reports.

use serde::{Deserialize, Serialize};

#[path = "candidate_selection_capability.rs"]
mod candidate_selection_capability;
#[path = "capability_issue.rs"]
mod capability_issue;

use crate::{BackendEvidence, CpSolveBudget};

pub use candidate_selection_capability::CandidateSelectionDomainWidth;
pub use capability_issue::CapabilityIssue;

/// Backend-facing model family a capability report describes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum BackendTarget {
    /// Portable finite-domain CP models.
    FiniteDomainCp,
    /// Exact-one candidate-selection models.
    CandidateSelection,
    /// Bounded repair subproblems.
    Repair,
}

impl BackendTarget {
    /// Stable diagnostic label for this backend target.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::FiniteDomainCp => "finite-domain-cp",
            Self::CandidateSelection => "candidate-selection",
            Self::Repair => "repair",
        }
    }
}

/// Portable feature a backend may claim support for.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CapabilityFeature {
    /// Finite-domain integer variables.
    FiniteDomainVariables,
    /// Sparse finite domains.
    SparseFiniteDomains,
    /// All-different hard constraints.
    AllDifferent,
    /// Variable equals constant constraints.
    EqualsConstant,
    /// Variable not-equal constraints.
    NotEqual,
    /// Minimize absolute distance objective terms.
    MinimizeAbsObjective,
    /// Exact-one candidate choices.
    ExactOneChoices,
    /// Hard candidate-pair conflicts.
    CandidateConflicts,
    /// Weighted candidate costs.
    CandidateCosts,
    /// Weighted soft costs on selected candidate tuples.
    CandidateTupleCosts,
    /// Negative candidate cost values.
    NegativeCandidateCosts,
    /// Dense backend ordinals hidden behind public IDs.
    DenseBackendOrdinals,
    /// Dense backend-local value codes hidden behind public finite-domain values.
    DenseFiniteDomainValueCodes,
    /// Hard repair constraints.
    HardConstraints,
    /// Weighted repair objectives.
    WeightedObjective,
    /// Repair assumptions.
    Assumptions,
    /// Repair unsat cores.
    UnsatCores,
    /// Repair warm starts.
    WarmStarts,
    /// Deterministic backend evidence strings.
    DeterministicEvidence,
    /// Deterministic limit controls.
    DeterministicLimits,
    /// Complete-assignment count evidence.
    AssignmentCountEvidence,
    /// Feasibility repair mode.
    RepairFeasibility,
    /// Bounded-improvement repair mode.
    RepairBoundedImprovement,
    /// Local-optimality proof repair mode.
    RepairLocalOptimalityProof,
}

/// Budget family a backend may support before solving.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum BudgetKind {
    /// Run until the backend reaches a terminal result.
    Unbounded,
    /// Complete-assignment count limit.
    AssignmentLimit,
    /// One deterministic solver search-loop poll limit over both kinds of
    /// cycle together.
    SearchCycleLimit,
    /// Independent poll limits for branching and propagation cycles.
    ///
    /// A separate family because a backend can genuinely support one and not
    /// the other: a solver whose termination hook is a single counter cannot
    /// distinguish the two kinds, so advertising the total and the split as one
    /// family would let preflight report a request supported that the solve
    /// then rejects.
    SplitSearchCycleLimit,
    /// Wall-clock time limit.
    TimeLimit,
}

impl BudgetKind {
    /// Returns the budget family for a concrete solve budget.
    #[must_use]
    pub const fn from_budget(budget: CpSolveBudget) -> Self {
        match budget {
            CpSolveBudget::Unbounded => Self::Unbounded,
            CpSolveBudget::AssignmentLimit(_) => Self::AssignmentLimit,
            CpSolveBudget::SearchCycleLimit(crate::SearchCycleLimits::Total(_)) => {
                Self::SearchCycleLimit
            }
            CpSolveBudget::SearchCycleLimit(crate::SearchCycleLimits::Split { .. }) => {
                Self::SplitSearchCycleLimit
            }
            CpSolveBudget::TimeLimit(_) => Self::TimeLimit,
        }
    }
}

/// Runtime status family a backend may return from solve reports.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum StatusFamily {
    /// Proven optimal result family.
    Optimal,
    /// Feasible but unproven result family.
    Feasible,
    /// Proven infeasible result family.
    Infeasible,
    /// Budget-limited or otherwise unknown result family.
    Unknown,
    /// Unsupported model or request family.
    Unsupported,
}

/// Kind of preflight support diagnostic.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CapabilityIssueKind {
    /// The model is structurally invalid.
    InvalidModel,
    /// A model feature is outside the backend contract.
    UnsupportedFeature,
    /// The requested budget is outside the backend contract.
    UnsupportedBudget,
    /// The requested evidence cannot be reported by the backend.
    UnsupportedEvidence,
    /// Lowering would lose model semantics.
    LossyLowering,
    /// The adapter cannot safely translate this otherwise portable shape.
    AdapterLimitation,
    /// The backend is not available in the current environment.
    BackendUnavailable,
}

/// Known adapter limitation that is independent from a single support request.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum AdapterLimitation {
    /// Backend capabilities were not declared.
    UndeclaredCapabilities,
    /// Backend does not support wall-clock time budgets.
    UnsupportedTimeBudgets,
    /// Backend cannot report complete-assignment counts.
    AssignmentCountUnavailable,
    /// Candidate-selection repair adapter requires a candidate-selection model.
    CandidateSelectionRepairModelRequired,
    /// Repair model contains an item outside the selected free-entity scope.
    RepairItemOutsideNeighborhood,
    /// Lowering would require materializing a domain that is unsafe for the backend target.
    UnsafeDomainMaterialization,
    /// Pumpkin finite-domain encoding requires i32-compatible values and bounds.
    PumpkinFiniteDomainI32Encoding,
    /// Pumpkin dense finite-domain value-code encoding requires an i32-compatible cardinality.
    PumpkinDenseValueCodeCardinalityLimit,
    /// Pumpkin dense finite-domain value-code encoding cannot yet preserve objective distance semantics.
    PumpkinDenseValueCodeObjectiveEncoding,
    /// Pumpkin candidate-selection encoding requires i32-compatible ordinals and bounds.
    PumpkinCandidateI32Encoding,
    /// Pumpkin candidate-selection encoding requires bounded tuple cost tables.
    PumpkinCandidateTupleCostEncoding,
    /// Specialized candidate-selection backends impose a local domain-width
    /// limit; the concrete item and observed width belong to the typed issue
    /// produced by that backend.
    CandidateSelectionLocalDomainWidthLimit,
}

impl AdapterLimitation {
    /// Stable text label for human-readable reports and set membership checks.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::UndeclaredCapabilities => "capabilities:undeclared",
            Self::UnsupportedTimeBudgets => "time-budgets-unsupported",
            Self::AssignmentCountUnavailable => "assignment-count-unavailable",
            Self::CandidateSelectionRepairModelRequired => {
                "candidate-selection-repair:model-required"
            }
            Self::RepairItemOutsideNeighborhood => "repair:item-outside-neighborhood",
            Self::UnsafeDomainMaterialization => "lowering:unsafe-domain-materialization",
            Self::PumpkinFiniteDomainI32Encoding => "pumpkin:finite-domain:i32-encoding",
            Self::PumpkinDenseValueCodeCardinalityLimit => {
                "pumpkin:finite-domain:dense-value-code-cardinality"
            }
            Self::PumpkinDenseValueCodeObjectiveEncoding => {
                "pumpkin:finite-domain:dense-value-code-objective"
            }
            Self::PumpkinCandidateI32Encoding => "pumpkin:candidate-selection:i32-encoding",
            Self::PumpkinCandidateTupleCostEncoding => {
                "pumpkin:candidate-selection:tuple-cost-encoding"
            }
            Self::CandidateSelectionLocalDomainWidthLimit => {
                "candidate-selection:local-domain-width"
            }
        }
    }
}

/// Static support declared by one backend for one target family.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BackendCapabilities {
    /// Stable backend name.
    pub backend: String,
    /// Target family covered by this report.
    pub target: BackendTarget,
    /// Supported portable features.
    pub features: Vec<CapabilityFeature>,
    /// Supported budget families.
    pub budgets: Vec<BudgetKind>,
    /// Runtime status families this backend may return from solve reports.
    pub status_families: Vec<StatusFamily>,
    /// Deterministic evidence for the capability claim.
    pub evidence: Vec<BackendEvidence>,
    /// Known adapter limits that are not runtime statuses.
    pub adapter_limitations: Vec<AdapterLimitation>,
}

impl BackendCapabilities {
    /// Creates an empty capability report for a backend target.
    #[must_use]
    pub fn new(backend: impl Into<String>, target: BackendTarget) -> Self {
        Self {
            backend: backend.into(),
            target,
            features: Vec::new(),
            budgets: Vec::new(),
            status_families: Vec::new(),
            evidence: Vec::new(),
            adapter_limitations: Vec::new(),
        }
    }

    /// Conservative default for backends that have not declared capabilities.
    #[must_use]
    pub fn undeclared(backend: impl Into<String>, target: BackendTarget) -> Self {
        Self::new(backend, target)
            .with_status_families([StatusFamily::Unsupported])
            .with_adapter_limitation(AdapterLimitation::UndeclaredCapabilities)
    }

    /// Sets supported features.
    #[must_use]
    pub fn with_features(mut self, features: impl IntoIterator<Item = CapabilityFeature>) -> Self {
        self.features = features.into_iter().collect();
        self.features.sort();
        self.features.dedup();
        self
    }

    /// Sets supported budget families.
    #[must_use]
    pub fn with_budgets(mut self, budgets: impl IntoIterator<Item = BudgetKind>) -> Self {
        self.budgets = budgets.into_iter().collect();
        self.budgets.sort();
        self.budgets.dedup();
        self
    }

    /// Sets possible runtime status families.
    #[must_use]
    pub fn with_status_families(
        mut self,
        statuses: impl IntoIterator<Item = StatusFamily>,
    ) -> Self {
        self.status_families = statuses.into_iter().collect();
        self.status_families.sort();
        self.status_families.dedup();
        self
    }

    /// Adds deterministic evidence.
    #[must_use]
    pub fn with_evidence(mut self, evidence: impl IntoIterator<Item = BackendEvidence>) -> Self {
        self.evidence = evidence.into_iter().collect();
        sort_dedup_evidence(&mut self.evidence);
        self
    }

    /// Adds one adapter limitation.
    #[must_use]
    pub fn with_adapter_limitation(mut self, limitation: AdapterLimitation) -> Self {
        self.adapter_limitations.push(limitation);
        self.adapter_limitations.sort();
        self.adapter_limitations.dedup();
        self
    }

    /// Returns whether a feature is declared supported.
    #[must_use]
    pub fn supports_feature(&self, feature: CapabilityFeature) -> bool {
        self.features.contains(&feature)
    }

    /// Returns whether a concrete budget is declared supported.
    #[must_use]
    pub fn supports_budget(&self, budget: CpSolveBudget) -> bool {
        self.budgets.contains(&BudgetKind::from_budget(budget))
    }
}

/// Preflight support report for a concrete model/request.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ModelSupportReport {
    /// Stable backend name.
    pub backend: String,
    /// Target family requested by the caller.
    pub target: BackendTarget,
    /// Stable model or subproblem name.
    pub model: String,
    /// Requested budget.
    pub requested_budget: CpSolveBudget,
    /// Whether the request is supported before runtime solving.
    pub supported: bool,
    /// Support diagnostics. Runtime solve statuses do not appear here.
    pub diagnostics: Vec<CapabilityIssue>,
    /// Deterministic evidence for the support check.
    pub evidence: Vec<BackendEvidence>,
}

impl ModelSupportReport {
    /// Creates an empty support report.
    #[must_use]
    pub fn new(
        backend: impl Into<String>,
        target: BackendTarget,
        model: impl Into<String>,
        requested_budget: CpSolveBudget,
    ) -> Self {
        Self {
            backend: backend.into(),
            target,
            model: model.into(),
            requested_budget,
            supported: true,
            diagnostics: Vec::new(),
            evidence: Vec::new(),
        }
    }

    /// Adds a support diagnostic.
    pub fn push_issue(&mut self, issue: CapabilityIssue) {
        self.diagnostics.push(issue);
        self.supported = false;
    }

    /// Adds deterministic evidence to the support report.
    pub fn push_evidence(&mut self, evidence: BackendEvidence) {
        self.evidence.push(evidence);
    }

    /// Adds an unsupported-feature diagnostic when a feature is not declared.
    pub fn require_feature(
        &mut self,
        capabilities: &BackendCapabilities,
        feature: CapabilityFeature,
    ) {
        if !capabilities.supports_feature(feature) {
            self.push_issue(CapabilityIssue::new(
                CapabilityIssueKind::UnsupportedFeature,
                format!("backend {} does not support {feature:?}", self.backend),
                Some(feature),
            ));
        }
    }

    /// Adds unsupported-feature diagnostics for all required features.
    pub fn require_features(
        &mut self,
        capabilities: &BackendCapabilities,
        features: impl IntoIterator<Item = CapabilityFeature>,
    ) {
        for feature in features {
            self.require_feature(capabilities, feature);
        }
    }

    /// Adds static capability evidence and unsupported-budget diagnostics.
    #[must_use]
    pub fn with_capabilities(mut self, capabilities: &BackendCapabilities) -> Self {
        if !capabilities.supports_budget(self.requested_budget) {
            self.push_issue(CapabilityIssue::unsupported_budget(
                &self.backend,
                self.requested_budget,
            ));
        }
        self.evidence.extend(capabilities.evidence.iter().cloned());
        self.finalized()
    }

    /// Finalizes ordering and the derived `supported` flag.
    #[must_use]
    pub fn finalized(mut self) -> Self {
        self.diagnostics.sort();
        self.diagnostics.dedup();
        sort_dedup_evidence(&mut self.evidence);
        self.supported = self.diagnostics.is_empty();
        self
    }
}

fn sort_dedup_evidence(evidence: &mut Vec<BackendEvidence>) {
    let mut labeled = evidence
        .drain(..)
        .map(|item| (item.label(), item))
        .collect::<Vec<_>>();
    labeled.sort_by(|left, right| left.0.cmp(&right.0));
    labeled.dedup_by(|left, right| left.0 == right.0);
    evidence.extend(labeled.into_iter().map(|(_label, item)| item));
}

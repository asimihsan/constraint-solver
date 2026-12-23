// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Backend-neutral repair contracts.
//!
//! Repair is the bounded exact-solving part of LNS: a domain selects a
//! neighborhood, the solver builds a smaller subproblem, a backend proposes a
//! diagnostic assignment, and the domain applies that assignment before
//! recomputing the authoritative score.
//!
//! For domains that model each mutable entity as one choice among finite
//! options, start with [`CandidateSelectionRepairAssembly`]. It accepts a full
//! candidate-option model, a reference assignment, and a [`NeighborhoodScope`],
//! then validates and derives a decision-item repair model plus frozen
//! reference assignment. Compound metadata is checked against the full model and
//! retained for final scoped/pruned candidates. Only
//! [`ValidatedCandidateSelectionRepairAssembly`] can emit a [`RepairAssembly`] or
//! [`RepairSubproblem`].

pub mod assembly;
mod batch;
mod candidate_selection;
mod capabilities;
pub mod evidence;
mod heuristic;
mod pool;

use serde::{Deserialize, Serialize};

use crate::{
    BackendCapabilities, BackendSlot, BudgetKind, CandidateSelectionAssignment,
    CandidateSelectionProblem, CapabilityFeature, CpAssignment, CpSolveBudget, EntityId,
    EvaluatedScore, ModelIr, MultiLevelScore, StatusFamily, UnsupportedLowering, ViolationKey,
};

pub use assembly::{
    NeighborhoodScope, REPAIR_ASSEMBLY_REPORT_SCHEMA_VERSION, RepairAssembly,
    RepairAssemblyBuilder, RepairAssemblyProblem, RepairAssemblyReport,
};
pub use batch::{
    RepairBackendBatchAdapter, RepairBatch, RepairBatchBackend, RepairBatchStatus,
    RepairBatchValidationError, RepairCandidate, RepairCandidates, RepairFingerprintStatus,
    RepairSource,
};
pub use candidate_selection::{
    CandidateSelectionRepairAssembly, CandidateSelectionRepairAssemblyError,
    CandidateSelectionRepairAssemblyErrorKind, CandidateSelectionRepairBackend,
    CandidateSelectionRepairValidationContext, CandidateSelectionRepairValidationFailure,
    CandidateSelectionRepairValidator, CompoundRepairCandidate, CompoundRepairDecisionGroup,
    CompoundRepairSelection, CompoundRepairSelectionBuilder, FrozenConflictPruning,
    FrozenConflictPruningEntry, ValidatedCandidateSelectionRepairAssembly,
};
use capabilities::{repair_backend_capabilities, repair_support_report};
pub use constraint_solver_model::RepairMode;
pub use evidence::{RepairBackendDispatchReason, RepairEvidence, RepairModelKind};
pub use heuristic::HeuristicRepairBackend;
pub use pool::{
    DEFAULT_REPAIR_POOL_MAX_CANDIDATES, RepairPoolOptions, RepairPoolReport, RepairPoolStatus,
};

const _: () = assert!(
    usize::BITS <= u64::BITS,
    "repair evidence requires exact u64 count conversion"
);

/// Widens a count from a live repair container into the portable report width.
#[expect(
    clippy::as_conversions,
    reason = "the target-width assertion proves exact widening"
)]
pub(crate) const fn evidence_count(count: usize) -> u64 {
    count as u64
}

/// Backend-neutral assignment returned by a repair backend.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum RepairAssignment {
    /// Finite-domain integer assignment.
    FiniteDomain(CpAssignment),
    /// Candidate-selection assignment.
    CandidateSelection(CandidateSelectionAssignment),
}

/// Assignment after removing entities outside a selected repair scope.
///
/// Backends may return assignments for more entities than the active
/// repair assignment scope allows. LNS uses this value to keep only assignments
/// for the scoped repair decisions while preserving deterministic evidence
/// about how many backend choices were ignored.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ScopedRepairAssignment {
    /// Assignment containing only entities allowed by the repair assignment scope.
    pub assignment: RepairAssignment,
    /// Number of backend assignment entries removed because they were outside
    /// the active repair assignment scope.
    pub ignored_assignment_count: usize,
}

impl ScopedRepairAssignment {
    /// Creates a scoped repair assignment with ignored-entry evidence.
    #[must_use]
    pub const fn new(assignment: RepairAssignment, ignored_assignment_count: usize) -> Self {
        Self {
            assignment,
            ignored_assignment_count,
        }
    }
}

impl RepairAssignment {
    /// Returns the number of assigned entities.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::FiniteDomain(assignment) => assignment.values.len(),
            Self::CandidateSelection(assignment) => assignment.choices.len(),
        }
    }

    /// Returns whether the assignment contains no entity choices.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns a copy containing only assignments for the selected entities.
    #[must_use]
    pub fn scoped_to_entities(&self, entities: &[EntityId]) -> ScopedRepairAssignment {
        match self {
            Self::FiniteDomain(assignment) => {
                let mut scoped = CpAssignment::default();
                for entity in entities {
                    if let Some(value) = assignment.get(entity) {
                        scoped.insert(entity.clone(), value);
                    }
                }
                let ignored_count = assignment.values.len().saturating_sub(scoped.values.len());
                ScopedRepairAssignment::new(Self::FiniteDomain(scoped), ignored_count)
            }
            Self::CandidateSelection(assignment) => {
                let mut scoped = CandidateSelectionAssignment::default();
                for entity in entities {
                    if let Some(candidate) = assignment.get(entity) {
                        scoped.insert(entity.clone(), candidate.clone());
                    }
                }
                let ignored_count = assignment
                    .choices
                    .len()
                    .saturating_sub(scoped.choices.len());
                ScopedRepairAssignment::new(Self::CandidateSelection(scoped), ignored_count)
            }
        }
    }

    /// Returns a deterministic fingerprint for this scoped assignment.
    ///
    /// The fingerprint is backend-neutral evidence used to deduplicate repair
    /// candidates and join backend alternatives to LNS trial evaluations.
    #[must_use]
    pub fn fingerprint(&self) -> crate::RepairAssignmentFingerprint {
        let mut encoded = String::new();
        match self {
            Self::FiniteDomain(assignment) => {
                encoded.push_str("finite-domain");
                for (entity, value) in &assignment.values {
                    push_fingerprint_part(&mut encoded, entity.as_str());
                    encoded.push('=');
                    encoded.push_str(&value.to_string());
                    encoded.push(';');
                }
            }
            Self::CandidateSelection(assignment) => {
                encoded.push_str("candidate-selection");
                for (item, candidate) in &assignment.choices {
                    push_fingerprint_part(&mut encoded, item.as_str());
                    encoded.push('=');
                    push_fingerprint_part(&mut encoded, candidate.as_str());
                    encoded.push(';');
                }
            }
        }
        crate::RepairAssignmentFingerprint::new(encoded)
    }
}

fn push_fingerprint_part(encoded: &mut String, value: &str) {
    encoded.push('|');
    encoded.push_str(&value.len().to_string());
    encoded.push(':');
    encoded.push_str(value);
}

/// Backend-neutral repair model attached to a bounded repair subproblem.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum RepairModel {
    /// Exact-one candidate-selection model.
    CandidateSelection(CandidateSelectionProblem),
}

impl RepairModel {
    /// Lowers a model-first IR to a candidate-selection repair model.
    pub fn candidate_selection_from_model_ir(model: &ModelIr) -> Result<Self, UnsupportedLowering> {
        model
            .lower_to_candidate_selection_problem()
            .map(|lowering| Self::CandidateSelection(lowering.problem))
    }

    const fn kind(&self) -> RepairModelKind {
        match self {
            Self::CandidateSelection(_) => RepairModelKind::CandidateSelection,
        }
    }
}

/// Capabilities declared by a repair backend.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepairCapabilities {
    /// Supports finite-domain integer variables.
    pub finite_domain_variables: bool,
    /// Supports exact-one candidate-selection variables.
    pub candidate_selection_variables: bool,
    /// Supports hard constraints.
    pub hard_constraints: bool,
    /// Supports weighted objectives.
    pub weighted_objective: bool,
    /// Supports weighted soft costs on selected candidate tuples.
    pub candidate_tuple_costs: bool,
    /// Supports assumptions.
    pub assumptions: bool,
    /// Supports unsat cores.
    pub unsat_cores: bool,
    /// Supports warm starts.
    pub warm_starts: bool,
    /// Emits deterministic evidence.
    pub evidence: bool,
    /// Honors deterministic timeout/budget controls.
    pub deterministic_limits: bool,
}

/// Bounded repair subproblem extracted from stable IDs.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepairSubproblem {
    /// Stable name for evidence.
    pub name: String,
    /// Entity IDs that repair may change.
    pub free_entities: Vec<EntityId>,
    /// Entity IDs assigned by the repair backend.
    ///
    /// This defaults to [`Self::free_entities`] for ordinary finite-domain and
    /// candidate-selection repair. Compound candidate-selection repair may use
    /// synthetic decision entities while still reporting the domain entities
    /// the repair is allowed to mutate in [`Self::free_entities`].
    #[serde(default)]
    pub decision_entities: Vec<EntityId>,
    /// Entity IDs preserved outside the repair scope.
    pub frozen_entities: Vec<EntityId>,
    /// Optional frozen reference assignment evidence.
    pub frozen_assignment: Option<RepairAssignment>,
    /// Current score before repair.
    pub current_score: EvaluatedScore,
    /// Repair intent.
    pub mode: RepairMode,
    /// Deterministic backend budget.
    pub budget: CpSolveBudget,
    /// Requested repair candidate pool size.
    #[serde(default)]
    pub repair_pool: RepairPoolOptions,
    /// Typed evidence attached by the domain or repair assembly.
    pub evidence: Vec<RepairEvidence>,
    /// Optional backend-neutral repair model.
    pub model: Option<RepairModel>,
}

/// Exact solver-owned assignment scope used for one repair attempt.
///
/// This is retained from the validated [`RepairSubproblem`] rather than
/// reconstructed from a selector neighborhood. A neighborhood describes what
/// an operator requested; the subproblem records what the backend was actually
/// allowed to assign after domain expansion and compound-model lowering.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepairScopeReport {
    free_entities: Vec<EntityId>,
    decision_entities: Vec<EntityId>,
    frozen_entities: Vec<EntityId>,
    has_frozen_assignment: bool,
}

impl RepairScopeReport {
    /// Captures the exact scope of a validated repair subproblem.
    #[must_use]
    pub fn from_subproblem(subproblem: &RepairSubproblem) -> Self {
        Self {
            free_entities: subproblem.free_entities.clone(),
            decision_entities: subproblem.assignment_scope_entities().to_vec(),
            frozen_entities: subproblem.frozen_entities.clone(),
            has_frozen_assignment: subproblem.frozen_assignment.is_some(),
        }
    }

    /// Domain entities the repair may mutate.
    #[must_use]
    pub fn free_entities(&self) -> &[EntityId] {
        &self.free_entities
    }

    /// Assignment keys the backend may produce.
    #[must_use]
    pub fn decision_entities(&self) -> &[EntityId] {
        &self.decision_entities
    }

    /// Domain entities explicitly held fixed outside the repair scope.
    #[must_use]
    pub fn frozen_entities(&self) -> &[EntityId] {
        &self.frozen_entities
    }

    /// Whether the subproblem carried a frozen reference assignment.
    #[must_use]
    pub const fn has_frozen_assignment(&self) -> bool {
        self.has_frozen_assignment
    }
}

impl RepairSubproblem {
    /// Creates a bounded repair subproblem over free entities.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        free_entities: Vec<EntityId>,
        current_score: EvaluatedScore,
    ) -> Self {
        Self {
            name: name.into(),
            free_entities,
            decision_entities: Vec::new(),
            frozen_entities: Vec::new(),
            frozen_assignment: None,
            current_score,
            mode: RepairMode::Feasibility,
            budget: CpSolveBudget::unbounded(),
            repair_pool: RepairPoolOptions::default(),
            evidence: Vec::new(),
            model: None,
        }
    }

    /// Returns the assignment keys that a backend is allowed to produce.
    ///
    /// For most repair models this is the same as [`Self::free_entities`].
    /// Candidate-selection compound repair can override it with synthetic
    /// decision entities so LNS keeps assignment choices without pretending
    /// those choices are the domain entities being mutated.
    #[must_use]
    pub fn assignment_scope_entities(&self) -> &[EntityId] {
        if self.decision_entities.is_empty() {
            &self.free_entities
        } else {
            &self.decision_entities
        }
    }

    /// Sets the backend decision entities for assignment scoping.
    #[must_use]
    pub fn with_decision_entities(mut self, decision_entities: Vec<EntityId>) -> Self {
        self.decision_entities = decision_entities;
        self
    }

    /// Adds frozen entity evidence.
    #[must_use]
    pub fn with_frozen_entities(mut self, frozen_entities: Vec<EntityId>) -> Self {
        self.frozen_entities = frozen_entities;
        self
    }

    /// Adds frozen reference assignment evidence.
    #[must_use]
    pub fn with_frozen_assignment(mut self, frozen_assignment: RepairAssignment) -> Self {
        self.frozen_assignment = Some(frozen_assignment);
        self
    }

    /// Sets the repair mode.
    #[must_use]
    pub const fn with_mode(mut self, mode: RepairMode) -> Self {
        self.mode = mode;
        self
    }

    /// Sets the repair budget.
    #[must_use]
    pub const fn with_budget(mut self, budget: CpSolveBudget) -> Self {
        self.budget = budget;
        self
    }

    /// Sets the requested repair candidate pool.
    #[must_use]
    pub const fn with_repair_pool(mut self, repair_pool: RepairPoolOptions) -> Self {
        self.repair_pool = repair_pool;
        self
    }

    /// Adds deterministic typed evidence.
    #[must_use]
    pub fn with_evidence(mut self, evidence: RepairEvidence) -> Self {
        self.evidence.push(evidence);
        self
    }

    /// Attaches a backend-neutral repair model.
    #[must_use]
    pub fn with_model(mut self, model: RepairModel) -> Self {
        self.model = Some(model);
        self
    }
}

/// Result returned by a repair backend.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum RepairResult {
    /// Repair found a candidate assignment or move description.
    Repaired {
        /// Deterministic backend evidence.
        evidence: Vec<RepairEvidence>,
        /// Backend-neutral assignment that the caller can apply and validate.
        assignment: RepairAssignment,
        /// Non-authoritative backend estimate; callers must validate after applying assignment.
        score_estimate: Option<MultiLevelScore>,
    },
    /// The bounded subproblem is infeasible.
    Infeasible {
        /// Optional unsat core keys.
        core: Vec<ViolationKey>,
    },
    /// The backend cannot support the requested problem.
    Unsupported {
        /// Explanation suitable for diagnostics.
        reason: String,
    },
    /// The backend stopped without a candidate.
    Timeout,
}

/// A backend-neutral bounded repair engine.
pub trait RepairBackend {
    /// Stable human-readable backend name used in evidence reports.
    fn backend_name(&self) -> &'static str {
        "repair-backend"
    }

    /// Owning backend's dense evidence identity.
    fn backend_slot(&self) -> BackendSlot;

    /// Returns backend capabilities.
    fn capabilities(&self) -> RepairCapabilities;

    /// Returns possible runtime status families.
    fn status_families(&self) -> Vec<StatusFamily> {
        vec![
            StatusFamily::Feasible,
            StatusFamily::Infeasible,
            StatusFamily::Unknown,
            StatusFamily::Unsupported,
        ]
    }

    /// Returns shared machine-readable backend capabilities.
    fn backend_capabilities(&self) -> BackendCapabilities {
        repair_backend_capabilities(
            self.backend_name(),
            self.backend_slot(),
            self.capabilities(),
            [BudgetKind::Unbounded],
            [
                CapabilityFeature::RepairFeasibility,
                CapabilityFeature::RepairBoundedImprovement,
            ],
            self.status_families(),
        )
    }

    /// Preflights whether a concrete repair subproblem is supported.
    fn support_report(&self, subproblem: &RepairSubproblem) -> crate::ModelSupportReport {
        repair_support_report(self.backend_name(), self.backend_capabilities(), subproblem)
    }

    /// Attempts to repair the bounded subproblem.
    fn repair(&self, subproblem: &RepairSubproblem) -> RepairResult;
}

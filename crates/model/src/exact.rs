// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Solver-neutral finite-domain constraint model contracts.
//!
//! The types in this module are intentionally small and backend-neutral. A
//! domain problem emits a [`CpModel`] once, and a backend such as Pumpkin can
//! implement [`ConstraintBackend`] for every domain that implements
//! [`ConstraintProblem`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    BackendCapabilities, BackendEvidence, BackendSlot, BackendTarget, BudgetKind,
    CapabilityFeature, CapabilityIssue, CapabilityIssueKind, CpSolveBudget, EntityId,
    EvaluatedScore, FeatureKey, ModelSupportReport, MultiLevelScore, StatusFamily,
};

#[path = "exact_domain.rs"]
mod domain;
#[path = "exact_report_serde.rs"]
mod report_serde;
#[path = "exact_search.rs"]
mod search;
#[path = "exact_support.rs"]
mod support;

use domain::is_contiguous_domain;
use search::{ExhaustiveSearch, max_assignments_from_budget, unsupported_report};
use support::{objective_score, validate_model};

/// Finite-domain variable in a bounded CP model.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CpVariable {
    /// Stable variable ID.
    pub id: EntityId,
    /// Finite integer domain.
    pub domain: Vec<i64>,
}

impl CpVariable {
    /// Creates a finite-domain variable.
    #[must_use]
    pub fn new(id: impl Into<EntityId>, domain: Vec<i64>) -> Self {
        Self {
            id: id.into(),
            domain,
        }
    }
}

/// Constraint supported by the portable finite-domain model.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum CpConstraint {
    /// All listed variables must take distinct values.
    AllDifferent {
        /// Variables that must receive pairwise distinct values.
        variables: Vec<EntityId>,
    },
    /// One variable must equal a constant.
    EqualsConstant {
        /// Variable constrained to a constant.
        variable: EntityId,
        /// Required constant value.
        value: i64,
    },
    /// Two variables must not be equal.
    NotEqual {
        /// First variable.
        left: EntityId,
        /// Second variable.
        right: EntityId,
    },
}

/// Soft objective term used by the portable finite-domain model.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum CpObjectiveTerm {
    /// Minimize weighted absolute distance from a target value.
    MinimizeAbs {
        /// Variable to score.
        variable: EntityId,
        /// Target value.
        target: i64,
        /// Non-negative weight.
        weight: i64,
        /// Stable feature key.
        feature: FeatureKey,
    },
}

/// Portable finite-domain CP model.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CpModel {
    /// Stable model name.
    pub name: String,
    /// Variables in deterministic order.
    pub variables: Vec<CpVariable>,
    /// Hard constraints.
    pub constraints: Vec<CpConstraint>,
    /// Soft objective terms.
    pub objective_terms: Vec<CpObjectiveTerm>,
}

impl CpModel {
    /// Creates an empty finite-domain model.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            variables: Vec::new(),
            constraints: Vec::new(),
            objective_terms: Vec::new(),
        }
    }

    /// Adds a finite-domain variable.
    #[must_use]
    pub fn with_variable(mut self, variable: CpVariable) -> Self {
        self.variables.push(variable);
        self
    }

    /// Adds a hard constraint.
    #[must_use]
    pub fn with_constraint(mut self, constraint: CpConstraint) -> Self {
        self.constraints.push(constraint);
        self
    }

    /// Adds a soft objective term.
    #[must_use]
    pub fn with_objective_term(mut self, objective_term: CpObjectiveTerm) -> Self {
        self.objective_terms.push(objective_term);
        self
    }

    /// Validates cross-reference and domain invariants before backend solving.
    ///
    /// Backends should call this before translating a model so unsupported input
    /// produces a stable diagnostic instead of backend-specific failure behavior.
    pub fn validate(&self) -> Result<(), CpModelValidationError> {
        validate_model(self)
    }

    /// Computes the portable objective score for an assignment.
    pub fn score_assignment(
        &self,
        assignment: &CpAssignment,
    ) -> Result<MultiLevelScore, CpModelValidationError> {
        objective_score(self, assignment, support::objective_schema()?)
    }

    /// Returns portable capability features required to support this model.
    #[must_use]
    pub fn required_features(&self) -> Vec<CapabilityFeature> {
        let mut features = Vec::new();
        if !self.variables.is_empty() {
            features.push(CapabilityFeature::FiniteDomainVariables);
        }
        if self
            .variables
            .iter()
            .any(|variable| !is_contiguous_domain(&variable.domain))
        {
            features.push(CapabilityFeature::SparseFiniteDomains);
        }
        for constraint in &self.constraints {
            features.push(CapabilityFeature::HardConstraints);
            match constraint {
                CpConstraint::AllDifferent { .. } => {
                    features.push(CapabilityFeature::AllDifferent);
                }
                CpConstraint::EqualsConstant { .. } => {
                    features.push(CapabilityFeature::EqualsConstant);
                }
                CpConstraint::NotEqual { .. } => {
                    features.push(CapabilityFeature::NotEqual);
                }
            }
        }
        if !self.objective_terms.is_empty() {
            features.push(CapabilityFeature::WeightedObjective);
            features.push(CapabilityFeature::MinimizeAbsObjective);
        }
        features.sort();
        features.dedup();
        features
    }
}

/// Validation error for a portable finite-domain CP model.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("{reason}")]
pub struct CpModelValidationError {
    reason: String,
}

impl CpModelValidationError {
    pub(in crate::exact) const fn new(reason: String) -> Self {
        Self { reason }
    }
}

/// Deterministic assignment returned by a constraint backend.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct CpAssignment {
    /// Variable values keyed by stable variable ID.
    pub values: BTreeMap<EntityId, i64>,
}

impl CpAssignment {
    /// Returns the assigned value for a variable.
    #[must_use]
    pub fn get<Q>(&self, variable: &Q) -> Option<i64>
    where
        Q: AsRef<str> + ?Sized,
    {
        self.values.get(variable.as_ref()).copied()
    }

    /// Inserts a deterministic assignment value.
    pub fn insert(&mut self, variable: EntityId, value: i64) {
        self.values.insert(variable, value);
    }
}

/// A domain problem that can be handed to any finite-domain constraint backend.
pub trait ConstraintProblem {
    /// Builds a portable CP model for the current problem.
    fn cp_model(&self) -> CpModel;

    /// Applies a backend assignment to the domain state.
    fn apply_assignment(&mut self, assignment: &CpAssignment);
}

/// Solver outcome for a finite-domain CP backend.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum CpSolveStatus {
    /// The backend proved optimality for the emitted model.
    Optimal,
    /// The backend found a feasible assignment but did not prove optimality.
    Feasible,
    /// The model has no feasible assignment.
    Infeasible,
    /// The backend exhausted its deterministic budget without a feasible result.
    Unknown,
    /// The backend cannot support this model.
    Unsupported {
        /// Explanation suitable for diagnostics.
        reason: String,
    },
}

impl CpSolveStatus {
    /// Reports the status family without presentation operands.
    #[must_use]
    pub const fn family(&self) -> StatusFamily {
        match self {
            Self::Optimal => StatusFamily::Optimal,
            Self::Feasible => StatusFamily::Feasible,
            Self::Infeasible => StatusFamily::Infeasible,
            Self::Unknown => StatusFamily::Unknown,
            Self::Unsupported { .. } => StatusFamily::Unsupported,
        }
    }
}

/// Result returned by a finite-domain CP backend.
///
/// ```compile_fail
/// use constraint_solver_model::CpSolveReport;
/// let _forbidden = CpSolveReport { model: String::new() };
/// ```
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CpSolveReport {
    /// Model name.
    model: String,
    /// Dense backend identity; presentation resolves this at the caller edge.
    backend: BackendSlot,
    /// Solve status.
    status: CpSolveStatus,
    /// Best assignment if one was found.
    assignment: Option<CpAssignment>,
    /// Score for the best assignment.
    score: Option<EvaluatedScore>,
    /// Deterministic assignment count when the backend can report it.
    assignments_visited: Option<u64>,
    /// Typed backend evidence.
    evidence: Vec<BackendEvidence>,
}

impl CpSolveReport {
    #[expect(
        clippy::too_many_arguments,
        reason = "the sealed root constructor names each immutable report component"
    )]
    fn from_parts(
        model: impl Into<String>,
        backend: BackendSlot,
        status: CpSolveStatus,
        assignment: Option<CpAssignment>,
        score: Option<EvaluatedScore>,
        assignments_visited: Option<u64>,
        evidence: Vec<BackendEvidence>,
    ) -> Self {
        Self {
            model: model.into(),
            backend,
            status,
            assignment,
            score,
            assignments_visited,
            evidence,
        }
    }

    /// Constructs a proven optimal solve result with a complete assignment.
    #[must_use]
    pub fn optimal(
        model: impl Into<String>,
        backend: BackendSlot,
        assignment: CpAssignment,
        score: EvaluatedScore,
        assignments_visited: Option<u64>,
        evidence: Vec<BackendEvidence>,
    ) -> Self {
        Self::from_parts(
            model,
            backend,
            CpSolveStatus::Optimal,
            Some(assignment),
            Some(score),
            assignments_visited,
            evidence,
        )
    }

    /// Constructs a feasible solve result with a complete assignment.
    #[must_use]
    pub fn feasible(
        model: impl Into<String>,
        backend: BackendSlot,
        assignment: CpAssignment,
        score: EvaluatedScore,
        assignments_visited: Option<u64>,
        evidence: Vec<BackendEvidence>,
    ) -> Self {
        Self::from_parts(
            model,
            backend,
            CpSolveStatus::Feasible,
            Some(assignment),
            Some(score),
            assignments_visited,
            evidence,
        )
    }

    /// Constructs an infeasible solve result without a solution.
    #[must_use]
    pub fn infeasible(
        model: impl Into<String>,
        backend: BackendSlot,
        assignments_visited: Option<u64>,
        evidence: Vec<BackendEvidence>,
    ) -> Self {
        Self::from_parts(
            model,
            backend,
            CpSolveStatus::Infeasible,
            None,
            None,
            assignments_visited,
            evidence,
        )
    }

    /// Constructs an unknown solve result without a solution.
    #[must_use]
    pub fn unknown(
        model: impl Into<String>,
        backend: BackendSlot,
        assignments_visited: Option<u64>,
        evidence: Vec<BackendEvidence>,
    ) -> Self {
        Self::from_parts(
            model,
            backend,
            CpSolveStatus::Unknown,
            None,
            None,
            assignments_visited,
            evidence,
        )
    }

    /// Constructs a capability-rejected solve result without a solution.
    #[must_use]
    pub fn unsupported(
        model: impl Into<String>,
        backend: BackendSlot,
        reason: impl Into<String>,
        evidence: Vec<BackendEvidence>,
    ) -> Self {
        Self::from_parts(
            model,
            backend,
            CpSolveStatus::Unsupported {
                reason: reason.into(),
            },
            None,
            None,
            None,
            evidence,
        )
    }

    /// Returns the immutable model name.
    #[must_use]
    pub fn model(&self) -> &str {
        &self.model
    }

    /// Returns the immutable backend descriptor.
    #[must_use]
    pub const fn backend(&self) -> BackendSlot {
        self.backend
    }

    /// Returns the immutable solve status.
    #[must_use]
    pub fn status(&self) -> CpSolveStatus {
        self.status.clone()
    }
    /// Returns the assignment, when one was found.
    #[must_use]
    pub const fn assignment(&self) -> Option<&CpAssignment> {
        self.assignment.as_ref()
    }
    /// Returns the evaluated score, when one was reported.
    #[must_use]
    pub const fn score(&self) -> Option<&EvaluatedScore> {
        self.score.as_ref()
    }
    /// Returns deterministic assignment work, when reported.
    #[must_use]
    pub const fn assignments_visited(&self) -> Option<u64> {
        self.assignments_visited
    }
    /// Returns typed backend evidence.
    #[must_use]
    pub fn evidence(&self) -> &[BackendEvidence] {
        &self.evidence
    }
}

/// Backend-neutral finite-domain constraint solver.
pub trait ConstraintBackend {
    /// Stable backend name for evidence.
    fn backend_name(&self) -> &'static str;

    /// Owning backend's dense evidence identity.
    fn backend_slot(&self) -> crate::BackendSlot;

    /// Static capability report for this backend.
    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities::undeclared(self.backend_name(), BackendTarget::FiniteDomainCp)
    }

    /// Preflights whether a concrete model and budget are supported.
    fn support_report(&self, model: &CpModel, budget: CpSolveBudget) -> ModelSupportReport {
        let capabilities = self.capabilities();
        self.support_report_with_capabilities(model, budget, &capabilities)
    }

    /// Preflights a model using an already captured static capability report.
    fn support_report_with_capabilities(
        &self,
        model: &CpModel,
        budget: CpSolveBudget,
        capabilities: &BackendCapabilities,
    ) -> ModelSupportReport {
        finite_domain_support_report(self.backend_name(), capabilities, model, budget)
    }

    /// Solves a portable finite-domain model.
    fn solve(&self, model: &CpModel, budget: CpSolveBudget) -> CpSolveReport;

    /// Solves a model that the caller has already validated and preflighted.
    fn solve_validated(&self, model: &CpModel, budget: CpSolveBudget) -> CpSolveReport;
}

/// Exhaustive backend for tiny finite-domain proof fixtures.
#[derive(Clone, Debug, Default)]
pub struct SmallFiniteDomainBackend;

const SMALL_FINITE_BACKEND_SLOT: BackendSlot = BackendSlot::new(3);

impl ConstraintBackend for SmallFiniteDomainBackend {
    fn backend_name(&self) -> &'static str {
        "small-finite-domain"
    }

    fn backend_slot(&self) -> BackendSlot {
        SMALL_FINITE_BACKEND_SLOT
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities::new(self.backend_name(), BackendTarget::FiniteDomainCp)
            .with_features([
                CapabilityFeature::FiniteDomainVariables,
                CapabilityFeature::SparseFiniteDomains,
                CapabilityFeature::AllDifferent,
                CapabilityFeature::EqualsConstant,
                CapabilityFeature::NotEqual,
                CapabilityFeature::MinimizeAbsObjective,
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
                self.backend_slot(),
                BackendTarget::FiniteDomainCp,
            )])
            .with_adapter_limitation(crate::AdapterLimitation::UnsupportedTimeBudgets)
    }

    fn solve(&self, model: &CpModel, budget: CpSolveBudget) -> CpSolveReport {
        if let Err(error) = model.validate() {
            return unsupported_report(self.backend_slot(), model, error.to_string());
        }
        self.solve_validated(model, budget)
    }

    fn solve_validated(&self, model: &CpModel, budget: CpSolveBudget) -> CpSolveReport {
        let parsed_budget = match max_assignments_from_budget(budget) {
            Ok(parsed_budget) => parsed_budget,
            Err(reason) => {
                return unsupported_report(self.backend_slot(), model, reason);
            }
        };
        let search = match ExhaustiveSearch::new(
            self.backend_slot(),
            model,
            parsed_budget.max_assignments,
            parsed_budget.evidence,
        ) {
            Ok(search) => search,
            Err(error) => {
                return unsupported_report(self.backend_slot(), model, error.to_string());
            }
        };
        search.run()
    }
}

fn finite_domain_support_report(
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
        validate_finite_domain_features(&mut report, capabilities, model);
    }
    report.with_capabilities(capabilities)
}

fn validate_finite_domain_features(
    report: &mut ModelSupportReport,
    capabilities: &BackendCapabilities,
    model: &CpModel,
) {
    report.require_features(capabilities, model.required_features());
}

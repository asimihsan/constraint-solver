// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Serializable, independently typed allowances for the seven LNS phases.
//!
//! These values are deliberately separate from the iteration horizon.  A
//! horizon counts transactions; phase allowances count the work a producer
//! may perform inside those transactions.  Keeping the phase types distinct
//! prevents an evaluation allowance from being accidentally routed to a
//! producer phase while still leaving the mapping to the kernel explicit.

use std::num::NonZeroU64;

use constraint_solver_lns::{
    CountedWork, DeclaredEvaluationAllowance, DeclaredValidationAllowance, DeclaredWorkSpec,
    PhaseWorkBudget, PhaseWorkBudgetComponents,
};
use serde::{Deserialize, Serialize};

macro_rules! counted_allowance {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(NonZeroU64);

        impl $name {
            /// Creates a positive allowance.
            #[must_use]
            pub const fn new(value: NonZeroU64) -> Self {
                Self(value)
            }

            /// Returns the configured work units.
            #[must_use]
            pub const fn get(self) -> NonZeroU64 {
                self.0
            }
        }
    };
}

counted_allowance!(SelectionAllowanceConfig, "Selection-phase work allowance.");
counted_allowance!(
    RealizationAllowanceConfig,
    "Realization-phase work allowance."
);
counted_allowance!(
    RepairConstructionAllowanceConfig,
    "Repair-construction-phase work allowance."
);
counted_allowance!(BackendAllowanceConfig, "Backend-phase work allowance.");
counted_allowance!(
    MaterializationAllowanceConfig,
    "Materialization-phase work allowance."
);

/// Evaluation-phase allowance for declared CSPs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvaluationAllowanceConfig {
    /// Authoritative evaluation executions that may start.
    pub evaluations: NonZeroU64,
    /// Constraint predicates available to those evaluations.
    pub constraint_tests: NonZeroU64,
    /// Soft-objective calls available to those evaluations.
    pub soft_objective_evaluations: NonZeroU64,
}

/// Final-validation allowance for declared CSPs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValidationAllowanceConfig {
    /// Final validations that may start.
    pub validations: NonZeroU64,
    /// Candidate decisions available to final validation.
    pub decisions: NonZeroU64,
    /// Constraint predicates available to final validation.
    pub constraint_tests: NonZeroU64,
    /// Soft-objective calls available to final validation.
    pub soft_objective_evaluations: NonZeroU64,
    /// Independent evaluation comparisons available to final validation.
    pub evaluation_comparisons: NonZeroU64,
}

/// Required named allowances for every LNS v2 phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, bon::Builder)]
#[serde(deny_unknown_fields)]
pub struct PhaseWorkConfig {
    /// Selection allowance.
    pub selection: SelectionAllowanceConfig,
    /// Realization allowance.
    pub realization: RealizationAllowanceConfig,
    /// Repair-construction allowance.
    pub repair_construction: RepairConstructionAllowanceConfig,
    /// Backend allowance.
    pub backend: BackendAllowanceConfig,
    /// Materialization allowance.
    pub materialization: MaterializationAllowanceConfig,
    /// Evaluation allowance.
    pub evaluation: EvaluationAllowanceConfig,
    /// Final-validation allowance.
    pub validation: ValidationAllowanceConfig,
}

impl PhaseWorkConfig {
    /// Converts the configuration to the declared-problem runtime budget.
    ///
    /// Every configured value is copied unchanged into its corresponding
    /// kernel field.  There is intentionally no iteration- or inventory-based
    /// inference in this conversion.
    #[must_use]
    pub fn to_budget(&self) -> PhaseWorkBudget<DeclaredWorkSpec> {
        PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
            selection: CountedWork(self.selection.get().get()),
            realization: CountedWork(self.realization.get().get()),
            repair_construction: CountedWork(self.repair_construction.get().get()),
            backend: CountedWork(self.backend.get().get()),
            materialization: CountedWork(self.materialization.get().get()),
            evaluation: DeclaredEvaluationAllowance {
                evaluations: self.evaluation.evaluations.get(),
                constraint_tests: self.evaluation.constraint_tests.get(),
                soft_objective_evaluations: self.evaluation.soft_objective_evaluations.get(),
            },
            validation: DeclaredValidationAllowance {
                validations: self.validation.validations.get(),
                decisions: self.validation.decisions.get(),
                constraint_tests: self.validation.constraint_tests.get(),
                soft_objective_evaluations: self.validation.soft_objective_evaluations.get(),
                evaluation_comparisons: self.validation.evaluation_comparisons.get(),
            },
        })
    }
}

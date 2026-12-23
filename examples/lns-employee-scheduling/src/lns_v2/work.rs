// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_lns::work::{
    BackendSlot, EvaluationSlot, MaterializationSlot, PhaseAllowanceExceeded, PhaseSpec,
    PhaseWorkBudget, PhaseWorkBudgetComponents, RealizationSlot, RepairConstructionSlot,
    SelectionCompositionError, SelectionCompositionResult, SelectionSlot, SelectionSpec,
    ValidationSlot, WorkSpec, checked_phase_allowance,
};
use constraint_solver_lns::{
    ChangedValueError, EvaluationContext, OrderedValuesError, Problem as _, RelationEdgesError,
};

use crate::Shift;

use super::problem::{ScheduleCell, ScheduleProblem, ScheduleRequest, ScheduleValidationError};

/// Remaining capacity for a phase: transactions that may start and domain units.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScheduleAllowance {
    /// Phase executions that may start.
    pub starts: u64,
    /// Phase-specific domain units remaining.
    pub units: u64,
}

/// Exact domain work spent by one selected schedule member.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScheduleUsed {
    /// Phase executions started.
    pub starts: u64,
    /// Phase-specific domain units consumed.
    pub units: u64,
}

/// Exact work spent arbitrating schedule actions before selecting one member.
///
/// Arbitration deliberately has no `starts` field: the selected member owns
/// the one selection-phase start, so composing a portfolio cannot double it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScheduleSelectionArbitrationUsed {
    /// Schedule-domain units inspected while arbitrating the portfolio.
    pub units: u64,
}

/// Typed reason for schedule selection composition failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ScheduleSelectionCompositionCause {
    /// Arbitration and member units exceed the representable domain.
    #[error("schedule selection units overflow")]
    UnitsOverflow,
}

/// Exact overflow operands from composing schedule arbitration and member work.
pub type ScheduleSelectionCompositionError = SelectionCompositionError<
    ScheduleSelectionArbitrationUsed,
    ScheduleUsed,
    ScheduleSelectionCompositionCause,
>;

/// Exact authoritative evaluation work.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScheduleEvaluationUsed {
    /// Setup or transaction evaluation context.
    pub context: EvaluationContext,
    /// Evaluations executed.
    pub starts: u64,
    /// Constraint predicates tested.
    pub constraint_tests: u64,
    /// Soft objectives evaluated.
    pub soft_objective_evaluations: u64,
}

/// Remaining authoritative evaluation capacity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScheduleEvaluationAllowance {
    /// Evaluations that may start.
    pub starts: u64,
    /// Constraint predicates that may be tested.
    pub constraint_tests: u64,
    /// Soft objectives that may be evaluated.
    pub soft_objective_evaluations: u64,
}

/// Exact final-validation work.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScheduleValidationUsed {
    /// Validations executed.
    pub starts: u64,
    /// Candidate state values checked.
    pub state_values_checked: u64,
    /// Constraint predicates independently tested.
    pub constraint_tests: u64,
    /// Soft objectives independently evaluated.
    pub soft_objective_evaluations: u64,
    /// Retained evaluations compared.
    pub evaluation_comparisons: u64,
}

/// Remaining final-validation capacity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScheduleValidationAllowance {
    /// Validations that may start.
    pub starts: u64,
    /// Candidate state values that may be checked.
    pub state_values_checked: u64,
    /// Constraint predicates that may be independently tested.
    pub constraint_tests: u64,
    /// Soft objectives that may be independently evaluated.
    pub soft_objective_evaluations: u64,
    /// Retained evaluations that may be compared.
    pub evaluation_comparisons: u64,
}

/// An executed producer phase could not produce its promised domain output.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum SchedulePhaseFailure {
    #[error("the schedule menu contains no employee/day request")]
    /// Selection ran against an empty sealed menu.
    EmptyMenu,
    #[error("request {employee}/{day} has no alternative shift")]
    /// Repair construction found no distinct legal shift.
    NoAlternative {
        /// Requested employee index.
        employee: usize,
        /// Requested day.
        day: u32,
    },
    /// RNG selection did not return an index for a non-empty menu.
    #[error("could not select among {actions} offered schedule requests")]
    SelectionChoiceUnavailable {
        /// Number of offered actions.
        actions: usize,
    },
    /// A selected RNG index did not name an issued capability.
    #[error("selected request index {index} is absent from {actions} offered actions")]
    SelectedActionMissing {
        /// Chosen menu index.
        index: usize,
        /// Number of offered actions.
        actions: usize,
    },
    /// Dependency closure construction repeated a cell.
    #[error("dependency closure for {request:?} is invalid: {cause}")]
    DependencyScopeInvalid {
        /// Request being realized.
        request: ScheduleRequest,
        /// Exact ordered-domain construction failure.
        #[source]
        cause: OrderedValuesError<ScheduleCell>,
    },
    /// Request-to-realized relation construction failed.
    #[error("request relation for {request:?} is invalid: {cause}")]
    RequestedRelationInvalid {
        /// Request being related.
        request: ScheduleRequest,
        /// Exact endpoint relation failure.
        #[source]
        cause: RelationEdgesError<ScheduleRequest, ScheduleCell>,
    },
    /// RNG selection did not return an index for non-empty alternatives.
    #[error("backend could not select among {alternatives} constructed alternatives")]
    BackendChoiceUnavailable {
        /// Number of constructed alternatives.
        alternatives: usize,
    },
    /// A purported changed value retained the same shift.
    #[error("materialized change for {cell:?} is invalid: {cause}")]
    ChangedValueInvalid {
        /// Decision being changed.
        cell: ScheduleCell,
        /// Exact changed-value construction failure.
        #[source]
        cause: ChangedValueError<ScheduleCell, Shift>,
    },
    /// Materialization could not reconstruct the realized endpoint domain.
    #[error("materialization scope is invalid: {cause}")]
    MaterializationScopeInvalid {
        /// Exact ordered-domain construction failure.
        #[source]
        cause: OrderedValuesError<ScheduleCell>,
    },
    /// Changed-to-realized relation construction failed.
    #[error("changed relation is invalid: {cause}")]
    ChangedRelationInvalid {
        /// Exact endpoint relation failure.
        #[source]
        cause: RelationEdgesError<
            constraint_solver_lns::ChangedValue<ScheduleCell, Shift>,
            ScheduleCell,
        >,
    },
}

/// A typed reason why a producer phase could not start.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum SchedulePrecondition {
    #[error("the schedule instance has no employees or days")]
    /// The instance cannot offer any employee/day action.
    EmptyInstance,
}

/// Selection work contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SelectionPhase;
/// Dependency realization work contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RealizationPhase;
/// Repair-construction work contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RepairConstructionPhase;
/// Backend candidate-generation work contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BackendPhase;
/// Candidate materialization work contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MaterializationPhase;
/// Authoritative evaluation work contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EvaluationPhase;
/// Independent final-validation work contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ValidationPhase;

macro_rules! producer_phase {
    ($phase:ty, $slot:ty) => {
        impl PhaseSpec<$slot> for $phase {
            type Allowance = ScheduleAllowance;
            type Used = ScheduleUsed;
            type Failure = SchedulePhaseFailure;
            type AccountingError = PhaseAllowanceExceeded<ScheduleAllowance, ScheduleUsed>;
            type Precondition = SchedulePrecondition;

            fn checked_remaining(
                allowance: &Self::Allowance,
                used: &Self::Used,
            ) -> Result<Self::Allowance, Self::AccountingError> {
                checked_phase_allowance(allowance, used, || {
                    Some(ScheduleAllowance {
                        starts: allowance.starts.checked_sub(used.starts)?,
                        units: allowance.units.checked_sub(used.units)?,
                    })
                })
            }
            fn allowance_exhausted(allowance: &Self::Allowance) -> bool {
                allowance.starts == 0
            }
        }
    };
}

producer_phase!(SelectionPhase, SelectionSlot);
producer_phase!(RealizationPhase, RealizationSlot);
producer_phase!(RepairConstructionPhase, RepairConstructionSlot);
producer_phase!(BackendPhase, BackendSlot);
producer_phase!(MaterializationPhase, MaterializationSlot);

impl SelectionSpec for SelectionPhase {
    type ArbitrationUsed = ScheduleSelectionArbitrationUsed;
    type CompositionCause = ScheduleSelectionCompositionCause;

    fn singleton_arbitration() -> Self::ArbitrationUsed {
        ScheduleSelectionArbitrationUsed { units: 0 }
    }

    fn arbitration_only(arbitration: Self::ArbitrationUsed) -> Self::Used {
        ScheduleUsed {
            starts: 0,
            units: arbitration.units,
        }
    }

    fn compose(
        arbitration: Self::ArbitrationUsed,
        member: Self::Used,
    ) -> SelectionCompositionResult<Self> {
        arbitration
            .units
            .checked_add(member.units)
            .map(|units| ScheduleUsed {
                starts: member.starts,
                units,
            })
            .ok_or(SelectionCompositionError {
                arbitration,
                member,
                cause: ScheduleSelectionCompositionCause::UnitsOverflow,
            })
    }
}

impl PhaseSpec<EvaluationSlot> for EvaluationPhase {
    type Allowance = ScheduleEvaluationAllowance;
    type Used = ScheduleEvaluationUsed;
    type Failure = std::convert::Infallible;
    type AccountingError = PhaseAllowanceExceeded<Self::Allowance, Self::Used>;
    type Precondition = SchedulePrecondition;
    fn checked_remaining(
        allowance: &Self::Allowance,
        used: &Self::Used,
    ) -> Result<Self::Allowance, Self::AccountingError> {
        checked_phase_allowance(allowance, used, || {
            Some(ScheduleEvaluationAllowance {
                starts: allowance.starts.checked_sub(used.starts)?,
                constraint_tests: allowance
                    .constraint_tests
                    .checked_sub(used.constraint_tests)?,
                soft_objective_evaluations: allowance
                    .soft_objective_evaluations
                    .checked_sub(used.soft_objective_evaluations)?,
            })
        })
    }
    fn allowance_exhausted(allowance: &Self::Allowance) -> bool {
        allowance.starts == 0
    }
}

impl PhaseSpec<ValidationSlot> for ValidationPhase {
    type Allowance = ScheduleValidationAllowance;
    type Used = ScheduleValidationUsed;
    type Failure = ScheduleValidationError;
    type AccountingError = PhaseAllowanceExceeded<Self::Allowance, Self::Used>;
    type Precondition = SchedulePrecondition;
    fn checked_remaining(
        allowance: &Self::Allowance,
        used: &Self::Used,
    ) -> Result<Self::Allowance, Self::AccountingError> {
        checked_phase_allowance(allowance, used, || {
            Some(ScheduleValidationAllowance {
                starts: allowance.starts.checked_sub(used.starts)?,
                state_values_checked: allowance
                    .state_values_checked
                    .checked_sub(used.state_values_checked)?,
                constraint_tests: allowance
                    .constraint_tests
                    .checked_sub(used.constraint_tests)?,
                soft_objective_evaluations: allowance
                    .soft_objective_evaluations
                    .checked_sub(used.soft_objective_evaluations)?,
                evaluation_comparisons: allowance
                    .evaluation_comparisons
                    .checked_sub(used.evaluation_comparisons)?,
            })
        })
    }
    fn allowance_exhausted(allowance: &Self::Allowance) -> bool {
        allowance.starts == 0
    }
}

/// Employee-scheduling's seven distinct phase contracts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScheduleWorkSpec;

impl WorkSpec for ScheduleWorkSpec {
    type Selection = SelectionPhase;
    type Realization = RealizationPhase;
    type RepairConstruction = RepairConstructionPhase;
    type Backend = BackendPhase;
    type Materialization = MaterializationPhase;
    type Evaluation = EvaluationPhase;
    type Validation = ValidationPhase;
}

/// Builds honest deterministic allowances for `iterations` full transactions.
#[must_use]
pub fn phase_work_budget(
    problem: &ScheduleProblem,
    iterations: u64,
) -> PhaseWorkBudget<ScheduleWorkSpec> {
    let cells = u64::try_from(problem.inventory().instance.employees.len())
        .unwrap_or(u64::MAX)
        .saturating_mul(u64::from(problem.inventory().instance.days));
    let constraints =
        u64::try_from(problem.inventory().declared.constraint_scopes.len()).unwrap_or(u64::MAX);
    let producer = |units| ScheduleAllowance {
        starts: iterations,
        units: iterations.saturating_mul(units),
    };
    PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: producer(cells),
        realization: producer(cells),
        repair_construction: producer(cells.saturating_mul(4)),
        backend: producer(cells.saturating_mul(4)),
        materialization: producer(1),
        evaluation: ScheduleEvaluationAllowance {
            starts: iterations,
            constraint_tests: iterations.saturating_mul(constraints),
            soft_objective_evaluations: iterations,
        },
        validation: ScheduleValidationAllowance {
            starts: iterations,
            state_values_checked: iterations.saturating_mul(cells),
            constraint_tests: iterations.saturating_mul(constraints),
            soft_objective_evaluations: iterations,
            evaluation_comparisons: iterations,
        },
    })
}

#[cfg(test)]
#[path = "work/tests.rs"]
mod tests;

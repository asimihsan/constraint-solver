// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Problem, validation, and work contract for declared CSPs.

mod validation;

use std::num::NonZeroUsize;

use crate::conflict::{Conflict, ConflictEvaluation, ConflictSet, VariableId};
use crate::lns::DestroySize;
use crate::relation::{ChangedValue, OrderedValues};
use crate::search::{
    CandidateFacts, CandidateValidationError, EvaluatedCandidateFacts, EvaluationContext,
    EvaluationUsed, PhaseExecution, Problem, ValidationUsed,
};
use crate::work::{
    CountedBackend, CountedMaterialization, CountedPrecondition, CountedRealization,
    CountedRepairConstruction, CountedSelection, EvaluationSlot, PhaseAllowanceExceeded, PhaseSpec,
    ValidationSlot, WorkSpec, checked_phase_allowance,
};

use super::{CspProblem, DeclaredAction, DeclaredCandidate, DeclaredInventory};

/// Deterministic allowance for authoritative declared-CSP evaluation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeclaredEvaluationAllowance {
    /// Evaluations that may start.
    pub evaluations: u64,
    /// Constraint predicates that may be evaluated.
    pub constraint_tests: u64,
    /// Soft-objective calls that may be made.
    pub soft_objective_evaluations: u64,
}

/// Exact deterministic work used by one declared-CSP evaluation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeclaredEvaluationWork {
    /// Whether this evaluation belongs to run setup or a transaction.
    pub context: EvaluationContext,
    /// One authoritative evaluation execution.
    pub evaluations: u64,
    /// Constraint predicates evaluated exactly once.
    pub constraint_tests: u64,
    /// Soft-objective calls made exactly once.
    pub soft_objective_evaluations: u64,
}

/// Deterministic allowance for final declared-candidate validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeclaredValidationAllowance {
    /// Final validations that may start.
    pub validations: u64,
    /// Candidate decision values that may be checked.
    pub decisions: u64,
    /// Constraint predicates that may be independently re-evaluated.
    pub constraint_tests: u64,
    /// Soft-objective calls that may be independently repeated.
    pub soft_objective_evaluations: u64,
    /// Complete evaluation comparisons that may be performed.
    pub evaluation_comparisons: u64,
}

/// Exact work used before final validation completed or failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeclaredValidationWork {
    /// Final validations started.
    pub validations: u64,
    /// Candidate decisions inspected.
    pub decisions: u64,
    /// Constraint predicates independently evaluated.
    pub constraint_tests: u64,
    /// Soft-objective calls independently repeated.
    pub soft_objective_evaluations: u64,
    /// Retained evaluations compared with independent results.
    pub evaluation_comparisons: u64,
}

/// Componentwise declared-work accounting failure.
pub type DeclaredWorkAccountingError<Allowance, Used> = PhaseAllowanceExceeded<Allowance, Used>;

/// Exact preflight disagreement among declared candidate facts.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum DeclaredRealizationError<V> {
    /// The once-derived requested scope disagreed with the selected action.
    #[error("requested scope differs from selected action {expected:?}")]
    RequestedScope {
        /// Scope required by the selected action.
        expected: DeclaredAction,
        /// Scope submitted by the producer.
        actual: Vec<DeclaredAction>,
    },
    /// Candidate evidence contained no repaired decisions.
    #[error("declared action {action:?} produced no assignments")]
    EmptyCandidate {
        /// Action that produced the empty candidate.
        action: DeclaredAction,
    },
    /// Candidate evidence exceeded the action's destroy size.
    #[error("candidate reported {actual} assignments but the action permits {allowance}")]
    TooManyAssignments {
        /// Maximum assignments permitted by the action.
        allowance: usize,
        /// Assignments actually submitted.
        actual: usize,
    },
    /// Candidate evidence repeated a decision.
    #[error("decision {decision:?} repeats at positions {first} and {duplicate}")]
    DuplicateDecision {
        /// Repeated decision.
        decision: VariableId,
        /// First position containing the decision.
        first: usize,
        /// Later duplicate position.
        duplicate: usize,
    },
    /// Candidate evidence named a decision absent from the inventory.
    #[error("candidate names undeclared decision {decision:?}")]
    UnknownDecision {
        /// Undeclared decision.
        decision: VariableId,
    },
    /// Candidate evidence assigned a value outside the declared domain.
    #[error("candidate value {value:?} is outside decision {decision:?}'s domain")]
    ValueOutsideDomain {
        /// Decision receiving the invalid value.
        decision: VariableId,
        /// Value outside the decision's domain.
        value: V,
    },
    /// Realized decisions did not retain candidate repair order.
    #[error("realized decision order differs from candidate repair order")]
    RealizedOrder {
        /// Candidate repair order.
        expected: Vec<VariableId>,
        /// Submitted realized order.
        actual: Vec<VariableId>,
    },
    /// Request-to-realization edges did not cover the exact realized scope.
    #[error("requested-to-realized edges do not cover the realized scope in order")]
    RequestedRelation {
        /// Required ordered edges.
        expected: Vec<(DeclaredAction, VariableId)>,
        /// Submitted ordered edges.
        actual: Vec<(DeclaredAction, VariableId)>,
    },
    /// Reported changes disagreed with the submitted state's exact delta.
    #[error("reported changed values differ from exact candidate changes")]
    ChangedValues {
        /// Changes derived from current and submitted states.
        expected: Vec<ChangedValue<VariableId, V>>,
        /// Changes reported by the producer.
        actual: Vec<ChangedValue<VariableId, V>>,
    },
    /// Change-to-realization edges did not bind changes to their decisions.
    #[error("changed-to-realized edges do not bind each change to its decision")]
    ChangedRelation {
        /// Required ordered edges.
        expected: Vec<(ChangedValue<VariableId, V>, VariableId)>,
        /// Submitted ordered edges.
        actual: Vec<(ChangedValue<VariableId, V>, VariableId)>,
    },
    /// Submitted state disagreed with candidate assignments applied to current.
    #[error("submitted state differs from reconstructed candidate evidence")]
    SubmittedState {
        /// State reconstructed from candidate evidence.
        expected: Vec<V>,
        /// State submitted for evaluation.
        actual: Vec<V>,
    },
}

/// Exact reason final evaluated-candidate validation failed.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum DeclaredFinalValidationError {
    /// Candidate state length differed from the declared inventory.
    #[error("candidate state has arity {actual}, expected {expected}")]
    StateArity {
        /// Declared decision count.
        expected: usize,
        /// Submitted state length.
        actual: usize,
    },
    /// A final candidate value was outside its declared domain.
    #[error("candidate value for {decision:?} is outside its declared domain")]
    ValueOutsideDomain {
        /// Decision whose value was invalid.
        decision: VariableId,
    },
    /// Independently repeated evaluation disagreed with retained evaluation.
    #[error(
        "retained evaluation disagrees with independent validation (score={scores_differ}, conflicts={conflict_sets_differ})"
    )]
    EvaluationMismatch {
        /// Whether the feasibility-first scores differed.
        scores_differ: bool,
        /// Whether the exact conflict sets differed.
        conflict_sets_differ: bool,
    },
}

/// Declared-CSP transaction evaluation phase specification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeclaredEvaluationPhase;

/// Declared-CSP final validation phase specification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeclaredValidationPhase;

/// Seven-phase work vocabulary for one declared problem.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeclaredWorkSpec;

impl PhaseSpec<EvaluationSlot> for DeclaredEvaluationPhase {
    type Allowance = DeclaredEvaluationAllowance;
    type Used = DeclaredEvaluationWork;
    type Failure = std::convert::Infallible;
    type AccountingError = DeclaredWorkAccountingError<Self::Allowance, Self::Used>;
    type Precondition = CountedPrecondition;

    fn checked_remaining(
        allowance: &Self::Allowance,
        used: &Self::Used,
    ) -> Result<Self::Allowance, Self::AccountingError> {
        checked_phase_allowance(allowance, used, || {
            Some(DeclaredEvaluationAllowance {
                evaluations: allowance.evaluations.checked_sub(used.evaluations)?,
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
        allowance.evaluations == 0
    }
}

impl PhaseSpec<ValidationSlot> for DeclaredValidationPhase {
    type Allowance = DeclaredValidationAllowance;
    type Used = DeclaredValidationWork;
    type Failure = DeclaredFinalValidationError;
    type AccountingError = DeclaredWorkAccountingError<Self::Allowance, Self::Used>;
    type Precondition = CountedPrecondition;

    fn checked_remaining(
        allowance: &Self::Allowance,
        used: &Self::Used,
    ) -> Result<Self::Allowance, Self::AccountingError> {
        checked_phase_allowance(allowance, used, || {
            Some(DeclaredValidationAllowance {
                validations: allowance.validations.checked_sub(used.validations)?,
                decisions: allowance.decisions.checked_sub(used.decisions)?,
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
        allowance.validations == 0
    }
}

impl WorkSpec for DeclaredWorkSpec {
    type Selection = CountedSelection;
    type Realization = CountedRealization;
    type RepairConstruction = CountedRepairConstruction;
    type Backend = CountedBackend;
    type Materialization = CountedMaterialization;
    type Evaluation = DeclaredEvaluationPhase;
    type Validation = DeclaredValidationPhase;
}

impl<V, Q> CspProblem<V, Q>
where
    V: Copy + Eq,
    Q: Copy + Ord,
{
    fn evaluate_state(&self, state: &[V]) -> ConflictEvaluation<Q> {
        assert_eq!(
            state.len(),
            self.inventory.domains.len(),
            "a state must assign every declared variable exactly once"
        );
        let mut scratch = Vec::new();
        let conflicts = self
            .constraints
            .iter()
            .filter(|constraint| !self.satisfied(constraint, state, &mut scratch))
            .map(|constraint| Conflict::new(constraint.scope.to_vec()))
            .collect();
        ConflictEvaluation::new(
            ConflictSet::new(Self::variable_count(self), conflicts),
            (self.soft)(state),
        )
    }
}

impl<V, Q> Problem for CspProblem<V, Q>
where
    V: Copy + Eq,
    Q: Copy + Ord,
{
    type State = Vec<V>;
    type Quality = Q;
    type Evaluation = ConflictEvaluation<Q>;
    type Inventory = DeclaredInventory<V>;
    type StateKey = Vec<V>;
    type Menu = Vec<DeclaredAction>;
    type ActionEvidence = DeclaredAction;
    type CandidateEvidence = DeclaredCandidate<V>;
    type RequestAtom = DeclaredAction;
    type RealizedAtom = VariableId;
    type DecisionAtom = VariableId;
    type DecisionValue = V;
    type RealizationValidationError = DeclaredRealizationError<V>;
    type FinalValidationError = DeclaredFinalValidationError;
    type Work = DeclaredWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        &self.inventory
    }
    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, _state: &crate::EvaluatedState<Self>) -> Self::Menu {
        (1..=self.inventory.domains.len())
            .filter_map(NonZeroUsize::new)
            .map(|amount| DeclaredAction {
                destroy: DestroySize::new(amount),
            })
            .collect()
    }

    fn requested_scope(&self, action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(*action)
    }

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        context: EvaluationContext,
    ) -> (Self::Evaluation, EvaluationUsed<Self>) {
        let evaluation = self.evaluate_state(state);
        let constraint_tests = u64::try_from(self.constraints.len()).unwrap_or(u64::MAX);
        (
            evaluation,
            DeclaredEvaluationWork {
                context,
                evaluations: 1,
                constraint_tests,
                soft_objective_evaluations: 1,
            },
        )
    }

    fn validate_candidate_submission(
        &self,
        current: &crate::EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        validation::validate_submission(self, current, facts, state)
            .map_err(crate::search::CandidateValidationErrorData::Realization)
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &crate::EvaluatedState<Self>,
        candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), ValidationUsed<Self>, Self::FinalValidationError> {
        validation::validate_final(self, candidate)
    }
}

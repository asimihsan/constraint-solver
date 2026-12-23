// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Evaluation context and problem-owned phase execution vocabulary.

use crate::work::{
    BackendSlot, EvaluationSlot, MaterializationSlot, PhaseSpec, RealizationSlot,
    RepairConstructionSlot, SelectionSlot, ValidationSlot, WorkSpec,
};

use super::Problem;

/// Work reported while selecting one sealed-menu action.
pub type SelectionUsed<P> =
    <<<P as Problem>::Work as WorkSpec>::Selection as PhaseSpec<SelectionSlot>>::Used;
/// Work reported while realizing the requested scope.
pub type RealizationUsed<P> =
    <<<P as Problem>::Work as WorkSpec>::Realization as PhaseSpec<RealizationSlot>>::Used;
/// Work reported while constructing the repair request or model.
pub type RepairConstructionUsed<P> = <<<P as Problem>::Work as WorkSpec>::RepairConstruction as PhaseSpec<
    RepairConstructionSlot,
>>::Used;
/// Work reported by the deterministic backend or candidate generator.
pub type BackendUsed<P> =
    <<<P as Problem>::Work as WorkSpec>::Backend as PhaseSpec<BackendSlot>>::Used;
/// Work reported while materializing state and exact changes.
pub type MaterializationUsed<P> =
    <<<P as Problem>::Work as WorkSpec>::Materialization as PhaseSpec<MaterializationSlot>>::Used;
/// Work reported by authoritative transaction evaluation.
pub type EvaluationUsed<P> =
    <<<P as Problem>::Work as WorkSpec>::Evaluation as PhaseSpec<EvaluationSlot>>::Used;
/// Work reported by final evaluated-candidate validation.
pub type ValidationUsed<P> =
    <<<P as Problem>::Work as WorkSpec>::Validation as PhaseSpec<ValidationSlot>>::Used;

/// Why the problem is evaluating a state.
///
/// Run setup evaluation is retained separately and is not charged against a
/// transaction's evaluation allowance. Transaction evaluation is the sixth
/// phase of exactly one candidate transaction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvaluationContext {
    /// Evaluate the initial state before transaction work begins.
    RunSetup,
    /// Evaluate one materialized candidate inside a transaction.
    Transaction,
}

/// A phase execution that retains used work on both success and failure.
///
/// This differs from `Result<(Output, Used), Error>` because a failed phase
/// has started and must retain its exact spent work.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PhaseExecution<Output, Used, Error> {
    /// The phase completed and produced its output.
    Completed {
        /// Successful phase output.
        output: Output,
        /// Exact deterministic work spent by the phase.
        used: Used,
    },
    /// The phase started, spent work, and then failed.
    Failed {
        /// Exact deterministic work spent before failure.
        used: Used,
        /// Exact typed failure evidence.
        error: Error,
    },
}

impl<Output, Used, Error> PhaseExecution<Output, Used, Error> {
    /// Constructs a completed phase execution.
    pub const fn completed(output: Output, used: Used) -> Self {
        Self::Completed { output, used }
    }

    /// Constructs a failed phase execution without discarding spent work.
    pub const fn failed(used: Used, error: Error) -> Self {
        Self::Failed { used, error }
    }

    /// Borrows the exact work spent by this executed phase.
    pub const fn used(&self) -> &Used {
        match self {
            Self::Completed { used, .. } | Self::Failed { used, .. } => used,
        }
    }

    /// Separates exact used work from the phase result.
    pub fn into_parts(self) -> (Used, Result<Output, Error>) {
        match self {
            Self::Completed { output, used } => (used, Ok(output)),
            Self::Failed { used, error } => (used, Err(error)),
        }
    }
}

/// A problem work specification whose validation failure is the problem's
/// exact final-validation error.
///
/// This linkage prevents the engine from translating a problem-owned final
/// validation error into a generic or lossy phase failure before recording it.
/// The eventual `Problem::Work` associated type uses this contract directly.
///
/// ```compile_fail
/// use constraint_solver_lns::{search::ProblemWorkSpec, work::CountedWorkSpec};
///
/// fn requires_string_failure<W: ProblemWorkSpec<&'static str>>() {}
///
/// // Counted work retains `PhaseFailure`, so it cannot be rebound to a string.
/// requires_string_failure::<CountedWorkSpec>();
/// ```
pub trait ProblemWorkSpec<FinalValidationError>: WorkSpec
where
    Self::Validation: PhaseSpec<ValidationSlot, Failure = FinalValidationError>,
{
}

impl<W, FinalValidationError> ProblemWorkSpec<FinalValidationError> for W
where
    W: WorkSpec,
    W::Validation: PhaseSpec<ValidationSlot, Failure = FinalValidationError>,
{
}

#[cfg(test)]
mod tests {
    use crate::work::{CountedWork, CountedWorkSpec, PhaseFailure, PhaseSpec, ValidationSlot};

    use super::{EvaluationContext, PhaseExecution, ProblemWorkSpec};

    #[test]
    fn evaluation_contexts_are_explicit_and_distinct() {
        assert_ne!(EvaluationContext::RunSetup, EvaluationContext::Transaction);
    }

    #[test]
    fn failed_execution_retains_exact_used_work_and_error() {
        let execution = PhaseExecution::<(), _, _>::failed(
            CountedWork(7),
            "output violated the final domain law",
        );

        assert_eq!(execution.used(), &CountedWork(7));
        assert_eq!(
            execution.into_parts(),
            (CountedWork(7), Err("output violated the final domain law"))
        );
    }

    #[test]
    fn completed_execution_retains_output_and_used_work() {
        let execution = PhaseExecution::<_, _, &str>::completed(13_u8, CountedWork(5));

        assert_eq!(execution.used(), &CountedWork(5));
        assert_eq!(execution.into_parts(), (CountedWork(5), Ok(13_u8)));
    }

    #[test]
    fn counted_work_links_its_exact_validation_failure_type() {
        fn accepts_exact_failure<W>()
        where
            W: ProblemWorkSpec<PhaseFailure>,
            W::Validation: PhaseSpec<ValidationSlot, Failure = PhaseFailure>,
        {
        }

        accepts_exact_failure::<CountedWorkSpec>();
    }
}

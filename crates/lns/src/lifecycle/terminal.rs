// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::sync::Arc;

use deterministic_rng::RngEvidence;

use crate::acceptance::AcceptanceReplay;
use crate::event::{ContractViolation, Observers, StateOccurrence};
use crate::search::{EvaluatedState, Problem};
use crate::stopping::StoppingRule;
use crate::work::{PhaseWorkBudget, PhaseWorkRemaining};

/// Why one run ended.
pub enum TerminalCause<P: Problem> {
    /// Whole iteration budget was consumed.
    BudgetExhausted,
    /// Phase allowances stopped a proposal before a charged transaction.
    PhaseWorkExhausted {
        /// Unspent iteration budget.
        budget_remaining: u64,
    },
    /// Phase accounting rejected an executed work report.
    PhaseWorkAccountingRejected {
        /// Unspent iteration budget.
        budget_remaining: u64,
    },
    /// Producer violated a checked structural contract.
    ContractViolation(ContractViolation<P>),
    /// Driver explicitly abandoned the run.
    Abandoned {
        /// Unspent iteration budget.
        budget_remaining: u64,
    },
    /// A state with no hard violations satisfied the feasibility stop.
    FeasibilityReached {
        /// Unspent iteration budget.
        budget_remaining: u64,
    },
    /// Best score reached the caller's target.
    TargetReached {
        /// Unspent iteration budget.
        budget_remaining: u64,
    },
    /// No new best appeared within the configured bound.
    Stagnated {
        /// Unspent iteration budget.
        budget_remaining: u64,
        /// Charged iterations since the last promotion.
        since_best: u64,
    },
}

impl<P: Problem> Clone for TerminalCause<P> {
    fn clone(&self) -> Self {
        match self {
            Self::BudgetExhausted => Self::BudgetExhausted,
            Self::PhaseWorkExhausted { budget_remaining } => Self::PhaseWorkExhausted {
                budget_remaining: *budget_remaining,
            },
            Self::PhaseWorkAccountingRejected { budget_remaining } => {
                Self::PhaseWorkAccountingRejected {
                    budget_remaining: *budget_remaining,
                }
            }
            Self::ContractViolation(cause) => Self::ContractViolation(cause.clone()),
            Self::Abandoned { budget_remaining } => Self::Abandoned {
                budget_remaining: *budget_remaining,
            },
            Self::FeasibilityReached { budget_remaining } => Self::FeasibilityReached {
                budget_remaining: *budget_remaining,
            },
            Self::TargetReached { budget_remaining } => Self::TargetReached {
                budget_remaining: *budget_remaining,
            },
            Self::Stagnated {
                budget_remaining,
                since_best,
            } => Self::Stagnated {
                budget_remaining: *budget_remaining,
                since_best: *since_best,
            },
        }
    }
}

impl<P: Problem> PartialEq for TerminalCause<P> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::BudgetExhausted, Self::BudgetExhausted) => true,
            (
                Self::PhaseWorkExhausted {
                    budget_remaining: left,
                },
                Self::PhaseWorkExhausted {
                    budget_remaining: right,
                },
            )
            | (
                Self::PhaseWorkAccountingRejected {
                    budget_remaining: left,
                },
                Self::PhaseWorkAccountingRejected {
                    budget_remaining: right,
                },
            )
            | (
                Self::Abandoned {
                    budget_remaining: left,
                },
                Self::Abandoned {
                    budget_remaining: right,
                },
            )
            | (
                Self::FeasibilityReached {
                    budget_remaining: left,
                },
                Self::FeasibilityReached {
                    budget_remaining: right,
                },
            )
            | (
                Self::TargetReached {
                    budget_remaining: left,
                },
                Self::TargetReached {
                    budget_remaining: right,
                },
            ) => left == right,
            (
                Self::Stagnated {
                    budget_remaining: left_budget,
                    since_best: left_since,
                },
                Self::Stagnated {
                    budget_remaining: right_budget,
                    since_best: right_since,
                },
            ) => left_budget == right_budget && left_since == right_since,
            (Self::ContractViolation(left), Self::ContractViolation(right)) => left == right,
            _ => false,
        }
    }
}

impl<P: Problem> Eq for TerminalCause<P> {}

/// Complete terminal value, including the engine-owned observers.
pub struct TerminalResult<Configuration, P: Problem, Policy, Recorder> {
    /// Caller-minted run occurrence.
    pub run: crate::RunOrdinal,
    /// Full caller-owned readable run configuration.
    pub configuration: Configuration,
    /// Problem recovered from the terminal engine for inspection or reuse.
    pub problem: P,
    /// Frozen run-start problem inventory.
    pub inventory: Arc<P::Inventory>,
    /// Uncharged work used to evaluate the initial state.
    pub setup_work: crate::search::EvaluationUsed<P>,
    /// Exact final current-state occurrence.
    pub current_occurrence: StateOccurrence<P::StateKey>,
    /// Typed terminal cause.
    pub cause: TerminalCause<P>,
    /// Best evaluated state seen by the run.
    pub best: EvaluatedState<P>,
    /// Final current evaluated state.
    pub current: EvaluatedState<P>,
    /// Number of charged iterations.
    pub iterations: u64,
    /// Remaining iteration budget.
    pub budget_remaining: u64,
    /// Deterministic RNG replay evidence.
    pub rng: RngEvidence,
    /// Early-stopping rule recovered from the terminal engine.
    pub stopping: StoppingRule<P::Quality>,
    /// Final acceptance replay state.
    pub acceptance: AcceptanceReplay<P::Quality>,
    /// Initial named transaction phase allowances.
    pub phase_work_budget: PhaseWorkBudget<P::Work>,
    /// Exact final allowance vector after all accepted reports.
    pub phase_work_remaining: PhaseWorkRemaining<P::Work>,
    /// Policy and recorder recovered from the terminal engine.
    pub observers: Observers<Policy, Recorder>,
}

impl<Configuration, P: Problem, Policy, Recorder>
    TerminalResult<Configuration, P, Policy, Recorder>
{
    /// Recorder projection recovered from the terminal engine.
    pub const fn recorder(&self) -> &Recorder {
        self.observers.recorder()
    }

    /// Consumes the terminal result and returns the sole event-retention owner.
    pub fn into_recorder(self) -> Recorder {
        self.observers.into_parts().1
    }
}

/// Terminal result type named through all engine parameters.
pub type TerminalResultFor<Configuration, P, Policy, Recorder> =
    TerminalResult<Configuration, P, Policy, Recorder>;

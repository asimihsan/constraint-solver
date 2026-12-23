// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Explicit projection from kernel/domain values into readable wire values.

use core::convert::Infallible;

use serde::{Deserialize, Serialize};

/// Projects one exact kernel or problem-owned operand into its wire-owned type.
///
/// Consumer-owned work vocabularies implement this trait for each allowance,
/// used-work, failure, precondition, and accounting-error type. The evidence
/// crate therefore owns serialization without adding serde to the solver
/// kernel or flattening exact operands to strings.
pub trait EvidenceValue {
    /// Readable, owned wire representation.
    type Evidence: Clone + Eq;

    /// Projects this value without changing its semantic operands.
    fn to_evidence(&self) -> Self::Evidence;
}

/// Checks that a projected authoritative evaluation still agrees with the
/// score replayed by the acceptance policy.
pub trait EvaluationEvidence<Q> {
    /// Returns whether this evaluation derives the supplied score.
    fn agrees_with_score(&self, score: &constraint_solver_lns::FeasibilityFirstScore<Q>) -> bool;
}

impl<Q> EvaluationEvidence<Q> for () {
    fn agrees_with_score(&self, _score: &constraint_solver_lns::FeasibilityFirstScore<Q>) -> bool {
        true
    }
}

impl<Q: Eq> EvaluationEvidence<Q> for constraint_solver_lns::FeasibilityFirstScore<Q> {
    fn agrees_with_score(&self, score: &Self) -> bool {
        self == score
    }
}

impl<Q: Copy + Ord> EvaluationEvidence<Q> for constraint_solver_lns::ConflictEvaluation<Q> {
    fn agrees_with_score(&self, score: &constraint_solver_lns::FeasibilityFirstScore<Q>) -> bool {
        constraint_solver_lns::Evaluation::score(self) == *score
    }
}

macro_rules! identity_evidence {
    ($($type:ty),+ $(,)?) => {
        $(impl EvidenceValue for $type {
            type Evidence = Self;

            fn to_evidence(&self) -> Self::Evidence {
                self.clone()
            }
        })+
    };
}

identity_evidence!(
    (),
    bool,
    String,
    u8,
    u16,
    u32,
    u64,
    usize,
    i8,
    i16,
    i32,
    i64,
    isize
);

// The declared kernel action is already a complete readable value. Keeping
// this mapping here lets declared-problem consumers use the generic engine
// recorder without inventing an action-string projection.
identity_evidence!(constraint_solver_lns::DeclaredAction);

impl EvidenceValue for Infallible {
    type Evidence = Self;

    #[expect(
        clippy::unreachable,
        reason = "the trait requires a projection method for an uninhabited error"
    )]
    fn to_evidence(&self) -> Self::Evidence {
        unreachable!("an Infallible value cannot be projected")
    }
}

impl<Allowance, Used> EvidenceValue
    for constraint_solver_lns::work::PhaseAllowanceExceeded<Allowance, Used>
where
    Allowance: EvidenceValue,
    Used: EvidenceValue,
{
    type Evidence = PhaseAllowanceExceededEvidence<Allowance::Evidence, Used::Evidence>;

    fn to_evidence(&self) -> Self::Evidence {
        Self::Evidence {
            allowance: self.allowance.to_evidence(),
            used: self.used.to_evidence(),
        }
    }
}

impl<Q> EvidenceValue for constraint_solver_lns::FeasibilityFirstScore<Q>
where
    Q: Clone + Eq,
{
    type Evidence = Self;

    fn to_evidence(&self) -> Self::Evidence {
        self.clone()
    }
}

impl<Q> EvidenceValue for constraint_solver_lns::ConflictEvaluation<Q>
where
    Q: Clone + Eq,
{
    type Evidence = Self;

    fn to_evidence(&self) -> Self::Evidence {
        self.clone()
    }
}

impl<A, B> EvidenceValue for (A, B)
where
    A: EvidenceValue,
    B: EvidenceValue,
{
    type Evidence = (A::Evidence, B::Evidence);

    fn to_evidence(&self) -> Self::Evidence {
        (self.0.to_evidence(), self.1.to_evidence())
    }
}

impl<T> EvidenceValue for Vec<T>
where
    T: EvidenceValue,
{
    type Evidence = Vec<T::Evidence>;

    fn to_evidence(&self) -> Self::Evidence {
        self.iter().map(EvidenceValue::to_evidence).collect()
    }
}

impl EvidenceValue for constraint_solver_lns::CountedWork {
    type Evidence = u64;

    fn to_evidence(&self) -> Self::Evidence {
        self.0
    }
}

impl EvidenceValue for constraint_solver_lns::CountedSelectionArbitration {
    type Evidence = u64;

    fn to_evidence(&self) -> Self::Evidence {
        self.0
    }
}

impl EvidenceValue for constraint_solver_lns::CountedSelectionCompositionCause {
    type Evidence = ();

    fn to_evidence(&self) -> Self::Evidence {}
}

impl EvidenceValue for constraint_solver_lns::CountedPrecondition {
    type Evidence = u64;

    fn to_evidence(&self) -> Self::Evidence {
        self.0
    }
}

/// Wire-owned phase allowance/used operands.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhaseAllowanceExceededEvidence<Allowance, Used> {
    /// Authoritative allowance.
    pub allowance: Allowance,
    /// Reported used work.
    pub used: Used,
}

/// Wire-owned counted-work overflow operands.
pub type CountedWorkErrorEvidence = PhaseAllowanceExceededEvidence<u64, u64>;

/// Readable phase failure code.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhaseFailureCodeEvidence {
    /// Producer rejected its operand.
    ProducerRejected,
    /// Backend rejected its operand.
    BackendRejected,
    /// Output validation rejected its operand.
    OutputRejected,
}

/// Wire-owned counted phase failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhaseFailureEvidence {
    /// Typed failure code.
    pub code: PhaseFailureCodeEvidence,
    /// Exact producer operand.
    pub operand: u64,
}

impl EvidenceValue for constraint_solver_lns::PhaseFailure {
    type Evidence = PhaseFailureEvidence;

    fn to_evidence(&self) -> Self::Evidence {
        let code = match self.code() {
            constraint_solver_lns::work::PhaseFailureCode::ProducerRejected => {
                PhaseFailureCodeEvidence::ProducerRejected
            }
            constraint_solver_lns::work::PhaseFailureCode::BackendRejected => {
                PhaseFailureCodeEvidence::BackendRejected
            }
            constraint_solver_lns::work::PhaseFailureCode::OutputRejected => {
                PhaseFailureCodeEvidence::OutputRejected
            }
        };
        PhaseFailureEvidence {
            code,
            operand: self.operand(),
        }
    }
}

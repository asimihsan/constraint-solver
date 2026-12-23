// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Lossless pilot realization-work conversion and retained-state laws.

use constraint_solver_lns::work::{
    ExecutionDisposition, PhaseSpec, PhaseUnavailableCause, PhaseWork, PhaseWorkOutcome,
    RealizationSlot,
};
use constraint_solver_lns::{
    LegalDomainTooSmall, NonFiniteScoreClass, ScoredRealizationEvidence, ScoredResolverWork,
    ScoredSelectionError, ScoredSelectionFailure, ScoredSelectionOutcome, ScoredSelectionWorkspace,
    VariableId, VariableScoreRow, with_scored_variables,
};

use super::{Script, ScriptedScorer, destroy, evaluated, ready};
use crate::domain_support::CountingProblem;

type Evidence = ScoredRealizationEvidence<u64, u64, ScoredResolverWork, &'static str, &'static str>;

#[derive(Clone, Debug, Eq, PartialEq)]
struct ScoredAllowance {
    projection: u64,
    scorer: u64,
    inspected_rows: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ScoredUsed(Evidence);

#[derive(Clone, Debug, Eq, PartialEq)]
struct ScoredAccountingError {
    allowance: ScoredAllowance,
    used: ScoredUsed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ScoredRealizationPhase;

impl PhaseSpec<RealizationSlot> for ScoredRealizationPhase {
    type Allowance = ScoredAllowance;
    type Used = ScoredUsed;
    type Failure = ScoredSelectionFailure<&'static str>;
    type AccountingError = ScoredAccountingError;
    type Precondition = LegalDomainTooSmall;

    fn checked_remaining(
        allowance: &Self::Allowance,
        used: &Self::Used,
    ) -> Result<Self::Allowance, Self::AccountingError> {
        let evidence = used.0.work();
        let remaining = (|| {
            Some(ScoredAllowance {
                projection: allowance.projection.checked_sub(evidence.projection)?,
                scorer: allowance.scorer.checked_sub(evidence.scorer)?,
                inspected_rows: allowance
                    .inspected_rows
                    .checked_sub(evidence.resolver.inspected_rows)?,
            })
        })();
        remaining.ok_or_else(|| ScoredAccountingError {
            allowance: allowance.clone(),
            used: used.clone(),
        })
    }

    fn allowance_exhausted(allowance: &Self::Allowance) -> bool {
        allowance.projection == 0 || allowance.scorer == 0
    }
}

fn allowance() -> ScoredAllowance {
    ScoredAllowance {
        projection: 9,
        scorer: 9,
        inspected_rows: 9,
    }
}

fn actual_evidence(script: Script) -> Evidence {
    let problem = CountingProblem::new();
    let current = evaluated(
        &problem,
        vec![VariableId(1), VariableId(3), VariableId(5)],
        6,
    );
    let scorer = ready(ScriptedScorer {
        script,
        calls: std::cell::Cell::new(0),
    });
    let mut workspace = ScoredSelectionWorkspace::new(Vec::new());
    with_scored_variables(
        &problem,
        &current,
        &scorer,
        destroy(1),
        &mut workspace,
        |outcome| match outcome {
            ScoredSelectionOutcome::Selected { work, .. } => work.into_evidence(),
            ScoredSelectionOutcome::Abstained { work } => work.into_evidence(),
            ScoredSelectionOutcome::Failed { work } => work.into_evidence(),
            ScoredSelectionOutcome::DomainTooSmall { .. } => {
                panic!("three legal variables admit exact-one scoring")
            }
        },
    )
}

#[test]
fn abstention_is_a_lossless_executed_pass_not_a_failure() {
    let used = ScoredUsed(actual_evidence(Script::Abstain("low confidence")));
    let report = PhaseWork::<ScoredRealizationPhase, RealizationSlot>::decode_passed(
        allowance(),
        used.clone(),
    );
    assert!(matches!(
        report.outcome(),
        PhaseWorkOutcome::Executed {
            used: retained,
            disposition: ExecutionDisposition::Passed,
        } if retained == &used
    ));
    assert_eq!(
        ScoredRealizationPhase::checked_remaining(report.allowance(), &used)
            .expect("structured subcounts fit"),
        ScoredAllowance {
            projection: 6,
            scorer: 8,
            inspected_rows: 9,
        }
    );
}

#[test]
fn invocation_and_malformed_failures_retain_closed_operands() {
    let expected = ScoredSelectionFailure::InvalidScores(ScoredSelectionError::NonFiniteScore {
        variable: VariableId(5),
        position: 2,
        score_bits: f64::NEG_INFINITY.to_bits(),
        class: NonFiniteScoreClass::NegativeInfinity,
    });
    let used = ScoredUsed(actual_evidence(Script::Scores(vec![
        VariableScoreRow::new(VariableId(1), 1.0),
        VariableScoreRow::new(VariableId(3), 2.0),
        VariableScoreRow::new(VariableId(5), f64::NEG_INFINITY),
    ])));
    let report = PhaseWork::<ScoredRealizationPhase, RealizationSlot>::decode_failed(
        allowance(),
        used.clone(),
        expected.clone(),
    );
    assert!(matches!(
        report.outcome(),
        PhaseWorkOutcome::Executed {
            used: retained,
            disposition: ExecutionDisposition::Failed(failure),
        } if retained == &used && failure == &expected
    ));
}

#[test]
fn domain_too_small_is_a_distinct_unstarted_precondition() {
    let cause = LegalDomainTooSmall {
        legal_count: 2,
        requested: 3,
    };
    let report = PhaseWork::<ScoredRealizationPhase, RealizationSlot>::decode_unavailable(
        allowance(),
        PhaseUnavailableCause::PreconditionFailed(cause),
    );
    assert_eq!(
        report.outcome(),
        &PhaseWorkOutcome::Unavailable(PhaseUnavailableCause::PreconditionFailed(cause))
    );
}

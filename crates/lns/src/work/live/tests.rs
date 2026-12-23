// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::{
    BackendStage, EvaluationStage, LiveAccountingRejectionEvidence, MaterializationStage,
    RealizationStage, RepairConstructionStage, SelectionStage, SelectionStart, ValidationStage,
    start,
};
use crate::work::{
    CountedPrecondition, CountedWork, CountedWorkSpec, PhaseAccountingError, PhaseFailure,
    PhaseFailureCode, PhaseKind, PhaseStopClass, PhaseUnavailableCause, PhaseWorkBudget,
    PhaseWorkBudgetComponents, PhaseWorkOutcome, ProtocolRejection, WorkPermitBinding,
};

#[path = "tests/passes.rs"]
mod passes;

fn budget() -> PhaseWorkBudget<CountedWorkSpec> {
    PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: CountedWork(8),
        realization: CountedWork(8),
        repair_construction: CountedWork(8),
        backend: CountedWork(8),
        materialization: CountedWork(8),
        evaluation: CountedWork(8),
        validation: CountedWork(8),
    })
}

macro_rules! assert_used {
    ($report:expr, $used:literal) => {
        assert!(matches!(
            $report.outcome(),
            PhaseWorkOutcome::Executed {
                used: CountedWork($used),
                ..
            }
        ));
    };
}

macro_rules! assert_invalid_used {
    ($error:expr) => {
        assert!(matches!($error, PhaseAccountingError::InvalidUsed { .. }));
    };
}

fn selection_stage(binding: &WorkPermitBinding) -> SelectionStage<'_, CountedWorkSpec, ()> {
    let SelectionStart::Ready(stage) = start((), budget().remaining(), binding) else {
        panic!("selection should have allowance");
    };
    stage
}

fn realization_stage(binding: &WorkPermitBinding) -> RealizationStage<'_, CountedWorkSpec, ()> {
    let super::SelectionTransition::Advanced(stage) = selection_stage(binding)
        .complete(CountedWork(1))
        .unwrap_or_else(|_| panic!("selection fits"))
    else {
        panic!("selection should advance");
    };
    stage
}

fn repair_construction_stage(
    binding: &WorkPermitBinding,
) -> RepairConstructionStage<'_, CountedWorkSpec, ()> {
    let super::RealizationTransition::Advanced(stage) = realization_stage(binding)
        .complete(CountedWork(1))
        .unwrap_or_else(|_| panic!("realization fits"))
    else {
        panic!("realization should advance");
    };
    stage
}

fn backend_stage(binding: &WorkPermitBinding) -> BackendStage<'_, CountedWorkSpec, ()> {
    let super::RepairConstructionTransition::Advanced(stage) = repair_construction_stage(binding)
        .complete(CountedWork(1))
        .unwrap_or_else(|_| panic!("repair construction fits"))
    else {
        panic!("repair construction should advance");
    };
    stage
}

fn materialization_stage(
    binding: &WorkPermitBinding,
) -> MaterializationStage<'_, CountedWorkSpec, ()> {
    let super::BackendTransition::Advanced(stage) = backend_stage(binding)
        .complete(CountedWork(1))
        .unwrap_or_else(|_| panic!("backend fits"))
    else {
        panic!("backend should advance");
    };
    stage
}

fn evaluation_stage(binding: &WorkPermitBinding) -> EvaluationStage<'_, CountedWorkSpec, ()> {
    let super::MaterializationTransition::Advanced(stage) = materialization_stage(binding)
        .complete(CountedWork(1))
        .unwrap_or_else(|_| panic!("materialization fits"))
    else {
        panic!("materialization should advance");
    };
    stage
}

fn validation_stage(binding: &WorkPermitBinding) -> ValidationStage<'_, CountedWorkSpec, ()> {
    let super::EvaluationTransition::Advanced(stage) = evaluation_stage(binding)
        .complete(CountedWork(1))
        .unwrap_or_else(|_| panic!("evaluation fits"))
    else {
        panic!("evaluation should advance");
    };
    stage
}

#[test]
fn later_phase_rejection_retains_the_accounted_prefix() {
    let binding = WorkPermitBinding;
    let SelectionStart::Ready(selection) = start((), budget().remaining(), &binding) else {
        panic!("selection should have allowance");
    };
    let next = selection
        .complete(CountedWork(1))
        .unwrap_or_else(|_| panic!("selection fits"));
    let super::SelectionTransition::Advanced(realization) = next else {
        panic!("realization should have allowance");
    };

    let Err(rejection) = realization.complete(CountedWork(9)) else {
        panic!("over-budget realization must retain a typed rejection");
    };
    let LiveAccountingRejectionEvidence::Realization(evidence) = rejection.into_evidence() else {
        panic!("realization rejection must project as realization evidence");
    };
    assert_eq!(evidence.prefix, ());
    assert!(matches!(
        evidence.selection.outcome(),
        PhaseWorkOutcome::Executed { .. }
    ));
    assert_used!(evidence.invalid, 9);
    assert!(matches!(
        evidence.error,
        PhaseAccountingError::InvalidUsed { .. }
    ));
    assert_eq!(evidence.remaining.realization(), &CountedWork(8));
}

#[test]
fn start_consumes_the_current_remaining_vector() {
    let binding = WorkPermitBinding;
    let mut remaining = budget().remaining();
    remaining.set_selection(CountedWork(5));
    let SelectionStart::Ready(selection) = start((), remaining, &binding) else {
        panic!("selection should have allowance");
    };
    assert_eq!(selection.permit.allowance(), &CountedWork(5));
}

#[test]
fn exhausted_start_is_classified_as_allowance_exhaustion() {
    let binding = WorkPermitBinding;
    let mut remaining = budget().remaining();
    remaining.set_selection(CountedWork(0));
    let SelectionStart::Stopped(stop) = start((), remaining, &binding) else {
        panic!("exhausted selection must stop before proposer entry");
    };

    assert_eq!(
        stop.receipt.first_stop(),
        Some((PhaseKind::Selection, PhaseStopClass::AllowanceExhausted,))
    );
}

#[test]
fn complete_all_phases_then_start_again_with_every_remaining_allowance() {
    let binding = WorkPermitBinding;
    let super::ValidationTransition::Completed(stop) = validation_stage(&binding)
        .complete(CountedWork(1))
        .unwrap_or_else(|_| panic!("validation fits"));
    assert_eq!(stop.remaining.selection(), &CountedWork(7));
    assert_eq!(stop.remaining.realization(), &CountedWork(7));
    assert_eq!(stop.remaining.repair_construction(), &CountedWork(7));
    assert_eq!(stop.remaining.backend(), &CountedWork(7));
    assert_eq!(stop.remaining.materialization(), &CountedWork(7));
    assert_eq!(stop.remaining.evaluation(), &CountedWork(7));
    assert_eq!(stop.remaining.validation(), &CountedWork(7));

    let SelectionStart::Ready(next) = start((), stop.remaining, &binding) else {
        panic!("the second transaction should start");
    };
    let (remaining, _) = next.permit.into_parts();
    assert_eq!(remaining.selection(), &CountedWork(7));
    assert_eq!(remaining.realization(), &CountedWork(7));
    assert_eq!(remaining.repair_construction(), &CountedWork(7));
    assert_eq!(remaining.backend(), &CountedWork(7));
    assert_eq!(remaining.materialization(), &CountedWork(7));
    assert_eq!(remaining.evaluation(), &CountedWork(7));
    assert_eq!(remaining.validation(), &CountedWork(7));
}

#[test]
fn stopped_first_transaction_carries_remaining_to_the_next_start() {
    let binding = WorkPermitBinding;
    let stop = selection_stage(&binding)
        .fail(
            CountedWork(2),
            PhaseFailure::new(PhaseFailureCode::ProducerRejected, 17),
        )
        .unwrap_or_else(|_| panic!("selection failure fits"));
    assert_eq!(stop.remaining.selection(), &CountedWork(6));
    assert_eq!(stop.remaining.realization(), &CountedWork(8));
    assert_eq!(stop.receipt.selection().allowance(), &CountedWork(8));
    assert_eq!(
        stop.receipt.first_stop(),
        Some((PhaseKind::Selection, PhaseStopClass::ExecutedFailure))
    );

    let SelectionStart::Ready(next) = start((), stop.remaining, &binding) else {
        panic!("remaining selection work should carry forward");
    };
    assert_eq!(next.permit.allowance(), &CountedWork(6));
}

#[test]
fn precondition_stop_is_classified_without_losing_its_typed_cause() {
    let binding = WorkPermitBinding;
    let stop = selection_stage(&binding)
        .unavailable(CountedPrecondition(23))
        .unwrap_or_else(|_| panic!("selection unavailability fits"));

    assert_eq!(
        stop.receipt.first_stop(),
        Some((
            PhaseKind::Selection,
            PhaseStopClass::PreconditionUnavailable,
        ))
    );
    assert!(matches!(
        stop.receipt.selection().outcome(),
        PhaseWorkOutcome::Unavailable(PhaseUnavailableCause::PreconditionFailed(
            CountedPrecondition(23)
        ))
    ));
}

#[test]
fn selection_accounting_rejection_is_lossless() {
    let binding = WorkPermitBinding;

    let Err(rejection) = selection_stage(&binding).complete(CountedWork(9)) else {
        panic!("selection should reject over-budget work");
    };
    let LiveAccountingRejectionEvidence::Selection(selection) = rejection.into_evidence() else {
        panic!("expected selection evidence");
    };
    assert_used!(selection.invalid, 9);
    assert_invalid_used!(selection.error);
    assert_eq!(selection.remaining.selection(), &CountedWork(8));
}

#[test]
fn realization_accounting_rejection_is_lossless() {
    let binding = WorkPermitBinding;
    let Err(rejection) = realization_stage(&binding).complete(CountedWork(9)) else {
        panic!("realization should reject over-budget work");
    };
    let LiveAccountingRejectionEvidence::Realization(realization) = rejection.into_evidence()
    else {
        panic!("expected realization evidence");
    };
    assert!(matches!(
        realization.selection.outcome(),
        PhaseWorkOutcome::Executed { .. }
    ));
    assert_used!(realization.invalid, 9);
    assert_invalid_used!(realization.error);
    assert_eq!(realization.remaining.selection(), &CountedWork(7));
    assert_eq!(realization.remaining.realization(), &CountedWork(8));
}

#[test]
fn repair_accounting_rejection_is_lossless() {
    let binding = WorkPermitBinding;
    let Err(rejection) = repair_construction_stage(&binding).complete(CountedWork(9)) else {
        panic!("repair construction should reject over-budget work");
    };
    let LiveAccountingRejectionEvidence::RepairConstruction(repair) = rejection.into_evidence()
    else {
        panic!("expected repair-construction evidence");
    };
    assert!(matches!(
        repair.selection.outcome(),
        PhaseWorkOutcome::Executed { .. }
    ));
    assert!(matches!(
        repair.realization.outcome(),
        PhaseWorkOutcome::Executed { .. }
    ));
    assert_used!(repair.invalid, 9);
    assert_invalid_used!(repair.error);
    assert_eq!(repair.remaining.repair_construction(), &CountedWork(8));
}

#[test]
fn backend_accounting_rejection_is_lossless() {
    let binding = WorkPermitBinding;
    let Err(rejection) = backend_stage(&binding).complete(CountedWork(9)) else {
        panic!("backend should reject over-budget work");
    };
    let LiveAccountingRejectionEvidence::Backend(backend) = rejection.into_evidence() else {
        panic!("expected backend evidence");
    };
    assert!(matches!(
        backend.selection.outcome(),
        PhaseWorkOutcome::Executed { .. }
    ));
    assert!(matches!(
        backend.realization.outcome(),
        PhaseWorkOutcome::Executed { .. }
    ));
    assert!(matches!(
        backend.repair_construction.outcome(),
        PhaseWorkOutcome::Executed { .. }
    ));
    assert_used!(backend.invalid, 9);
    assert_invalid_used!(backend.error);
    assert_eq!(backend.remaining.backend(), &CountedWork(8));
}

#[test]
fn materialization_accounting_rejection_is_lossless() {
    let binding = WorkPermitBinding;
    let Err(rejection) = materialization_stage(&binding).complete(CountedWork(9)) else {
        panic!("materialization should reject over-budget work");
    };
    let LiveAccountingRejectionEvidence::Materialization(materialization) =
        rejection.into_evidence()
    else {
        panic!("expected materialization evidence");
    };
    assert!(matches!(
        materialization.backend.outcome(),
        PhaseWorkOutcome::Executed { .. }
    ));
    assert_used!(materialization.invalid, 9);
    assert_invalid_used!(materialization.error);
    assert_eq!(materialization.remaining.materialization(), &CountedWork(8));
}

#[test]
fn evaluation_accounting_rejection_is_lossless() {
    let binding = WorkPermitBinding;
    let Err(rejection) = evaluation_stage(&binding).complete(CountedWork(9)) else {
        panic!("evaluation should reject over-budget work");
    };
    let LiveAccountingRejectionEvidence::Evaluation(evaluation) = rejection.into_evidence() else {
        panic!("expected evaluation evidence");
    };
    assert!(matches!(
        evaluation.materialization.outcome(),
        PhaseWorkOutcome::Executed { .. }
    ));
    assert_used!(evaluation.invalid, 9);
    assert_invalid_used!(evaluation.error);
    assert_eq!(evaluation.remaining.evaluation(), &CountedWork(8));
}

#[test]
fn validation_accounting_rejection_is_lossless() {
    let binding = WorkPermitBinding;
    let Err(rejection) = validation_stage(&binding).complete(CountedWork(9)) else {
        panic!("validation should reject over-budget work");
    };
    let LiveAccountingRejectionEvidence::Validation(validation) = rejection.into_evidence() else {
        panic!("expected validation evidence");
    };
    assert!(matches!(
        validation.evaluation.outcome(),
        PhaseWorkOutcome::Executed { .. }
    ));
    assert_used!(validation.invalid, 9);
    assert_invalid_used!(validation.error);
    assert_eq!(validation.remaining.validation(), &CountedWork(8));
}

#[test]
fn malformed_requested_relation_precedes_exhausted_repair_allowance() {
    let binding = WorkPermitBinding;
    let remaining =
        PhaseWorkBudget::<CountedWorkSpec>::from_components(PhaseWorkBudgetComponents {
            selection: CountedWork(8),
            realization: CountedWork(8),
            repair_construction: CountedWork(0),
            backend: CountedWork(8),
            materialization: CountedWork(8),
            evaluation: CountedWork(8),
            validation: CountedWork(8),
        })
        .remaining();
    let SelectionStart::Ready(selection) = start((), remaining, &binding) else {
        panic!("selection should have allowance");
    };
    let super::SelectionTransition::Advanced(realization) = selection
        .complete(CountedWork(1))
        .unwrap_or_else(|_| panic!("selection fits"))
    else {
        panic!("realization should have allowance");
    };

    let stop = realization
        .complete_then_protocol_rejected(
            CountedWork(1),
            ProtocolRejection::InvalidRequestedRelation,
        )
        .unwrap_or_else(|_| panic!("realization fits"));

    assert!(matches!(
        stop.receipt.repair_construction().outcome(),
        PhaseWorkOutcome::Unavailable(PhaseUnavailableCause::ProtocolRejected(
            ProtocolRejection::InvalidRequestedRelation
        ))
    ));
    assert_eq!(
        stop.receipt.first_stop(),
        Some((
            PhaseKind::RepairConstruction,
            PhaseStopClass::ProtocolRejected(ProtocolRejection::InvalidRequestedRelation),
        ))
    );
}

#[test]
fn malformed_changed_relation_precedes_exhausted_evaluation_allowance() {
    let binding = WorkPermitBinding;
    let remaining =
        PhaseWorkBudget::<CountedWorkSpec>::from_components(PhaseWorkBudgetComponents {
            selection: CountedWork(8),
            realization: CountedWork(8),
            repair_construction: CountedWork(8),
            backend: CountedWork(8),
            materialization: CountedWork(8),
            evaluation: CountedWork(0),
            validation: CountedWork(8),
        })
        .remaining();
    let SelectionStart::Ready(selection) = start((), remaining, &binding) else {
        panic!("selection should have allowance");
    };
    let super::SelectionTransition::Advanced(realization) = selection
        .complete(CountedWork(1))
        .unwrap_or_else(|_| panic!("selection fits"))
    else {
        panic!("realization should have allowance");
    };
    let super::RealizationTransition::Advanced(repair) = realization
        .complete(CountedWork(1))
        .unwrap_or_else(|_| panic!("realization fits"))
    else {
        panic!("repair should have allowance");
    };
    let super::RepairConstructionTransition::Advanced(backend) = repair
        .complete(CountedWork(1))
        .unwrap_or_else(|_| panic!("repair fits"))
    else {
        panic!("backend should have allowance");
    };
    let super::BackendTransition::Advanced(materialization) = backend
        .complete(CountedWork(1))
        .unwrap_or_else(|_| panic!("backend fits"))
    else {
        panic!("materialization should have allowance");
    };

    let stop = materialization
        .complete_then_protocol_rejected(CountedWork(1), ProtocolRejection::InvalidChangedRelation)
        .unwrap_or_else(|_| panic!("materialization fits"));

    assert!(matches!(
        stop.receipt.evaluation().outcome(),
        PhaseWorkOutcome::Unavailable(PhaseUnavailableCause::ProtocolRejected(
            ProtocolRejection::InvalidChangedRelation
        ))
    ));
    assert_eq!(
        stop.receipt.first_stop(),
        Some((
            PhaseKind::Evaluation,
            PhaseStopClass::ProtocolRejected(ProtocolRejection::InvalidChangedRelation),
        ))
    );
}

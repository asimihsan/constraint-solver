// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Canonical pre-LNS visit and selection emission.

use crate::{
    PreLnsExecutionError, PreLnsNoSelectionReason, PreLnsOutcomeAction, PreLnsSelectionRecord,
    SearchStateVisitIdentity,
};

use super::execution::PreLnsRuntime;

#[expect(
    clippy::too_many_arguments,
    reason = "joined visit evidence remains explicit"
)]
pub(super) fn publish_visit<O: crate::LnsLifecycleObserver>(
    observer: &mut O,
    context: crate::OperatorWorkContext,
    selection: &PreLnsSelectionRecord,
    resulting_score: &crate::EvaluatedScore,
    resulting_fingerprint: Option<&crate::StateFingerprint>,
    outcome: crate::OperatorVisitOutcome,
    domain_evidence: Vec<crate::DomainEvidenceRef>,
) -> Result<(), PreLnsExecutionError> {
    let id = context.visit_id().clone();
    let parent = context
        .visit_parent()
        .cloned()
        .ok_or(PreLnsExecutionError::IdentityOverflow)?;
    let event = crate::OperatorVisitEvent {
        record_ordinal: crate::DecisionRecordOrdinal(0),
        schema_version: crate::OPERATOR_VISIT_EVENT_SCHEMA_VERSION,
        id,
        role: crate::SearchOperatorRole::PreLnsHeuristic,
        parent,
        outcome,
        domain_evidence,
        pre_lns_work: Some(context.finish()),
        refinement_work: None,
    };
    observer.on_pre_lns_visit_finalized(&event, selection, resulting_score, resulting_fingerprint);
    Ok(())
}

pub(super) fn record_none<P>(
    runtime: &mut PreLnsRuntime<'_, P>,
    source_visit: &SearchStateVisitIdentity,
    producing_operator_visit: &crate::OperatorVisitId,
    reason: PreLnsNoSelectionReason,
    ledger: crate::PreLnsCandidateLedger,
) {
    runtime.records.push(PreLnsSelectionRecord::NoSelection {
        schema_version: crate::PRE_LNS_SELECTION_SCHEMA_VERSION,
        source_visit: source_visit.clone(),
        producing_operator_visit: producing_operator_visit.clone(),
        reason,
        ledger,
    });
}

#[expect(
    clippy::too_many_arguments,
    reason = "the typed visit outcome, policy, and coherent result remain explicit"
)]
pub(super) fn handle_policy<P, O: crate::LnsLifecycleObserver>(
    runtime: &mut PreLnsRuntime<'_, P>,
    source_visit: &SearchStateVisitIdentity,
    context: crate::OperatorWorkContext,
    observer: &mut O,
    resulting_score: &crate::EvaluatedScore,
    resulting_fingerprint: Option<&crate::StateFingerprint>,
    visit: &super::registry::PreLnsVisitBinding,
    outcome: &str,
    visit_outcome: crate::OperatorVisitOutcome,
    action: PreLnsOutcomeAction,
) -> Result<(), PreLnsExecutionError> {
    record_none(
        runtime,
        source_visit,
        context.visit_id(),
        PreLnsNoSelectionReason::Incomplete,
        crate::PreLnsCandidateLedger::empty(),
    );
    let record = runtime
        .records
        .last()
        .cloned()
        .ok_or(PreLnsExecutionError::IdentityOverflow)?;
    publish_visit(
        observer,
        context,
        &record,
        resulting_score,
        resulting_fingerprint,
        visit_outcome,
        Vec::new(),
    )?;
    match action {
        PreLnsOutcomeAction::ContinueSchedule => Ok(()),
        PreLnsOutcomeAction::TerminateRun => Err(PreLnsExecutionError::Terminated {
            operator_id: visit.operator_id().clone(),
            outcome: outcome.to_owned(),
        }),
    }
}

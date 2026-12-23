// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Ordinary predecision capture preserves the legacy run's solver authority.

#![expect(
    clippy::expect_used,
    dead_code,
    reason = "paired end-to-end fixtures fail loudly and import shared partial support"
)]

#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;
#[path = "support/predecision_online.rs"]
mod predecision_online_support;

use constraint_solver_core::*;
use lns_multi_repair_support::{BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector};
use predecision_online_support::{AuthorityProvider, action};

#[derive(Debug, Eq, PartialEq)]
enum OrdinaryCallback {
    NoProposal(Box<LnsStepDecisionOutcome>),
    Finalized,
    Committed,
}

#[derive(Default)]
struct TestObserver {
    callbacks: Vec<OrdinaryCallback>,
}

impl LnsLifecycleObserver for TestObserver {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}

    fn on_preproposal_decision(
        &mut self,
        _outer_iteration: u64,
        _execution: LnsDecisionExecutionContext,
        _phase_instance_ordinal: Option<u64>,
        _trajectory_ordinal: Option<u64>,
        _step_decision_ordinal: u64,
        outcome: LnsStepDecisionOutcome,
    ) {
        self.callbacks
            .push(OrdinaryCallback::NoProposal(Box::new(outcome)));
    }

    fn on_proposal_decisions_finalized(
        &mut self,
        _current_score: &EvaluatedScore,
        _best_score: &EvaluatedScore,
        _evaluations: &[RepairCandidateEvaluation],
    ) {
        self.callbacks.push(OrdinaryCallback::Finalized);
    }

    fn on_selected_application_committed(
        &mut self,
        _evaluation: &RepairCandidateEvaluation,
        _current_score_before: &EvaluatedScore,
        _current_score_after: &EvaluatedScore,
        _best_improved: bool,
    ) {
        self.callbacks.push(OrdinaryCallback::Committed);
    }
}

struct InfeasibleBackend;

impl RepairBatchBackend for InfeasibleBackend {
    fn batch_backend_name(&self) -> &'static str {
        "runtime-infeasible"
    }

    fn repair_batch(&self, _subproblem: &RepairSubproblem) -> RepairBatch {
        RepairBatch::infeasible(vec![ViolationKey::from("violation:runtime")])
    }
}

fn strip_capture_only_fields(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Array(values) => {
            for entry in values {
                strip_capture_only_fields(entry);
            }
        }
        serde_json::Value::Object(entries) => {
            for key in [
                "decision_stream",
                "producing_operator_visit",
                "domain_evidence",
            ] {
                entries.remove(key);
            }
            for entry in entries.values_mut() {
                strip_capture_only_fields(entry);
            }
        }
        serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::String(_) => {}
    }
}

fn non_evidence_value<T: serde::Serialize>(value: &T) -> serde_json::Value {
    let mut serialized = serde_json::to_value(value).expect("comparison JSON");
    strip_capture_only_fields(&mut serialized);
    serialized
}

fn selector(neighborhood: &'static str) -> LnsOperatorSelector<MultiRepairProblem> {
    LnsOperatorSelector::round_robin("runtime-parity-selector")
        .with_slot(
            OperatorSelectionSlot::new(
                action("operator:parity"),
                NamedSelector::new(vec![neighborhood]),
            )
            .expect("slot"),
        )
        .expect("selector")
}

fn paired_run<B: RepairBatchBackend>(
    backend: &B,
    neighborhood: &'static str,
    seed: u64,
    run_id: &str,
) -> LnsDecisionStream {
    let enabled_config = LnsSearchConfig::synthetic(seed, 1)
        .validate()
        .expect("enabled config");
    let disabled_options = LnsSearchConfig::synthetic(seed, 1)
        .validate()
        .expect("disabled config")
        .into_lns_options()
        .expect("disabled options");
    let context =
        LnsDecisionEvidenceContext::new(run_id, enabled_config.sha256_hex()).expect("context");
    let provider = AuthorityProvider::new(enabled_config.sha256_hex());
    let providers = PredecisionProviderBundle::new(
        &provider,
        &provider,
        &provider,
        &provider,
        &provider,
        "policy:runtime-parity",
        "domain:runtime-parity",
    )
    .expect("providers");
    let mut enabled_problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_application_recorder();
    let mut disabled_problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_application_recorder();
    let mut enabled_selector = selector(neighborhood);
    let mut disabled_selector = selector(neighborhood);

    let mut enabled_observer = TestObserver::default();
    let mut classic_observer = TestObserver::default();
    let mut enabled_report = run_lns_with_validated_config_and_predecision_evidence(
        &mut enabled_problem,
        &mut enabled_selector,
        backend,
        enabled_config,
        context,
        providers,
        &mut enabled_observer,
    )
    .expect("enabled run");
    let stream = enabled_report
        .decision_stream
        .take()
        .expect("enabled stream");
    let disabled_report = run_lns_with_observer(
        &mut disabled_problem,
        &mut disabled_selector,
        backend,
        disabled_options,
        &mut classic_observer,
    )
    .expect("disabled run");

    assert_eq!(
        non_evidence_value(&enabled_report),
        non_evidence_value(&disabled_report),
        "capture must not alter non-evidence report fields"
    );
    assert_eq!(
        enabled_problem.focus, disabled_problem.focus,
        "capture must preserve returned state"
    );
    assert_eq!(
        enabled_problem.applied_values, disabled_problem.applied_values,
        "capture must preserve application order"
    );
    assert_eq!(
        enabled_problem.undo_values, disabled_problem.undo_values,
        "capture must preserve rollback order"
    );
    assert_eq!(
        non_evidence_value(&enabled_problem.application_callbacks()),
        non_evidence_value(&disabled_problem.application_callbacks()),
        "capture must preserve application roles and proposal order"
    );
    assert!(
        !enabled_observer
            .callbacks
            .iter()
            .any(|callback| matches!(callback, OrdinaryCallback::NoProposal(_))),
        "the detailed context must not invoke the classic preproposal callback",
    );
    assert_ordinary_proposal_outcome(
        &disabled_report,
        &disabled_problem,
        &classic_observer.callbacks,
        &stream,
    );
    stream.validate().expect("enabled stream validates");
    stream
}

fn assert_ordinary_proposal_outcome(
    report: &LnsReport,
    problem: &MultiRepairProblem,
    callbacks: &[OrdinaryCallback],
    stream: &LnsDecisionStream,
) {
    assert_eq!(report.iterations.len(), 1, "exactly one ordinary iteration");
    let iteration = &report.iterations[0];
    let mut no_proposal_steps = stream
        .step_decisions()
        .filter(|step| matches!(step.outcome, LnsStepDecisionOutcome::NoProposal(_)));
    let selected = problem
        .application_callbacks()
        .iter()
        .find(|(role, _)| *role == ProposalApplicationRole::LnsSelected)
        .map(|(_, origin)| origin);
    assert_eq!(
        iteration.selected_candidate_id.as_ref(),
        selected.map(|origin| &origin.candidate_id),
        "the report uses the actual selected candidate",
    );

    if let Some(step) = no_proposal_steps.next() {
        assert!(
            no_proposal_steps.next().is_none(),
            "one detailed no-proposal step"
        );
        let outcome = LnsStepDecisionOutcome::NoProposal(iteration.repair_status.clone());
        assert_eq!(
            step.outcome, outcome,
            "the step keeps the exact typed status"
        );
        assert!(
            step.neighborhood.is_some(),
            "only the selected-visit record is valid"
        );
        assert_eq!(
            callbacks,
            [OrdinaryCallback::NoProposal(Box::new(outcome))],
            "one exact classic preproposal callback",
        );
        assert!(
            iteration.representative_candidate_id.is_none(),
            "no candidate was evaluated"
        );
        assert!(selected.is_none(), "no selected domain application");
        assert!(
            stream.applied_steps().next().is_none(),
            "no detailed applied step"
        );
    } else if iteration.accepted {
        assert_committed_proposal(
            report,
            selected.expect("selected domain application"),
            stream,
        );
        assert_eq!(
            callbacks,
            [OrdinaryCallback::Finalized, OrdinaryCallback::Committed],
            "classic finalization precedes commit",
        );
    } else {
        assert_eq!(
            callbacks,
            [OrdinaryCallback::Finalized],
            "the rejected pool only finalizes"
        );
        assert!(
            iteration.representative_candidate_id.is_some(),
            "the pool keeps its representative"
        );
        assert!(selected.is_none(), "no selected domain application");
        assert!(
            stream.applied_steps().next().is_none(),
            "no detailed applied step"
        );
    }
}

fn assert_committed_proposal(
    report: &LnsReport,
    origin: &LnsProposalOriginToken,
    stream: &LnsDecisionStream,
) {
    let mut applications = stream.applied_steps();
    let applied = applications.next().expect("one detailed application");
    assert!(
        applications.next().is_none(),
        "no second detailed application"
    );
    let finalized = stream
        .proposal_decisions()
        .last()
        .expect("finalized proposals");
    assert!(
        finalized.record_ordinal < applied.record_ordinal,
        "proposal finalization precedes the applied step",
    );
    assert_eq!(
        applied.selected_proposal.candidate_id, origin.candidate_id,
        "the applied step uses the domain's exact selected candidate",
    );
    assert_eq!(
        report.returned_state_origin,
        LnsReturnedStateOrigin::Proposal {
            occurrence: LnsProposalOccurrenceIdentity::from(origin),
        },
        "returned occurrence matches the actual domain application",
    );
}

#[test]
fn ordinary_late_commit_returns_its_occurrence_even_when_best_did_not_improve() {
    let backend = BatchBackend::new(vec![
        ("better", vec![CandidateSpec::new("candidate:best", 5, 0)]),
        ("later", vec![CandidateSpec::new("candidate:later", 6, 0)]),
    ]);
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_application_recorder();
    let mut selector = NamedSelector::new(vec!["better", "later"]);
    let mut observer = TestObserver::default();
    let report = run_lns_with_observer(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(101, 2).with_acceptance(MultiLevelAcceptancePolicyConfig::late(2)),
        &mut observer,
    )
    .expect("ordinary late-accepted run");
    let selected: Vec<_> = problem
        .application_callbacks()
        .iter()
        .filter(|(role, _)| *role == ProposalApplicationRole::LnsSelected)
        .map(|(_, origin)| origin)
        .collect();
    let [best, latest] = selected.as_slice() else {
        panic!("both domain commits must be present");
    };
    assert_ne!(latest, best);
    assert!(report.iterations[1].accepted);
    assert!(!report.iterations[1].best_improved);
    assert!(report.iterations[1].best_promotion_origin.is_none());
    assert_eq!(
        report.iterations[0].best_promotion_origin.as_ref(),
        Some(*best),
    );
    assert_eq!(
        report.returned_state_origin,
        LnsReturnedStateOrigin::Proposal {
            occurrence: LnsProposalOccurrenceIdentity::from(*latest),
        },
    );
    assert_eq!(
        observer.callbacks,
        [
            OrdinaryCallback::Finalized,
            OrdinaryCallback::Committed,
            OrdinaryCallback::Finalized,
            OrdinaryCallback::Committed,
        ],
    );
}

#[test]
fn enabled_capture_preserves_complete_accepted_run_and_proposal_order() {
    let backend = BatchBackend::new(vec![(
        "pool",
        vec![
            CandidateSpec::new("candidate:first", 5, 5),
            CandidateSpec::new("candidate:best", 1, 9),
        ],
    )]);
    let stream = paired_run(&backend, "pool", 101, "run:runtime-parity-accepted");
    let candidates = stream
        .proposal_decisions()
        .map(|event| event.identity.candidate_id.as_str())
        .collect::<Vec<_>>();

    assert_eq!(
        candidates,
        ["candidate:first", "candidate:best"],
        "proposal order must remain canonical"
    );
}

#[test]
fn enabled_capture_preserves_ordinary_rejected_proposal() {
    let backend = BatchBackend::new(vec![(
        "reject",
        vec![CandidateSpec::new("candidate:worse", 20, 0)],
    )]);
    let stream = paired_run(&backend, "reject", 103, "run:runtime-parity-reject");
    let proposals = stream.proposal_decisions().collect::<Vec<_>>();

    assert_eq!(proposals.len(), 1, "one rejected proposal must be retained");
    assert_eq!(
        proposals[0].disposition,
        LnsProposalDisposition::AcceptanceRejected,
        "worsening proposal must preserve its rejection"
    );
}

#[test]
fn enabled_capture_preserves_terminal_no_proposal_outcome() {
    let stream = paired_run(
        &InfeasibleBackend,
        "infeasible",
        107,
        "run:runtime-parity-no-proposal",
    );

    assert!(
        stream.proposal_decisions().next().is_none(),
        "infeasible repair must not fabricate a proposal"
    );
    assert!(
        matches!(
            &stream.step_decisions().next().expect("step").outcome,
            LnsStepDecisionOutcome::NoProposal(LnsRepairStatus::Built {
                outcome: constraint_solver_core::LnsBuiltRepairStatus::Infeasible { .. },
                ..
            })
        ),
        "infeasible repair must remain a typed no-proposal step"
    );
}

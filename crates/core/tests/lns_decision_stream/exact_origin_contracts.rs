// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Adversarial exact-origin contracts.

use super::*;

#[test]
fn canonical_application_recorder_is_behavior_inert() {
    assert!(parity_fixture::application_recorder_is_behavior_inert());
}

#[test]
fn exact_origins_distinguish_occurrences_that_alias_the_legacy_reduced_tuple() {
    let (mut problem, mut selector, backend, options) = fixture();
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        LnsDecisionEvidenceContext::new("run:alias", "config:alias").expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run");
    let identity = report
        .decision_stream
        .expect("stream")
        .proposal_decisions()
        .next()
        .expect("proposal")
        .identity
        .clone();
    let first = identity.origin_token();
    let mut second = first.clone();
    second.execution = constraint_solver_core::LnsDecisionExecutionContext::Exploration(
        constraint_solver_core::LnsExplorationPhaseKind::Startup,
    );
    second.phase_instance_ordinal = Some(0);
    second.trajectory_ordinal = Some(1);
    assert_eq!(first.outer_iteration, second.outer_iteration);
    assert_eq!(first.candidate_id, second.candidate_id);
    assert_eq!(first.assignment_fingerprint, second.assignment_fingerprint);
    assert_eq!(first.repair_pool_rank, second.repair_pool_rank);
    assert_ne!(
        first, second,
        "full path identity prevents reduced-key aliasing"
    );
    let exact = [first, second]
        .iter()
        .map(|origin| {
            constraint_solver_core::LnsProposalDecisionIdentity::from_origin("run:alias", origin)
        })
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(exact.len(), 2);
}

#[test]
fn repair_pool_rank_round_trips_across_fixed_width_identity_boundaries() {
    let (mut problem, mut selector, backend, options) = fixture();
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        LnsDecisionEvidenceContext::new("run:portable-rank", "config:portable-rank")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run");
    let mut identity = report
        .decision_stream
        .expect("stream")
        .proposal_decisions()
        .next()
        .expect("proposal")
        .identity
        .clone();
    let run_id = identity.step.run_id.clone();
    let ranks = [u64::from(u32::MAX) + 1, u64::MAX];
    let mut round_tripped = std::collections::BTreeSet::new();

    for rank in ranks {
        identity.repair_pool_rank = rank;
        let origin = identity.origin_token();
        let origin_bytes = serde_json::to_vec(&origin).expect("serialize origin");
        let origin_wire: serde_json::Value =
            serde_json::from_slice(&origin_bytes).expect("origin JSON");
        assert_eq!(origin_wire["repair_pool_rank"], serde_json::json!(rank));
        let decoded_origin: constraint_solver_core::LnsProposalOriginToken =
            serde_json::from_slice(&origin_bytes).expect("decode origin");
        assert_eq!(decoded_origin.repair_pool_rank, rank);

        let projected = constraint_solver_core::LnsProposalDecisionIdentity::from_origin(
            run_id.clone(),
            &decoded_origin,
        );
        let identity_bytes = serde_json::to_vec(&projected).expect("serialize identity");
        let identity_wire: serde_json::Value =
            serde_json::from_slice(&identity_bytes).expect("identity JSON");
        assert_eq!(identity_wire["repair_pool_rank"], serde_json::json!(rank));
        let decoded_identity: constraint_solver_core::LnsProposalDecisionIdentity =
            serde_json::from_slice(&identity_bytes).expect("decode identity");
        assert_eq!(decoded_identity.repair_pool_rank, rank);
        assert_eq!(decoded_identity.origin_token(), decoded_origin);
        round_tripped.insert(decoded_identity);
    }

    assert_eq!(round_tripped.len(), ranks.len());
}

#[test]
fn proposal_application_callbacks_preserve_exact_origin_role_and_cardinality() {
    let (problem, mut selector, backend, options) = fixture();
    let mut recording_problem = problem.with_application_recorder();
    let report = run_lns_with_decision_evidence(
        &mut recording_problem,
        &mut selector,
        &backend,
        options,
        LnsDecisionEvidenceContext::new("run:applications", "config:applications")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run");
    let stream = report.decision_stream.expect("stream");
    let proposals = stream.proposal_decisions().collect::<Vec<_>>();
    assert_eq!(proposals.len(), 2);
    assert_eq!(recording_problem.application_callbacks().len(), 3);
    assert_eq!(
        recording_problem.application_callbacks()[0],
        (
            constraint_solver_core::ProposalApplicationRole::LnsTrial,
            proposals[0].identity.origin_token(),
        )
    );
    assert_eq!(
        recording_problem.application_callbacks()[1],
        (
            constraint_solver_core::ProposalApplicationRole::LnsTrial,
            proposals[1].identity.origin_token(),
        )
    );
    assert_eq!(
        recording_problem.application_callbacks()[2],
        (
            constraint_solver_core::ProposalApplicationRole::LnsSelected,
            proposals[1].identity.origin_token(),
        )
    );
}

#[test]
fn stale_proposal_has_no_application_callback() {
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_application_recorder();
    let mut selector = NamedSelector::new(vec!["stale"]);
    let backend = BatchBackend::new(vec![(
        "stale",
        vec![CandidateSpec::new("candidate:stale", 4, 6).with_fingerprint("state:not-current")],
    )]);
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 1),
        LnsDecisionEvidenceContext::new("run:stale-application", "config:stale-application")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run");
    let proposals = report
        .decision_stream
        .expect("stream")
        .proposal_decisions()
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(proposals.len(), 1);
    assert_eq!(
        proposals[0].disposition,
        constraint_solver_core::LnsProposalDisposition::Stale
    );
    assert_eq!(
        proposals[0].identity.candidate_id.as_str(),
        "candidate:stale"
    );
    assert_eq!(problem.application_callbacks(), []);
}

#[test]
fn exploration_selected_application_uses_exact_origin_without_restore_callback() {
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_application_recorder();
    let mut selector = NamedSelector::new(vec!["exploration"]);
    let backend = BatchBackend::new(vec![(
        "exploration",
        vec![CandidateSpec::new("candidate:exploration", 4, 6)],
    )]);
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 1)
            .with_final_state_policy(constraint_solver_core::LnsFinalStatePolicy::RestoreBestKnown)
            .with_exploration(
                LnsExplorationConfig::disabled()
                    .with_startup_iterations(1)
                    .with_operator_repeat_attempts(1)
                    .with_max_sequence_depth(1),
            ),
        LnsDecisionEvidenceContext::new("run:exploration-apply", "config:exploration-apply")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run");
    let stream = report.decision_stream.expect("stream");
    let selected = stream
        .proposal_decisions()
        .find(|proposal| {
            proposal.disposition == constraint_solver_core::LnsProposalDisposition::SelectedApplied
                && matches!(
                    proposal.identity.step.execution,
                    constraint_solver_core::LnsDecisionExecutionContext::Exploration(_)
                )
        })
        .expect("exploration selected proposal")
        .identity
        .origin_token();
    assert_eq!(
        problem
            .application_callbacks()
            .iter()
            .filter(|(_role, origin)| origin == &selected)
            .cloned()
            .collect::<Vec<_>>(),
        vec![
            (
                constraint_solver_core::ProposalApplicationRole::LnsTrial,
                selected.clone(),
            ),
            (
                constraint_solver_core::ProposalApplicationRole::LnsSelected,
                selected,
            ),
        ],
        "trajectory commit and terminal restoration add no application callback"
    );
}

#[test]
fn ordinary_proposals_reject_two_way_action_permutation_between_producing_visits() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["ordinary-a", "ordinary-b"]);
    let backend = BatchBackend::new(vec![
        ("ordinary-a", vec![CandidateSpec::new("candidate:a", 9, 1)]),
        ("ordinary-b", vec![CandidateSpec::new("candidate:b", 8, 2)]),
    ]);
    let mut stream = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 2),
        LnsDecisionEvidenceContext::new("run:ordinary-swap", "config:ordinary-swap")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run")
    .decision_stream
    .expect("stream");

    swap_first_two_proposal_actions(&mut stream);
    assert_eq!(
        stream.validate(),
        Err(LnsDecisionStreamError::MismatchedProducingOperatorVisit)
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one production witness proves aliasing, causality, permutation, and behavior invariance"
)]
fn production_projection_preserves_two_evaluated_legacy_aliases_and_exact_causality() {
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_application_recorder();
    let mut selector = NamedSelector::new(vec!["root-a", "root-b"]);
    let shared = CandidateSpec::new("candidate:shared", 4, 6);
    let backend = BatchBackend::new(vec![
        ("root-a", vec![shared.clone()]),
        ("root-b", vec![shared]),
    ]);
    let context =
        LnsDecisionEvidenceContext::new("run:production-alias", "config:alias").expect("context");
    let options = LnsOptions::synthetic(17, 1)
        .with_archive(LnsArchiveOptions::elite(2))
        .with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_operator_repeat_attempts(1)
                .with_max_sequence_depth(1),
        );
    let mut report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options.clone(),
        context.clone(),
        &mut RecordingObserver::default(),
    )
    .expect("exact projection");
    let stream = report.decision_stream.take().expect("stream");
    let aliases = stream
        .proposal_decisions()
        .filter(|proposal| proposal.identity.candidate_id.as_str() == "candidate:shared")
        .collect::<Vec<_>>();
    assert_eq!(aliases.len(), 2);
    let first = aliases[0].identity.origin_token();
    let second = aliases[1].identity.origin_token();
    assert_eq!(first.outer_iteration, second.outer_iteration);
    assert_eq!(first.candidate_id, second.candidate_id);
    assert_eq!(first.assignment_fingerprint, second.assignment_fingerprint);
    assert_eq!(first.repair_pool_rank, second.repair_pool_rank);
    assert_ne!(aliases[0].identity, aliases[1].identity);
    let mut swapped_stream = stream.clone();
    replace_second_producing_visit_with_first(&mut swapped_stream);
    assert_eq!(
        swapped_stream.validate(),
        Err(LnsDecisionStreamError::MismatchedProducingOperatorVisit)
    );
    for alias in &aliases {
        let origin = alias.identity.origin_token();
        let roles = problem
            .application_callbacks()
            .iter()
            .filter(|(_role, callback_origin)| callback_origin == &origin)
            .map(|(role, _origin)| *role)
            .collect::<Vec<_>>();
        let expected = if alias.disposition == LnsProposalDisposition::SelectedApplied {
            vec![
                constraint_solver_core::ProposalApplicationRole::LnsTrial,
                constraint_solver_core::ProposalApplicationRole::LnsSelected,
            ]
        } else {
            vec![constraint_solver_core::ProposalApplicationRole::LnsTrial]
        };
        assert_eq!(
            roles, expected,
            "each aliased occurrence keeps exact causality"
        );
    }

    let promotion = stream.best_promotions().next().expect("promotion");
    assert!(
        aliases
            .iter()
            .any(|proposal| proposal.identity == promotion.causing_proposal)
    );
    let insertion = stream
        .archive_actions()
        .find(|event| event.action.kind == constraint_solver_core::LnsArchiveEventKind::Inserted)
        .expect("archive insertion");
    assert_eq!(
        insertion.entry_originating_proposal,
        insertion.causing_proposal
    );
    assert_eq!(
        insertion.causing_proposal.as_ref(),
        Some(&promotion.causing_proposal)
    );
    let swapped_identity = aliases
        .iter()
        .find(|proposal| proposal.identity != promotion.causing_proposal)
        .expect("other exact alias")
        .identity
        .clone();
    let mut malformed_actions = stream.archive_actions().cloned().collect::<Vec<_>>();
    let malformed_insert = malformed_actions
        .iter_mut()
        .find(|event| event.action.kind == constraint_solver_core::LnsArchiveEventKind::Inserted)
        .expect("insertion");
    malformed_insert.action.causing_proposal = Some(swapped_identity.origin_token());
    malformed_insert.causing_proposal = Some(swapped_identity);
    assert_eq!(
        LnsDecisionStream::validate_decision_families(
            &context,
            stream.step_decisions().cloned().collect(),
            stream.proposal_decisions().cloned().collect(),
            stream.applied_steps().cloned().collect(),
            stream.best_promotions().cloned().collect(),
            stream.trajectory_commits().cloned().collect(),
            malformed_actions,
        )
        .expect_err("inserted origin and cause must match"),
        LnsDecisionStreamError::InvalidArchiveProvenance
    );

    let mut plain_problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut plain_selector = NamedSelector::new(vec!["root-a", "root-b"]);
    let plain_shared = CandidateSpec::new("candidate:shared", 4, 6);
    let plain_backend = BatchBackend::new(vec![
        ("root-a", vec![plain_shared.clone()]),
        ("root-b", vec![plain_shared]),
    ]);
    let plain = run_lns(
        &mut plain_problem,
        &mut plain_selector,
        &plain_backend,
        options,
    )
    .expect("plain run");
    assert_eq!(
        behavior_report(&report),
        behavior_report(&plain),
        "evidence projection is behavior-inert"
    );
}

#[expect(
    clippy::unreachable,
    reason = "indexes are selected from proposal records immediately above"
)]
fn swap_first_two_proposal_actions(stream: &mut LnsDecisionStream) {
    let proposals = stream
        .events
        .iter()
        .enumerate()
        .filter_map(|(index, record)| {
            if let constraint_solver_core::LnsDecisionEvent::ProposalDecision(proposal) = record {
                Some((
                    index,
                    proposal.operator_action.clone(),
                    proposal.identity.producing_operator_visit.clone(),
                ))
            } else {
                None
            }
        })
        .take(2)
        .collect::<Vec<_>>();
    assert_eq!(
        proposals.len(),
        2,
        "fixture must expose two proposal producers"
    );
    assert_ne!(
        proposals[0].1, proposals[1].1,
        "fixture needs two distinct typed actions"
    );
    let (left, right) = stream.events.split_at_mut(proposals[1].0);
    let constraint_solver_core::LnsDecisionEvent::ProposalDecision(first) =
        &mut left[proposals[0].0]
    else {
        unreachable!("recorded proposal index")
    };
    let constraint_solver_core::LnsDecisionEvent::ProposalDecision(second) = &mut right[0] else {
        unreachable!("recorded proposal index")
    };
    std::mem::swap(&mut first.operator_action, &mut second.operator_action);
    assert_eq!(
        first.identity.producing_operator_visit.as_ref(),
        proposals[0].2.as_ref(),
        "producer identities remain untouched while actions move"
    );
    assert_eq!(
        second.identity.producing_operator_visit.as_ref(),
        proposals[1].2.as_ref(),
        "producer identities remain untouched while actions move"
    );
    assert_eq!(
        first.operator_action, proposals[1].1,
        "first producer must receive only the second typed action"
    );
    assert_eq!(
        second.operator_action, proposals[0].1,
        "second producer must receive only the first typed action"
    );
}

#[expect(
    clippy::unreachable,
    clippy::wildcard_enum_match_arm,
    reason = "indexes are selected from proposal records immediately above"
)]
fn replace_second_producing_visit_with_first(stream: &mut LnsDecisionStream) {
    let proposal_indexes = stream
        .events
        .iter()
        .enumerate()
        .filter_map(|(index, event)| {
            matches!(
                event,
                constraint_solver_core::LnsDecisionEvent::ProposalDecision(_)
            )
            .then_some(index)
        })
        .take(2)
        .collect::<Vec<_>>();
    assert_eq!(proposal_indexes.len(), 2, "fixture needs two proposals");
    let first_producer = match &stream.events[proposal_indexes[0]] {
        constraint_solver_core::LnsDecisionEvent::ProposalDecision(proposal) => proposal
            .identity
            .producing_operator_visit
            .clone()
            .expect("first producer"),
        _ => unreachable!("recorded proposal index"),
    };
    let constraint_solver_core::LnsDecisionEvent::ProposalDecision(second) =
        &mut stream.events[proposal_indexes[1]]
    else {
        unreachable!("recorded proposal index")
    };
    second.identity.producing_operator_visit = Some(first_producer);
}

#[test]
fn equal_score_wrong_state_is_not_returned_as_the_best_proposal() {
    use constraint_solver_core::{
        LnsFinalStateOutcome, LnsFinalStatePolicy, LnsLifecycleRestoreOutcome,
        LnsReturnedStateOrigin, MultiLevelAcceptancePolicyConfig, TerminalReturnedStateSource,
    };
    for (recovery_offset, expected_source, expected_compensation) in [
        (
            0,
            TerminalReturnedStateSource::LastAccepted,
            LnsLifecycleRestoreOutcome::CompensatedLatestAccepted,
        ),
        (
            -10,
            TerminalReturnedStateSource::FailedRestoreResidue,
            LnsLifecycleRestoreOutcome::FingerprintMismatch,
        ),
    ] {
        let mut problem = MultiRepairProblem::new(10)
            .with_fingerprints()
            .with_restore_offsets(vec![-8, recovery_offset]);
        let mut selector = NamedSelector::new(vec!["best", "degraded"]);
        let backend = BatchBackend::new(vec![
            ("best", vec![CandidateSpec::new("candidate:best", 4, 6)]),
            (
                "degraded",
                vec![CandidateSpec::new("candidate:degraded", 5, 5)],
            ),
        ]);
        let report = run_lns_with_decision_evidence(
            &mut problem,
            &mut selector,
            &backend,
            LnsOptions::synthetic(23, 2)
                .with_archive(LnsArchiveOptions::disabled())
                .with_acceptance(MultiLevelAcceptancePolicyConfig::late(3))
                .with_final_state_policy(LnsFinalStatePolicy::RestoreBestKnown),
            LnsDecisionEvidenceContext::new("run:wrong-best", "config:wrong-best")
                .expect("context"),
            &mut RecordingObserver::default(),
        )
        .expect("run");
        assert_eq!(report.best_score.score.values(), &[4, 0]);
        assert_eq!(report.returned_score.score.values(), &[5, 0]);
        assert_eq!(
            report.returned_state_origin,
            LnsReturnedStateOrigin::UnverifiedTerminalRecovery
        );
        assert_eq!(
            report.final_state.outcome,
            LnsFinalStateOutcome::RestoredFingerprintMismatch
        );
        assert_eq!(problem.focus, 5 + recovery_offset);
        let stream = report.decision_stream.expect("stream");
        let constraint_solver_core::LnsDecisionEvent::TerminalReturnedStateTransition(terminal) =
            stream.events.last().expect("terminal")
        else {
            panic!("terminal closure must be last");
        };
        assert_eq!(terminal.source, expected_source);
        assert_eq!(
            terminal.requested_restore_outcome,
            Some(LnsLifecycleRestoreOutcome::FingerprintMismatch)
        );
        assert_eq!(terminal.compensation_outcome, Some(expected_compensation));
    }
}

#[test]
fn equal_score_does_not_replace_best_origin_and_terminal_restore_retains_it() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["first-best", "equal-best", "degraded"]);
    let backend = BatchBackend::new(vec![
        (
            "first-best",
            vec![CandidateSpec::new("candidate:first-best", 4, 6)],
        ),
        (
            "equal-best",
            vec![CandidateSpec::new("candidate:equal-best", 4, 6)],
        ),
        (
            "degraded",
            vec![CandidateSpec::new("candidate:degraded", 5, 5)],
        ),
    ]);
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(23, 3)
            .with_archive(LnsArchiveOptions::disabled())
            .with_acceptance(constraint_solver_core::MultiLevelAcceptancePolicyConfig::late(3))
            .with_final_state_policy(constraint_solver_core::LnsFinalStatePolicy::RestoreBestKnown),
        LnsDecisionEvidenceContext::new("run:best-origin", "config:best-origin").expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run");
    assert_eq!(
        report
            .best_origin
            .as_ref()
            .map(|origin| origin.candidate_id.as_str()),
        Some("candidate:first-best")
    );
    assert_eq!(report.returned_score, report.best_score);
    let stream = report.decision_stream.expect("stream");
    let constraint_solver_core::LnsDecisionEvent::TerminalReturnedStateTransition(terminal) =
        stream.events.last().expect("terminal")
    else {
        panic!("terminal closure must be last");
    };
    assert_eq!(
        terminal.source,
        constraint_solver_core::TerminalReturnedStateSource::BestKnown
    );
    assert_eq!(
        terminal.requested_restore_outcome,
        Some(constraint_solver_core::LnsLifecycleRestoreOutcome::Restored)
    );
    assert_eq!(terminal.compensation_outcome, None);
    let promotions = stream.best_promotions().cloned().collect::<Vec<_>>();
    assert_eq!(promotions.len(), 1);
    assert_eq!(
        promotions[0].causing_proposal.candidate_id.as_str(),
        "candidate:first-best"
    );
}

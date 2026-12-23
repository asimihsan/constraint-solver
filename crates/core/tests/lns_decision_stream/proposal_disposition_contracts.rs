// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Proposal-disposition projection contracts.

use constraint_solver_core::{
    LnsDecisionEvidenceContext, LnsDecisionStream, LnsExplorationConfig, LnsOptions,
    LnsProposalDisposition, MultiLevelAcceptancePolicyConfig, run_lns_with_decision_evidence,
};

use super::{
    RecordingObserver,
    lns_multi_repair_support::{
        BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector, value_tabu_key,
    },
};

#[test]
fn proposal_dispositions_cover_stale_memory_and_acceptance_rejection() {
    let cases = [
        (
            CandidateSpec::new("candidate:stale", 0, 0).with_fingerprint("focus:other"),
            LnsProposalDisposition::Stale,
            false,
        ),
        (
            CandidateSpec::new("candidate:memory", 11, 0),
            LnsProposalDisposition::MemoryVetoed,
            true,
        ),
        (
            CandidateSpec::new("candidate:rejected", 11, 0),
            LnsProposalDisposition::AcceptanceRejected,
            false,
        ),
    ];
    for (candidate, expected, memory) in cases {
        let mut problem = MultiRepairProblem::new(10).with_fingerprints();
        if memory {
            problem = problem.with_value_tabu_keys();
        }
        let mut selector = NamedSelector::new(vec!["case"]);
        let backend = BatchBackend::new(vec![("case", vec![candidate])]);
        let mut options = LnsOptions::synthetic(29, 1);
        if memory {
            options = options
                .with_tabu_tenure(2)
                .with_initial_tabu_key(value_tabu_key(11));
        }
        let report = run_lns_with_decision_evidence(
            &mut problem,
            &mut selector,
            &backend,
            options,
            LnsDecisionEvidenceContext::new("run:disposition", "config:disposition")
                .expect("context"),
            &mut RecordingObserver::default(),
        )
        .expect("run");
        let stream = report.decision_stream.expect("stream");
        let proposal = stream.proposal_decisions().next().expect("proposal");
        proposal.validate().expect("valid projected disposition");
        assert_eq!(proposal.disposition, expected);
    }
}

#[test]
fn production_memory_veto_serializes_authoritative_global_best() {
    let mut problem = MultiRepairProblem::new(0)
        .with_soft_focus_score()
        .with_fingerprints()
        .with_value_tabu_keys();
    let mut selector = NamedSelector::new(vec!["worse", "improve", "memory"]);
    let backend = BatchBackend::new(vec![
        ("worse", vec![CandidateSpec::new("candidate:worse", 2, 0)]),
        (
            "improve",
            vec![CandidateSpec::new("candidate:improve", 1, 0)],
        ),
        ("memory", vec![CandidateSpec::new("candidate:memory", 0, 0)]),
    ]);
    let options = LnsOptions::synthetic(31, 1)
        .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
        .with_tabu_tenure(2)
        .with_initial_tabu_key(value_tabu_key(0))
        .with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_max_sequence_depth(3)
                .with_operator_repeat_attempts(1),
        );
    let stream = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        LnsDecisionEvidenceContext::new("run:memory-best", "config:memory-best").expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("memory-veto exploration run")
    .decision_stream
    .expect("stream");
    let decoded: LnsDecisionStream =
        serde_json::from_slice(&serde_json::to_vec(&stream).expect("serialize decision stream"))
            .expect("deserialize decision stream");
    decoded.validate().expect("valid decoded decision stream");
    let proposal = decoded
        .proposal_decisions()
        .find(|proposal| proposal.disposition == LnsProposalDisposition::MemoryVetoed)
        .expect("memory-veto proposal");
    assert_eq!(proposal.best_so_far_before_decision.score.values(), &[0, 0]);
}

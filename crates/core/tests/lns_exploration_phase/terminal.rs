// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Producer-derived terminal exploration-phase validation contracts.

use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct UnsupportedSweepSelector;

impl NeighborhoodSelector<PhaseToy> for UnsupportedSweepSelector {
    fn select(&mut self, _problem: &PhaseToy, _iteration: u64, _seed: u64) -> Option<Neighborhood> {
        None
    }
}

#[test]
fn producer_preflight_terminal_reports_validate() {
    let mut missing_snapshot = PhaseToy::new(10);
    missing_snapshot.snapshot_available = false;
    assert_producer_decision(
        missing_snapshot,
        SweepSelector::new(vec!["setup"]),
        LnsExplorationPhaseDecision::SnapshotUnavailable,
    );

    let mut missing_fingerprint = PhaseToy::new(10);
    missing_fingerprint.fingerprint_available = false;
    assert_producer_decision(
        missing_fingerprint,
        SweepSelector::new(vec!["setup"]),
        LnsExplorationPhaseDecision::FingerprintUnavailable,
    );

    assert_producer_decision(
        PhaseToy::new(10),
        UnsupportedSweepSelector,
        LnsExplorationPhaseDecision::UnsupportedSelector,
    );

    assert_producer_decision(
        PhaseToy::new(10),
        SweepSelector::new(Vec::new()),
        LnsExplorationPhaseDecision::NoEligibleProbes,
    );
}

#[test]
fn committed_startup_returns_its_terminal_proposal_origin() {
    let mut problem = PhaseToy::new(10);
    problem.record_search_observations();
    let mut selector = SweepSelector::new(vec!["setup", "finish"]);
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &PhaseBackend,
        LnsOptions::synthetic(47, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(4)
                .with_operator_repeat_attempts(1)
                .with_max_sequence_depth(2),
        ),
        LnsDecisionEvidenceContext::new("run:returned-origin", "config:returned-origin")
            .expect("context"),
        &mut NoopObserver,
    )
    .expect("committed startup exploration should succeed");
    problem.assert_search_observations(&report);
    let phase = report
        .exploration_phases
        .first()
        .expect("startup phase evidence");
    let selected = phase
        .selected_probe_index
        .and_then(|index| phase.probes.get(index))
        .expect("committed probe index");
    let returned_proposal = selected
        .steps
        .last()
        .and_then(|step| {
            step.candidate_evaluations
                .iter()
                .find(|candidate| candidate.selected())
        })
        .expect("committed trajectory ends at one selected proposal");

    let stream = report.decision_stream.as_ref().expect("startup stream");
    let commits: Vec<_> = stream.trajectory_commits().collect();
    let [commit] = commits.as_slice() else {
        panic!("one startup trajectory commits");
    };
    let [first, terminal] = commit.speculative_steps.as_slice() else {
        panic!("startup winner installs two applied steps");
    };
    assert_ne!(first, terminal);
    let application = stream
        .applied_steps()
        .find(|event| event.result_visit == commit.trajectory_terminal_source_visit)
        .expect("installed terminal step has its own application");
    assert_eq!(&application.step, terminal);
    let terminal_origin = application.selected_proposal.origin_token();
    assert_eq!(returned_proposal.proposal_origin, terminal_origin);
    assert_eq!(
        report.returned_state_origin,
        constraint_solver_core::LnsReturnedStateOrigin::Proposal {
            occurrence: constraint_solver_core::LnsProposalOccurrenceIdentity::from(
                &terminal_origin
            ),
        }
    );
}

fn assert_producer_decision<S>(
    mut problem: PhaseToy,
    mut selector: S,
    expected: LnsExplorationPhaseDecision,
) where
    S: NeighborhoodSelector<PhaseToy>,
{
    let report = run_lns(
        &mut problem,
        &mut selector,
        &PhaseBackend,
        LnsOptions::synthetic(43, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_operator_repeat_attempts(1),
        ),
    )
    .expect("terminal exploration producer run should succeed");
    let phase = report
        .exploration_phases
        .first()
        .expect("configured startup exploration should produce one phase");
    assert_eq!(
        phase.decision, expected,
        "producer must report the expected terminal exploration decision"
    );
    phase
        .validate()
        .expect("producer terminal exploration phase should validate");
}

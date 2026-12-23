// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Shared native and Firefox checks for actual exploration application origins.

#![expect(
    clippy::expect_used,
    unreachable_pub,
    reason = "the shared contracts require real producer evidence and are imported by both test binaries"
)]

use constraint_solver_core::{
    DecisionEvidenceBoundedSelector, EntityId, LnsDecisionEvidenceContext, LnsExplorationConfig,
    LnsExplorationProbeOutcome, LnsLifecycleEvent, LnsLifecycleObserver, LnsOptions,
    LnsProposalOccurrenceIdentity, LnsReport, LnsReturnedStateOrigin, LnsStepDecisionOutcome,
    Neighborhood, NeighborhoodSelector, OperatorSelectionSweepResult,
    OperatorSelectionTranscriptError, ProposalRealizationBound, ProposalRealizationBoundError,
    run_lns_with_decision_evidence,
};

use crate::lns_multi_repair_support::{BatchBackend, CandidateSpec, MultiRepairProblem};

struct Selector {
    continuation: bool,
    next_ordinal: u64,
}

impl NeighborhoodSelector<MultiRepairProblem> for Selector {
    fn select(
        &mut self,
        _problem: &MultiRepairProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        None
    }

    fn exploration_sweep(
        &mut self,
        problem: &MultiRepairProblem,
        _iteration: u64,
        _seed: u64,
        _rounds: u64,
    ) -> Option<Vec<Neighborhood>> {
        let names: &[&str] = match problem.focus {
            10 => &["decoy", "setup"],
            8 if self.continuation => &["finish"],
            _ => &[],
        };
        Some(
            names
                .iter()
                .map(|name| Neighborhood::new(*name, vec![EntityId::from("entity:focus")]))
                .collect(),
        )
    }
}

impl DecisionEvidenceBoundedSelector<MultiRepairProblem> for Selector {
    fn decision_evidence_proposal_bound(
        &self,
        _options: &LnsOptions,
    ) -> Result<ProposalRealizationBound, ProposalRealizationBoundError> {
        Ok(ProposalRealizationBound {
            max_realized_proposals: 1_000,
            max_operator_visits: 1_000,
        })
    }

    fn exploration_sweep_with_decision_evidence(
        &mut self,
        problem: &MultiRepairProblem,
        iteration: u64,
        seed: u64,
        rounds: u64,
    ) -> Result<OperatorSelectionSweepResult, OperatorSelectionTranscriptError> {
        let ordinal = self.next_ordinal;
        self.next_ordinal = ordinal
            .checked_add(1)
            .ok_or(OperatorSelectionTranscriptError::OccurrenceOverflow)?;
        let neighborhoods = self
            .exploration_sweep(problem, iteration, seed, rounds)
            .unwrap_or_default();
        Ok(crate::exact_single_selector::sweep_result(
            neighborhoods,
            "exploration-occurrence-selector",
            ordinal,
        ))
    }
}

struct Observer;

impl LnsLifecycleObserver for Observer {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}
}

fn run(continuation: bool) -> LnsReport {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = Selector {
        continuation,
        next_ordinal: 0,
    };
    let backend = BatchBackend::new(vec![
        ("decoy", vec![CandidateSpec::new("candidate:decoy", 20, 0)]),
        ("setup", vec![CandidateSpec::new("candidate:setup", 8, 0)]),
        ("finish", vec![CandidateSpec::new("candidate:finish", 0, 0)]),
    ]);
    run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(47, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(4)
                .with_operator_repeat_attempts(1)
                .with_max_sequence_depth(2),
        ),
        LnsDecisionEvidenceContext::new(
            "run:exploration-occurrence",
            "config:exploration-occurrence",
        )
        .expect("context"),
        &mut Observer,
    )
    .expect("startup run with actual selected application")
}

/// The barren branch's synthetic report index is not its selected application identity.
pub fn assert_barren_prefix_occurrence() {
    let report = run(false);
    let phase = report.exploration_phases.first().expect("startup phase");
    phase.validate().expect("valid phase report");
    let probe = phase
        .probes
        .iter()
        .find(|probe| probe.outcome == LnsExplorationProbeOutcome::NoContinuation)
        .expect("retained barren prefix");
    let stream = report.decision_stream.expect("decision stream");
    let mut continuations = stream
        .step_decisions()
        .filter(|step| step.outcome == LnsStepDecisionOutcome::NoContinuation);
    let continuation = continuations
        .next()
        .expect("a real no-continuation decision");
    assert!(
        continuations.next().is_none(),
        "one actual selected root has no continuation",
    );
    let mut applications = stream.applied_steps();
    let applied = applications.next().expect("a selected root application");
    assert!(
        applications.next().is_none(),
        "the barren successor did not apply another proposal",
    );
    let mut expected = applied.step.clone();
    expected.step_decision_ordinal =
        u64::try_from(probe.sequence_depth).expect("bounded fixture depth");
    let probe_ordinal = u64::try_from(probe.probe_index).expect("bounded probe ordinal");
    let applied_trajectory = expected
        .trajectory_ordinal
        .expect("the application belongs to a trajectory");
    assert_ne!(
        applied_trajectory, probe_ordinal,
        "the synthetic probe index is distinct from the applied trajectory",
    );
    assert_eq!(
        continuation.identity, expected,
        "no-continuation evidence uses the applied trajectory and exact next step",
    );
    assert_eq!(
        stream.proposal_decisions().count(),
        2,
        "the report contains only the root proposals",
    );
}

/// The installed state comes from the terminal applied occurrence, not its prefix.
pub fn assert_installed_terminal_occurrence() {
    let report = run(true);
    let stream = report.decision_stream.as_ref().expect("decision stream");
    let mut commits = stream.trajectory_commits();
    let commit = commits.next().expect("a committed startup trajectory");
    assert!(
        commits.next().is_none(),
        "exactly one startup trajectory commits"
    );
    assert_eq!(
        commit.speculative_steps.len(),
        2,
        "the winning trajectory installs one root and one continuation",
    );
    let prefix = &commit.speculative_steps[0];
    let terminal = &commit.speculative_steps[1];
    assert_ne!(
        prefix.trajectory_ordinal, terminal.trajectory_ordinal,
        "the prefix and continuation were evaluated at distinct trajectory occurrences",
    );
    let selected = stream
        .applied_steps()
        .find(|application| application.result_visit == commit.trajectory_terminal_source_visit)
        .expect("the installed visit was established by a selected application");
    assert_eq!(
        &selected.step, terminal,
        "the applied step is the trajectory tail"
    );
    assert_eq!(
        report.returned_state_origin,
        LnsReturnedStateOrigin::Proposal {
            occurrence: LnsProposalOccurrenceIdentity::from(
                &selected.selected_proposal.origin_token()
            ),
        },
        "the installed terminal occurrence supplies returned-state identity",
    );
}

// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Fresh-engine matched execution and confirmation-only mechanics disposition.

use std::num::{NonZeroU64, NonZeroUsize};

use crate::StudyBudget as _;
use crate::fixtures::rectangles::{ClusteredRectangles, Position};
use constraint_solver_example_lns_nqueens_permutation::{
    PermutationNQueens, RepermuteColumns, permutation_phase_work_budget,
};
use constraint_solver_lns::{
    AcceptancePolicy, DestroySchedule, DestroySize, DeterministicRng, Engine, IterationBudget,
    LnsProposer, MinConflictsRepair, NoQuality, Observers, RecordingRecorder, Repair as _,
    RunSequence, StoppingRule, ViolationCount,
};

use super::analysis::{classify_mechanics, secondary_signals, selected_label};
use super::projection::row_from_report;
use super::types::TrialConfiguration;
use super::{
    ExactDestroySet, FixtureDeclaration, FixtureFamily, ReadableState, ReconnaissanceError,
    ReconnaissanceProtocol, ReconnaissanceReport, RepairStream, SelectedSet, TrialRow, TrialSplit,
};

/// Runs the complete frozen protocol with immediate fixed-seed replay.
pub fn run_reconnaissance(
    protocol: &ReconnaissanceProtocol,
) -> Result<ReconnaissanceReport, ReconnaissanceError> {
    let mut rows = Vec::new();
    let mut selected_sets = Vec::new();
    for fixture in protocol.fixtures() {
        for candidate in fixture.candidate_sets() {
            for stream in protocol.selection_streams() {
                rows.push(run_checked_trial(
                    protocol,
                    fixture,
                    candidate,
                    TrialSplit::Selection,
                    stream,
                )?);
            }
        }
        selected_sets.push(SelectedSet {
            fixture_id: fixture.fixture_id().clone(),
            set_label: selected_label(fixture, &rows),
        });
    }
    for fixture in protocol.fixtures() {
        let Some(selected) = selected_sets
            .iter()
            .find(|item| item.fixture_id == *fixture.fixture_id())
        else {
            return Err(fixture_error(fixture, "selection result is absent"));
        };
        for candidate in fixture.candidate_sets().iter().filter(|candidate| {
            candidate.deterministic_comparator() || candidate.label() == &selected.set_label
        }) {
            for stream in protocol.confirmation_streams() {
                rows.push(run_checked_trial(
                    protocol,
                    fixture,
                    candidate,
                    TrialSplit::Confirmation,
                    stream,
                )?);
            }
        }
    }
    let expected_rows = protocol.trial_contract().expected_rows();
    let secondary_signals = secondary_signals(protocol, &selected_sets, &rows);
    let disposition = classify_mechanics(protocol, &selected_sets, &rows);
    Ok(ReconnaissanceReport {
        protocol_version: protocol.version().to_owned(),
        selected_sets,
        expected_rows,
        rows,
        secondary_signals,
        disposition,
    })
}

fn run_checked_trial(
    protocol: &ReconnaissanceProtocol,
    fixture: &FixtureDeclaration,
    candidate: &super::CandidateSetDeclaration,
    split: TrialSplit,
    stream: &RepairStream,
) -> Result<TrialRow, ReconnaissanceError> {
    let exact = ExactDestroySet::try_new(
        candidate.members().to_vec(),
        fixture.legal_domain(),
        fixture.exact_k(),
    )
    .map_err(|_cause| ReconnaissanceError::Candidate {
        fixture_id: fixture.fixture_id().clone(),
        set_label: candidate.label().clone(),
    })?;
    let mut first = run_trial(protocol, fixture, candidate, exact.clone(), split, stream)?;
    let replay = run_trial(protocol, fixture, candidate, exact, split, stream)?;
    first.replay_confirmed = first == replay;
    Ok(first)
}

fn run_trial(
    protocol: &ReconnaissanceProtocol,
    fixture: &FixtureDeclaration,
    candidate: &super::CandidateSetDeclaration,
    exact: ExactDestroySet,
    split: TrialSplit,
    stream: &RepairStream,
) -> Result<TrialRow, ReconnaissanceError> {
    match fixture.family() {
        FixtureFamily::AnchoredThree | FixtureFamily::ClusteredRectangles => {
            run_rectangle(protocol, fixture, candidate, exact, split, stream)
        }
        FixtureFamily::PermutationNqueens => {
            run_nqueens(protocol, fixture, candidate, exact, split, stream)
        }
    }
}

fn run_rectangle(
    protocol: &ReconnaissanceProtocol,
    fixture: &FixtureDeclaration,
    candidate: &super::CandidateSetDeclaration,
    exact: ExactDestroySet,
    split: TrialSplit,
    stream: &RepairStream,
) -> Result<TrialRow, ReconnaissanceError> {
    let problem = match fixture.family() {
        FixtureFamily::AnchoredThree => ClusteredRectangles::anchored_three(),
        FixtureFamily::ClusteredRectangles => ClusteredRectangles::study_fixture(),
        FixtureFamily::PermutationNqueens => {
            return Err(fixture_error(fixture, "rectangle runner received n-queens"));
        }
    };
    let root: Vec<Position> = fixture
        .root_values()
        .iter()
        .map(|value| (value[0], value[1]))
        .collect();
    if problem.start() != root {
        return Err(fixture_error(fixture, "rectangle start differs"));
    }
    let Some(exact_k) = NonZeroUsize::new(fixture.exact_k()) else {
        return Err(fixture_error(fixture, "exact k is zero"));
    };
    let Some(iteration_ceiling) = NonZeroU64::new(protocol.max_iterations_per_trial()) else {
        return Err(fixture_error(fixture, "trial ceiling is zero"));
    };
    let destroy = DestroySize::new(exact_k);
    let repair = MinConflictsRepair::new(exact);
    let workspace = <MinConflictsRepair<ExactDestroySet> as constraint_solver_lns::Repair<
        ClusteredRectangles,
    >>::new_workspace(&repair);
    let proposer = LnsProposer::new(repair, workspace);
    let phase_budget =
        problem.phase_work_budget(protocol.max_iterations_per_trial(), fixture.exact_k());
    let initial_work = phase_budget.remaining();
    let config = configuration(fixture, candidate, split, stream);
    let report = Engine::builder()
        .started(RunSequence::new().start_run(config))
        .problem(problem)
        .proposer(proposer)
        .observers(Observers::new(
            DestroySchedule::fixed(destroy),
            RecordingRecorder::default(),
        ))
        .initial(root.clone())
        .budget(IterationBudget::iterations(iteration_ceiling))
        .phase_work_budget(phase_budget)
        .rng(DeterministicRng::with_stream(stream.seed(), stream.label()))
        .stopping(StoppingRule::none().with_target(
            constraint_solver_lns::FeasibilityFirstScore::new(ViolationCount::new(0), NoQuality),
        ))
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal();
    Ok(row_from_report(
        fixture,
        candidate,
        split,
        stream,
        ReadableState::Rectangles(root.clone()),
        ReadableState::Rectangles(root),
        |key| ReadableState::Rectangles(key.clone()),
        initial_work,
        report,
    ))
}

fn run_nqueens(
    protocol: &ReconnaissanceProtocol,
    fixture: &FixtureDeclaration,
    candidate: &super::CandidateSetDeclaration,
    exact: ExactDestroySet,
    split: TrialSplit,
    stream: &RepairStream,
) -> Result<TrialRow, ReconnaissanceError> {
    let side = u8::try_from(fixture.legal_domain().len())
        .map_err(|_cause| fixture_error(fixture, "side does not fit u8"))?;
    let root: Vec<u8> = fixture
        .root_values()
        .iter()
        .map(|value| u8::try_from(value[0]))
        .collect::<Result<_, _>>()
        .map_err(|_cause| fixture_error(fixture, "queen row does not fit u8"))?;
    let problem = PermutationNQueens::new(side);
    let Some(exact_k) = NonZeroUsize::new(fixture.exact_k()) else {
        return Err(fixture_error(fixture, "exact k is zero"));
    };
    let Some(iteration_ceiling) = NonZeroU64::new(protocol.max_iterations_per_trial()) else {
        return Err(fixture_error(fixture, "trial ceiling is zero"));
    };
    let destroy = DestroySize::new(exact_k);
    let repair = RepermuteColumns::new(exact);
    let workspace = repair.new_workspace();
    let proposer = LnsProposer::new(repair, workspace);
    let phase_budget = permutation_phase_work_budget(side, destroy, iteration_ceiling);
    let initial_work = phase_budget.remaining();
    let config = configuration(fixture, candidate, split, stream);
    let report = Engine::builder()
        .started(RunSequence::new().start_run(config))
        .problem(problem)
        .proposer(proposer)
        .observers(Observers::new(
            DestroySchedule::fixed(destroy),
            RecordingRecorder::default(),
        ))
        .initial(root.clone())
        .budget(IterationBudget::iterations(iteration_ceiling))
        .phase_work_budget(phase_budget)
        .rng(DeterministicRng::with_stream(stream.seed(), stream.label()))
        .stopping(StoppingRule::none().with_target(
            constraint_solver_lns::FeasibilityFirstScore::new(ViolationCount::new(0), NoQuality),
        ))
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal();
    Ok(row_from_report(
        fixture,
        candidate,
        split,
        stream,
        ReadableState::PermutationNqueens(root.clone()),
        ReadableState::PermutationNqueens(root),
        |key| ReadableState::PermutationNqueens(key.clone()),
        initial_work,
        report,
    ))
}

fn configuration(
    fixture: &FixtureDeclaration,
    candidate: &super::CandidateSetDeclaration,
    split: TrialSplit,
    stream: &RepairStream,
) -> TrialConfiguration {
    TrialConfiguration::new(
        fixture.fixture_id().clone(),
        candidate.label().clone(),
        split,
        stream.clone(),
    )
}

fn fixture_error(fixture: &FixtureDeclaration, detail: &str) -> ReconnaissanceError {
    ReconnaissanceError::Fixture {
        fixture_id: fixture.fixture_id().clone(),
        detail: detail.to_owned(),
    }
}

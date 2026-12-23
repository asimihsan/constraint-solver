// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! destroy-set mechanics-reconnaissance contracts.

use std::num::NonZeroUsize;

use constraint_solver_example_lns_nqueens_permutation::PermutationNQueens;
use constraint_solver_example_lns_selector_study::fixtures::rectangles::ClusteredRectangles;
use constraint_solver_example_lns_selector_study::reconnaissance::{
    CandidateSetDeclaration, ExactDestroySet, ExactSetError, MechanicsDisposition, ReadableState,
    ReconnaissanceReport, TrialRow, TrialSplit, checked_in_protocol, classify_mechanics,
    render_markdown, run_reconnaissance,
};
use constraint_solver_lns::{
    DestroySize, DeterministicRng, RandomK, ReproducibleRng as _, RunSetupEvaluation,
    VariableSelectionWorkspace, with_selected_variables,
};

#[test]
fn exact_set_membership_has_one_canonical_repair_order() {
    let legal = [0_u32, 1, 2, 3];
    let forward = ExactDestroySet::try_new(vec![1, 3], &legal, 2).expect("valid exact set");
    let reverse = ExactDestroySet::try_new(vec![3, 1], &legal, 2).expect("valid exact set");

    assert_eq!(forward.canonical(), &[1, 3]);
    assert_eq!(reverse.canonical(), &[1, 3]);
    assert_eq!(forward.label(), reverse.label());
    assert_ne!(forward.proposed(), reverse.proposed());

    let problem = PermutationNQueens::new(4);
    let current = RunSetupEvaluation::evaluate(&problem, vec![1, 3, 0, 2])
        .into_parts()
        .0;
    let mut workspace = VariableSelectionWorkspace::new(());
    let mut rng = DeterministicRng::new(0);
    let executed = with_selected_variables(
        &problem,
        &current,
        &reverse,
        DestroySize::new(NonZeroUsize::new(2).expect("nonzero exact k")),
        &mut workspace,
        &mut rng,
        |selection, _rng| selection.ids().map(|id| id.0).collect::<Vec<_>>(),
    );
    assert_eq!(executed, vec![1, 3], "repair observes canonical order");
    assert_eq!(
        ExactDestroySet::try_new(vec![1], &legal, 2),
        Err(ExactSetError::WrongCardinality {
            expected: 2,
            actual: 1,
        })
    );
    assert_eq!(
        ExactDestroySet::try_new(vec![1, 1], &legal, 2),
        Err(ExactSetError::Duplicate { variable: 1 })
    );
    assert_eq!(
        ExactDestroySet::try_new(vec![1, 9], &legal, 2),
        Err(ExactSetError::Illegal { variable: 9 })
    );
}

#[test]
fn checked_in_protocol_separates_selection_and_confirmation_authority() {
    let protocol = checked_in_protocol().expect("checked-in protocol is valid");
    assert_eq!(protocol.version(), "destroy-set-reconnaissance-v1");
    assert_eq!(protocol.selection_streams().len(), 4);
    assert_eq!(protocol.confirmation_streams().len(), 4);
    assert!(
        protocol
            .selection_streams()
            .iter()
            .all(|selection| !protocol.confirmation_streams().contains(selection))
    );
    assert!(protocol.fixtures().iter().all(|fixture| {
        fixture.legal_domain().len() >= fixture.exact_k()
            && fixture
                .candidate_sets()
                .iter()
                .all(|set| set.members().len() == fixture.exact_k())
    }));
    let witness = protocol
        .fixtures()
        .iter()
        .find(|fixture| fixture.fixture_id().as_str() == "anchored-three")
        .expect("witness fixture exists");
    assert_eq!(
        witness
            .candidate_sets()
            .iter()
            .map(CandidateSetDeclaration::members)
            .collect::<Vec<_>>(),
        vec![&[0, 1][..], &[0, 2][..], &[1, 2][..]],
        "the three choose two witness menu is exhaustive",
    );
}

#[test]
fn frozen_random_k_sources_match_current_selector_output() {
    let protocol = checked_in_protocol().expect("checked-in protocol is valid");
    let queens = PermutationNQueens::new(8);
    let queen_root = vec![6, 4, 2, 3, 5, 0, 1, 7];
    let rectangles = ClusteredRectangles::study_fixture();
    for (fixture_id, selected_sets) in [
        (
            "permutation-nqueens-8",
            protocol
                .selection_streams()
                .iter()
                .map(|stream| selected(&queens, queen_root.clone(), 3, stream))
                .collect::<Vec<_>>(),
        ),
        (
            "clustered-rectangles-12",
            protocol
                .selection_streams()
                .iter()
                .map(|stream| selected(&rectangles, rectangles.start(), 5, stream))
                .collect::<Vec<_>>(),
        ),
    ] {
        let fixture = protocol
            .fixtures()
            .iter()
            .find(|fixture| fixture.fixture_id().as_str() == fixture_id)
            .expect("declared fixture exists");
        for (index, proposed) in selected_sets.iter().enumerate() {
            let mut canonical = proposed.clone();
            canonical.sort_unstable();
            let source = format!("RandomK/destroy-set-reconnaissance-v1/selection/{index}");
            assert!(fixture.candidate_sets().iter().any(|candidate| {
                candidate.members() == canonical
                    && candidate
                        .sources()
                        .iter()
                        .zip(candidate.proposed_orders())
                        .any(|(item, order)| item.as_str() == source && order == proposed)
            }));
        }
    }
}

#[test]
#[expect(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "one end-to-end contract test applies the complete mutant matrix to one frozen run"
)]
fn replay_state_reset_witness_and_confirmation_only_classification_hold() {
    let protocol = checked_in_protocol().expect("checked-in protocol is valid");
    let first = run_reconnaissance(&protocol).expect("reconnaissance runs");
    assert!(
        first
            .rows
            .iter()
            .all(|row| row.root_before == row.root_after)
    );
    assert!(first.rows.iter().all(|row| row.checked));
    assert!(first.rows.iter().all(|row| row.decided_scopes_exact));
    assert!(first.rows.iter().all(|row| row.replay_confirmed));
    assert_eq!(first.expected_rows, first.rows.len());

    let witness_confirmation: Vec<_> = first
        .rows
        .iter()
        .filter(|row| {
            row.fixture_id.as_str() == "anchored-three"
                && row.split == TrialSplit::Confirmation
                && row.set_label.as_str() == "1,2"
        })
        .collect();
    assert_eq!(
        witness_confirmation.len(),
        protocol.confirmation_streams().len()
    );
    assert!(witness_confirmation.iter().all(|row| row.reached_target));

    let disposition = classify_mechanics(&protocol, &first.selected_sets, &first.rows);
    assert_eq!(disposition, MechanicsDisposition::MechanicsReady);
    assert_eq!(first.disposition, disposition);

    let mut selection_mutant = first.rows.clone();
    for row in &mut selection_mutant {
        if row.split == TrialSplit::Selection {
            row.reached_target = !row.reached_target;
            row.best_violations = u32::MAX;
        }
    }
    assert_eq!(
        classify_mechanics(&protocol, &first.selected_sets, &selection_mutant),
        disposition,
        "winner selection outcomes cannot enter confirmation estimation",
    );

    let mut missing_row = first.rows.clone();
    assert!(missing_row.pop().is_some());
    assert_eq!(
        classify_mechanics(&protocol, &first.selected_sets, &missing_row),
        MechanicsDisposition::MechanicsInvalid,
    );
    let mut replay_mutant = first.rows.clone();
    replay_mutant[0].replay_confirmed = false;
    assert_eq!(
        classify_mechanics(&protocol, &first.selected_sets, &replay_mutant),
        MechanicsDisposition::MechanicsInvalid,
    );
    let invalid_mutations: [fn(&mut TrialRow); 5] = [
        |row: &mut _| row.checked = false,
        |row: &mut _| row.decided = 0,
        |row: &mut _| row.decided_scopes_exact = false,
        |row: &mut _| row.root_after = ReadableState::PermutationNqueens(Vec::new()),
        |row: &mut _| row.canonical_set.clear(),
    ];
    for mutate in invalid_mutations {
        let mut invalid = first.rows.clone();
        mutate(&mut invalid[0]);
        assert_eq!(
            classify_mechanics(&protocol, &first.selected_sets, &invalid),
            MechanicsDisposition::MechanicsInvalid,
        );
    }
    let alternate_rng = first.rows[1].boundary.terminal_rng.clone();
    let boundary_mutations: [fn(&mut TrialRow); 3] = [
        |row: &mut _| row.boundary.lifecycle_order_valid = false,
        |row: &mut _| row.boundary.engine_initial = ReadableState::Rectangles(Vec::new()),
        |row: &mut _| {
            row.terminal = constraint_solver_example_lns_selector_study::reconnaissance::TerminalKind::PhaseWorkExhausted;
        },
    ];
    for mutate in boundary_mutations {
        let mut invalid = first.rows.clone();
        mutate(&mut invalid[0]);
        assert_eq!(
            classify_mechanics(&protocol, &first.selected_sets, &invalid),
            MechanicsDisposition::MechanicsInvalid,
        );
    }
    let mut wrong_terminal_rng = first.rows.clone();
    wrong_terminal_rng[0].boundary.terminal_rng = alternate_rng.clone();
    wrong_terminal_rng[0].rng = alternate_rng;
    assert_eq!(
        classify_mechanics(&protocol, &first.selected_sets, &wrong_terminal_rng),
        MechanicsDisposition::MechanicsInvalid,
    );

    let mut diagnostic_adversary = first.rows.clone();
    for row in &mut diagnostic_adversary {
        if row.split == TrialSplit::Confirmation && row.fixture_id.as_str() != "anchored-three" {
            row.reached_target = false;
            row.best_violations = u32::MAX;
        }
    }
    assert_eq!(
        classify_mechanics(&protocol, &first.selected_sets, &diagnostic_adversary,),
        MechanicsDisposition::MechanicsReady,
        "secondary-family confirmation outcomes have no gate authority",
    );
    let witness_row = first
        .rows
        .iter()
        .position(|row| {
            row.fixture_id.as_str() == "anchored-three"
                && row.split == TrialSplit::Confirmation
                && row.set_label.as_str() == "1,2"
        })
        .expect("witness confirmation exists");
    let mut witness_mutant = first.rows.clone();
    witness_mutant[witness_row].reached_target = false;
    assert_eq!(
        classify_mechanics(&protocol, &first.selected_sets, &witness_mutant),
        MechanicsDisposition::MechanicsInconclusive,
    );
    let non_witness_row = first
        .rows
        .iter()
        .position(|row| {
            row.fixture_id.as_str() == "anchored-three"
                && row.split == TrialSplit::Confirmation
                && row.set_label.as_str() != "1,2"
        })
        .expect("non-witness confirmation exists");
    let mut uniqueness_mutant = first.rows.clone();
    uniqueness_mutant[non_witness_row].reached_target = true;
    uniqueness_mutant[non_witness_row].best_violations = 0;
    assert_eq!(
        classify_mechanics(&protocol, &first.selected_sets, &uniqueness_mutant),
        MechanicsDisposition::MechanicsInconclusive,
        "MechanicsReady requires the exhaustive witness to be unique",
    );

    let scratch = tempfile::tempdir().expect("allocate reconnaissance test scratch");
    let output = scratch.path().join("reconnaissance");
    let command = std::process::Command::new(env!("CARGO_BIN_EXE_destroy_set_reconnaissance"))
        .arg(&output)
        .output()
        .expect("run the reconnaissance command");
    assert!(
        command.status.success(),
        "reconnaissance command: {}",
        String::from_utf8_lossy(&command.stderr)
    );
    let retained: ReconnaissanceReport = serde_json::from_slice(
        &std::fs::read(output.join("reconnaissance.json")).expect("read the generated report"),
    )
    .expect("generated JSON is typed");
    assert_eq!(retained, first, "generated rows replay structurally");
    assert_eq!(
        std::fs::read_to_string(output.join("reconnaissance.md"))
            .expect("read generated markdown")
            .trim_end(),
        render_markdown(&first).trim_end(),
        "the human report is the shared projection of the typed rows",
    );
}

fn selected<P: constraint_solver_lns::VariableSelectionDomain>(
    problem: &P,
    state: P::State,
    exact_k: usize,
    stream: &constraint_solver_example_lns_selector_study::reconnaissance::RepairStream,
) -> Vec<u32> {
    let current = RunSetupEvaluation::evaluate(problem, state).into_parts().0;
    let selector = RandomK;
    let mut workspace = VariableSelectionWorkspace::new(());
    let mut rng =
        DeterministicRng::new(stream.seed()).fork("destroy-set-reconnaissance-v1/menu-selection");
    assert!(exact_k > 0, "frozen exact k must be nonzero");
    let nonzero_k = NonZeroUsize::new(exact_k).unwrap_or(NonZeroUsize::MIN);
    with_selected_variables(
        problem,
        &current,
        &selector,
        DestroySize::new(nonzero_k),
        &mut workspace,
        &mut rng,
        |selection, _rng| selection.ids().map(|id| id.0).collect(),
    )
}

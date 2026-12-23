// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Frozen menu ranking, complete-row validation, and confirmation diagnostics.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use constraint_solver_lns::{DeterministicRng, ReproducibleRng as _};

use super::exact_set::canonical_label;

use super::{
    AllowedTerminal, DestroySetId, FixtureDeclaration, FixtureFamily, FixtureId,
    MechanicsDisposition, ReconnaissanceProtocol, RepairStream, SecondarySignal, SelectedSet,
    TrialRow, TrialSplit,
};

type RowKey = (FixtureId, DestroySetId, TrialSplit, RepairStream);

/// Derives the terminal gate from frozen selected identities and confirmation rows.
#[must_use]
pub fn classify_mechanics(
    protocol: &ReconnaissanceProtocol,
    selected_sets: &[SelectedSet],
    rows: &[TrialRow],
) -> MechanicsDisposition {
    if !rows_are_complete(protocol, selected_sets, rows)
        || rows.iter().any(|row| {
            !row.checked
                || row.decided == 0
                || !row.decided_scopes_exact
                || !row.replay_confirmed
                || row.root_before != row.root_after
                || row.set_label.as_str() != canonical_label(&row.canonical_set)
                || !row_boundary_is_valid(protocol, row)
        })
    {
        return MechanicsDisposition::MechanicsInvalid;
    }
    let Some(witness) = protocol
        .fixtures()
        .iter()
        .find(|fixture| fixture.family() == FixtureFamily::AnchoredThree)
    else {
        return MechanicsDisposition::MechanicsInvalid;
    };
    let Some(expected) = witness.expected_witness_set() else {
        return MechanicsDisposition::MechanicsInvalid;
    };
    let expected_label = canonical_label(expected);
    let selected = selected_sets
        .iter()
        .find(|item| item.fixture_id == *witness.fixture_id());
    if selected.map(|item| item.set_label.as_str()) != Some(expected_label.as_str()) {
        return MechanicsDisposition::MechanicsInconclusive;
    }
    let confirmations: Vec<_> = rows
        .iter()
        .filter(|row| {
            row.fixture_id == *witness.fixture_id() && row.split == TrialSplit::Confirmation
        })
        .collect();
    let expected_confirmation_rows =
        witness.candidate_sets().len() * protocol.confirmation_streams().len();
    if confirmations.len() == expected_confirmation_rows
        && confirmations.iter().all(|row| {
            if row.set_label.as_str() == expected_label {
                row.reached_target
            } else {
                !row.reached_target
            }
        })
    {
        MechanicsDisposition::MechanicsReady
    } else {
        MechanicsDisposition::MechanicsInconclusive
    }
}

pub(super) fn selected_label(fixture: &FixtureDeclaration, rows: &[TrialRow]) -> DestroySetId {
    let mut ranked: Vec<_> = fixture
        .candidate_sets()
        .iter()
        .map(|candidate| {
            let (reached, violations) = rows
                .iter()
                .filter(|row| {
                    row.fixture_id == *fixture.fixture_id()
                        && row.split == TrialSplit::Selection
                        && row.set_label == *candidate.label()
                })
                .fold((0_usize, 0_u64), |(reached, violations), row| {
                    (
                        reached + usize::from(row.reached_target),
                        violations + u64::from(row.best_violations),
                    )
                });
            (Reverse(reached), violations, candidate.label().clone())
        })
        .collect();
    ranked.sort();
    ranked[0].2.clone()
}

pub(super) fn secondary_signals(
    protocol: &ReconnaissanceProtocol,
    selected_sets: &[SelectedSet],
    rows: &[TrialRow],
) -> Vec<SecondarySignal> {
    let mut signals = Vec::new();
    for fixture in protocol
        .fixtures()
        .iter()
        .filter(|fixture| fixture.family() != FixtureFamily::AnchoredThree)
    {
        let Some(selected) = selected_sets
            .iter()
            .find(|item| item.fixture_id == *fixture.fixture_id())
        else {
            continue;
        };
        for comparator in fixture.candidate_sets().iter().filter(|candidate| {
            candidate.deterministic_comparator() && *candidate.label() != selected.set_label
        }) {
            let selected_rows = confirmation_by_stream(rows, fixture, &selected.set_label);
            let comparator_rows = confirmation_by_stream(rows, fixture, comparator.label());
            let mut wins = 0;
            let mut ties = 0;
            let mut losses = 0;
            for stream in protocol.confirmation_streams() {
                let left = selected_rows[stream];
                let right = comparator_rows[stream];
                match endpoint(left).cmp(&endpoint(right)) {
                    std::cmp::Ordering::Less => wins += 1,
                    std::cmp::Ordering::Equal => ties += 1,
                    std::cmp::Ordering::Greater => losses += 1,
                }
            }
            signals.push(SecondarySignal {
                fixture_id: fixture.fixture_id().clone(),
                selected_set: selected.set_label.clone(),
                comparator_set: comparator.label().clone(),
                wins,
                ties,
                losses,
            });
        }
    }
    signals
}

fn rows_are_complete(
    protocol: &ReconnaissanceProtocol,
    selected_sets: &[SelectedSet],
    rows: &[TrialRow],
) -> bool {
    let Some(expected) = expected_row_keys(protocol, selected_sets) else {
        return false;
    };
    let actual: BTreeSet<_> = rows
        .iter()
        .map(|row| {
            (
                row.fixture_id.clone(),
                row.set_label.clone(),
                row.split,
                row.stream.clone(),
            )
        })
        .collect();
    rows.len() == protocol.trial_contract().expected_rows()
        && actual.len() == rows.len()
        && actual == expected
}

fn row_boundary_is_valid(protocol: &ReconnaissanceProtocol, row: &TrialRow) -> bool {
    let expected_start =
        DeterministicRng::with_stream(row.stream.seed(), row.stream.label()).evidence();
    let allowed_terminal = match row.terminal {
        super::TerminalKind::TargetReached => Some(AllowedTerminal::TargetReached),
        super::TerminalKind::BudgetExhausted => Some(AllowedTerminal::BudgetExhausted),
        super::TerminalKind::FeasibilityReached
        | super::TerminalKind::PhaseWorkExhausted
        | super::TerminalKind::PhaseWorkAccountingRejected
        | super::TerminalKind::ContractViolation
        | super::TerminalKind::Abandoned
        | super::TerminalKind::Stagnated => None,
    };
    row.boundary.lifecycle_order_valid
        && row.boundary.engine_initial == row.root_before
        && row.boundary.start_rng == expected_start
        && row.boundary.terminal_rng == row.rng
        && row.boundary.terminal_rng.algorithm == row.boundary.start_rng.algorithm
        && row.boundary.terminal_rng.seed == row.boundary.start_rng.seed
        && row.boundary.terminal_rng.stream_id == row.boundary.start_rng.stream_id
        && row.rng.draws >= row.boundary.start_rng.draws
        && allowed_terminal.is_some_and(|terminal| {
            protocol
                .trial_contract()
                .allowed_terminals()
                .contains(&terminal)
        })
}

fn expected_row_keys(
    protocol: &ReconnaissanceProtocol,
    selected_sets: &[SelectedSet],
) -> Option<BTreeSet<RowKey>> {
    let mut expected = BTreeSet::new();
    for fixture in protocol.fixtures() {
        for candidate in fixture.candidate_sets() {
            for stream in protocol.selection_streams() {
                expected.insert((
                    fixture.fixture_id().clone(),
                    candidate.label().clone(),
                    TrialSplit::Selection,
                    stream.clone(),
                ));
            }
        }
        let selected = selected_sets
            .iter()
            .find(|item| item.fixture_id == *fixture.fixture_id())?;
        for candidate in fixture.candidate_sets().iter().filter(|candidate| {
            candidate.deterministic_comparator() || *candidate.label() == selected.set_label
        }) {
            for stream in protocol.confirmation_streams() {
                expected.insert((
                    fixture.fixture_id().clone(),
                    candidate.label().clone(),
                    TrialSplit::Confirmation,
                    stream.clone(),
                ));
            }
        }
    }
    Some(expected)
}

fn confirmation_by_stream<'row>(
    rows: &'row [TrialRow],
    fixture: &FixtureDeclaration,
    set_label: &DestroySetId,
) -> BTreeMap<RepairStream, &'row TrialRow> {
    rows.iter()
        .filter(|row| {
            row.fixture_id == *fixture.fixture_id()
                && row.split == TrialSplit::Confirmation
                && row.set_label == *set_label
        })
        .map(|row| (row.stream.clone(), row))
        .collect()
}

fn endpoint(row: &TrialRow) -> (bool, u32, u64) {
    (!row.reached_target, row.best_violations, row.iterations)
}

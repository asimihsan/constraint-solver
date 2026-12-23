// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_lns::DeterministicRng;

use super::*;
use crate::scheduling_headroom::protocol::checked_in_protocol;
use crate::scheduling_headroom::types::{
    CheckerEvidence, EngineOutcome, RootId, TerminalKind, TrialKey, WorkEvidence,
};

#[expect(
    clippy::too_many_arguments,
    reason = "the row fixture names every complete key dimension and outcome operand"
)]
fn row(
    protocol: &HeadroomProtocol,
    group_index: usize,
    set: usize,
    split: TrialSplit,
    stream_index: usize,
    role: SetRole,
    loss: u64,
) -> TrialRow {
    let group = &protocol.groups()[group_index];
    let stream = match split {
        TrialSplit::Selection => &protocol.selection_streams()[stream_index],
        TrialSplit::Confirmation => &protocol.confirmation_streams()[stream_index],
    };
    TrialRow {
        key: TrialKey {
            group: group.key(),
            set: SetId::new(format!("set-{set:02}")),
            split,
            stream: stream.label.clone(),
        },
        root: RootId::new(group.root.as_str()),
        exact_k: group.exact_k,
        set_role: role,
        selection_rank: (split == TrialSplit::Selection)
            .then_some(u32::try_from(set).unwrap_or(u32::MAX)),
        canonical_members: if group.exact_k == 2 {
            vec![0, u32::try_from(set + 1).unwrap()]
        } else {
            vec![0, 1, u32::try_from(set + 2).unwrap()]
        },
        engine: EngineOutcome {
            feasible: loss == 0,
            objective: loss,
            violations: 0,
            iterations: 1,
            terminal: TerminalKind::Feasible,
        },
        checker: CheckerEvidence {
            feasible: loss == 0,
            objective: loss,
            violations: 0,
            complete: true,
            agrees_with_engine: true,
        },
        work: WorkEvidence::default(),
        rng: DeterministicRng::with_stream(stream.seed, stream.label.as_str()).evidence(),
        replay_confirmed: true,
        root_unchanged: true,
        canonical_repair_order: true,
    }
}

fn complete(
    protocol: &HeadroomProtocol,
    selected_loss: u64,
    comparator_loss: u64,
) -> Vec<TrialRow> {
    let mut rows = Vec::new();
    for group_index in 0..protocol.groups().len() {
        for set in 0..protocol.sets_per_group() {
            let role = if set == 1 {
                SetRole::DeterministicComparator
            } else {
                SetRole::Proposed
            };
            for stream in 0..4 {
                rows.push(row(
                    protocol,
                    group_index,
                    set,
                    TrialSplit::Selection,
                    stream,
                    role,
                    if set == 0 {
                        0
                    } else {
                        u64::try_from(set).unwrap_or(u64::MAX).saturating_add(10)
                    },
                ));
            }
            for stream in 0..4 {
                let loss = if set == 0 {
                    selected_loss
                } else if set == 1 {
                    comparator_loss
                } else {
                    100
                };
                rows.push(row(
                    protocol,
                    group_index,
                    set,
                    TrialSplit::Confirmation,
                    stream,
                    role,
                    loss,
                ));
            }
        }
    }
    rows
}

#[test]
fn row_order_is_invariant_and_tie_breaks_readably() {
    let protocol = checked_in_protocol().expect("checked fixture");
    let mut rows = complete(&protocol, 1, 1);
    let expected = analyze(&protocol, &rows);
    rows.reverse();
    assert_eq!(expected, analyze(&protocol, &rows));
    assert_eq!(expected.classification, Classification::NoHeadroom);
}

#[test]
fn duplicate_or_mutated_stream_is_invalid() {
    let protocol = checked_in_protocol().expect("checked fixture");
    let mut rows = complete(&protocol, 1, 10);
    rows[0].key.stream = protocol.confirmation_streams()[0].label.clone();
    assert_eq!(
        analyze(&protocol, &rows).classification,
        Classification::Invalid
    );
    rows[0].key.stream = protocol.selection_streams()[0].label.clone();
    rows.push(rows[0].clone());
    assert_eq!(
        analyze(&protocol, &rows).classification,
        Classification::Invalid
    );
}

#[test]
fn objective_above_declared_bound_is_invalid() {
    let protocol = checked_in_protocol().expect("checked fixture");
    let mut rows = complete(&protocol, 1, 2);
    let bound = protocol.groups()[0].objective_upper_bound;
    rows[0].engine.objective = bound.saturating_add(1);
    rows[0].checker.objective = bound.saturating_add(1);
    assert_eq!(
        analyze(&protocol, &rows).classification,
        Classification::Invalid
    );
}

#[test]
fn aggregate_confirmation_loss_remains_feasibility_first() {
    let protocol = checked_in_protocol().expect("checked fixture");
    let group_key = protocol.groups()[0].key();
    let bound = protocol.groups()[0].objective_upper_bound;
    let mut rows = complete(&protocol, 0, 0);

    let mut changed_one = false;
    for row in rows.iter_mut().filter(|row| {
        row.key.group == group_key
            && row.key.set == SetId::new("set-00")
            && row.key.split == TrialSplit::Confirmation
    }) {
        if !changed_one {
            row.engine.feasible = false;
            row.engine.terminal = TerminalKind::BudgetExhausted;
            row.engine.violations = 1;
            row.checker.feasible = false;
            row.checker.violations = 1;
            changed_one = true;
        }
    }
    for row in rows.iter_mut().filter(|row| {
        row.key.group == group_key
            && row.key.set == SetId::new("set-01")
            && row.key.split == TrialSplit::Confirmation
    }) {
        row.engine.objective = bound;
        row.checker.objective = bound;
    }

    let group_rows: Vec<_> = rows
        .iter()
        .filter(|row| row.key.group == group_key)
        .collect();
    let proposed_loss = confirmation_loss(&group_rows, &SetId::new("set-00"), bound);
    let comparator_loss = confirmation_loss(&group_rows, &SetId::new("set-01"), bound);
    assert!(proposed_loss > comparator_loss);
}

#[test]
fn threshold_and_positive_bootstrap_are_distinct_requirements() {
    let protocol = checked_in_protocol().expect("checked fixture");
    let rows = complete(&protocol, 1, 2);
    let report = analyze(&protocol, &rows);
    assert_eq!(report.classification, Classification::Headroom);
    assert_eq!(report.threshold_groups, protocol.groups().len());
    assert!(report.bootstrap_lower_bound_basis_points.unwrap() > 0);
}

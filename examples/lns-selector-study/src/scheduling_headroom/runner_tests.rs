// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::num::NonZeroU64;

use constraint_solver_example_lns_employee_scheduling::{
    ScheduleProblem, ScheduleProposer, check_schedule, phase_work_budget,
};
use constraint_solver_lns::{
    AcceptancePolicy, DeterministicRng, Engine, IterationBudget, LifecycleEvent, NoPolicy,
    Observers, RecordingRecorder, RunSequence, StoppingRule, TransactionOutcome,
};

use super::*;
use crate::scheduling_headroom::checked_in_protocol;

#[test]
fn matched_exact_two_sets_diverge_beyond_the_single_cell_ablation() {
    let protocol = checked_in_protocol().expect("checked protocol");
    let report = run_headroom_probe(&protocol).expect("complete probe");
    let mut witness = None;
    for group in protocol.groups().iter().filter(|group| group.exact_k == 2) {
        for stream in protocol.confirmation_streams() {
            let rows: Vec<_> = report
                .rows
                .iter()
                .filter(|row| {
                    row.key.group == group.key()
                        && row.key.split == TrialSplit::Confirmation
                        && row.key.stream == stream.label
                })
                .collect();
            for (position, left) in rows.iter().enumerate() {
                if let Some(right) = rows[position + 1..].iter().find(|right| {
                    (left.checker.violations, left.checker.objective)
                        != (right.checker.violations, right.checker.objective)
                }) {
                    witness = Some((group, stream, *left, *right));
                    break;
                }
            }
            if witness.is_some() {
                break;
            }
        }
        if witness.is_some() {
            break;
        }
    }
    let (group, stream, left, right) = witness.expect("probe must retain an exact-two interaction");
    assert_ne!(left.canonical_members, right.canonical_members);
    assert_ne!(
        (left.checker.violations, left.checker.objective),
        (right.checker.violations, right.checker.objective)
    );

    let family = probe_family().expect("probe family");
    let group_index = protocol
        .groups()
        .iter()
        .position(|candidate| candidate.key() == group.key())
        .expect("group position");
    let instance_index = group_index.checked_div(2).unwrap_or(usize::MAX);
    let training = family.training();
    let instance = &training[instance_index].instance;
    let root = root_for_group(instance, group, group_index).expect("replayed root");
    let run_ablation = || {
        let problem = ScheduleProblem::new(instance.clone());
        let budget = phase_work_budget(&problem, 1);
        let result = Engine::builder()
            .started(RunSequence::new().start_run(group.key()))
            .problem(problem)
            .proposer(ScheduleProposer)
            .observers(Observers::new(NoPolicy, RecordingRecorder::default()))
            .initial(root.clone())
            .budget(IterationBudget::iterations(NonZeroU64::new(1).unwrap()))
            .phase_work_budget(budget)
            .rng(DeterministicRng::with_stream(
                stream.seed,
                stream.label.as_str(),
            ))
            .stopping(StoppingRule::none())
            .acceptance(AcceptancePolicy::greedy())
            .build()
            .run_to_terminal();
        let decided = result
            .recorder()
            .events()
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    LifecycleEvent::Transaction(transaction)
                        if matches!(transaction.outcome, TransactionOutcome::Decided(_))
                )
            })
            .count();
        assert_eq!(decided, 1);
        let checked = check_schedule(instance, result.current.state());
        (checked.feasible, checked.failures.len(), checked.quality)
    };
    let left_ablation = run_ablation();
    let right_ablation = run_ablation();
    assert_eq!(
        left_ablation, right_ablation,
        "the set-blind ablation has the same checked endpoint for both witnesses"
    );
}

#[test]
fn selection_loss_is_strictly_feasibility_first() {
    let more_feasible = SelectionLoss {
        violations: 12,
        objective: 4 * 3_024,
    };
    let less_feasible = SelectionLoss {
        violations: 13,
        objective: 0,
    };
    assert!(more_feasible < less_feasible);
}

// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS anti-cycling and tabu-memory contract tests.

use constraint_solver_core::{
    AcceptanceOutcome, CompoundNeighborhoodSelector, EntityId, LnsMemoryOptions, LnsOptions,
    LnsRepairStatus, MultiLevelAcceptancePolicyConfig, SelectorSlot, StopReason, TabuKey, run_lns,
};

#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_memory_terminal.rs"]
mod lns_memory_terminal;

use lns_memory_support::{
    FOCUS, MemoryProblem, TabuMode, ValueBackend, ValueSelector, fingerprint_for_value,
};

#[test]
fn repeat_detection_rejects_a_candidate_that_revisits_the_seed_fingerprint() {
    let mut problem = MemoryProblem::new(2, TabuMode::None);
    let mut selector = ValueSelector::new(vec![1, 2]);
    let backend = ValueBackend;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 2).with_repeat_window(4),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus(), 1);
    assert_eq!(report.accepted_count, 1);
    assert_eq!(report.rejected_count, 1);
    assert_eq!(report.stop_reason, StopReason::IterationLimit);
    assert_eq!(report.iterations.len(), 2);
    assert!(!report.iterations[1].accepted);
    assert_eq!(report.iterations[1].acceptance, None);
    let Some(memory) = report.iterations[1].memory.as_ref() else {
        panic!("expected repeated-state memory evidence");
    };
    let Some(repeat) = memory.repeat.as_ref() else {
        panic!("expected repeated-state report");
    };
    assert!(repeat.repeated);
    assert_eq!(repeat.previous_iteration, None);
    assert_eq!(repeat.current_score.score.values()[0], 1);
    assert_eq!(repeat.candidate_score.score.values()[0], 2);
    assert_eq!(repeat.best_score.score.values()[0], 1);
}

#[test]
fn bounded_repeat_window_evicts_old_fingerprints_deterministically() {
    let mut problem = MemoryProblem::new(3, TabuMode::None);
    let mut selector = ValueSelector::new(vec![2, 1, 3]);
    let backend = ValueBackend;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 3).with_repeat_window(2),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus(), 1);
    assert_eq!(report.accepted_count, 2);
    assert_eq!(report.rejected_count, 1);
    assert_eq!(report.stop_reason, StopReason::IterationLimit);
    let Some(memory) = report.iterations[2].memory.as_ref() else {
        panic!("expected repeat-check memory evidence");
    };
    let Some(repeat) = memory.repeat.as_ref() else {
        panic!("expected repeat-state report");
    };
    assert!(!repeat.repeated);
    assert_eq!(repeat.fingerprint, fingerprint_for_value(3));
    let Some(acceptance) = report.iterations[2].acceptance.as_ref() else {
        panic!("expected normal acceptance evidence after eviction");
    };
    assert_eq!(acceptance.outcome, AcceptanceOutcome::Rejected);
}

#[test]
fn tabu_memory_rejects_repeated_entity_key_without_backend_failure() {
    let mut problem = MemoryProblem::new(5, TabuMode::Entity);
    let mut selector = ValueSelector::new(vec![4, 6]);
    let backend = ValueBackend;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 2).with_tabu_tenure(3),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus(), 4);
    assert_eq!(report.accepted_count, 1);
    assert_eq!(report.rejected_count, 1);
    assert!(matches!(
        report.iterations[1].repair_status,
        LnsRepairStatus::Built {
            outcome: constraint_solver_core::LnsBuiltRepairStatus::Repaired,
            ..
        }
    ));
    assert_eq!(report.iterations[1].acceptance, None);
    let Some(memory) = report.iterations[1].memory.as_ref() else {
        panic!("expected tabu memory evidence");
    };
    let Some(tabu) = memory.tabu.as_ref() else {
        panic!("expected tabu report");
    };
    assert!(tabu.rejected);
    assert!(!tabu.aspiration);
    assert_eq!(tabu.hit_keys, vec![TabuKey::Entity(EntityId::from(FOCUS))]);
}

#[test]
fn one_iteration_tabu_tenure_rejects_the_next_lns_iteration() {
    let mut problem = MemoryProblem::new(5, TabuMode::Entity);
    let mut selector = ValueSelector::new(vec![4, 6]);
    let backend = ValueBackend;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 2).with_tabu_tenure(1),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus(), 4);
    assert_eq!(report.accepted_count, 1);
    assert_eq!(report.rejected_count, 1);
    assert_eq!(report.iterations[1].acceptance, None);
    let Some(memory) = report.iterations[1].memory.as_ref() else {
        panic!("expected tenure-one tabu memory evidence");
    };
    let Some(tabu) = memory.tabu.as_ref() else {
        panic!("expected tenure-one tabu report");
    };
    assert_eq!(tabu.tenure, 1);
    assert!(tabu.rejected);
}

#[test]
fn tabu_aspiration_accepts_candidate_that_beats_best_score() {
    let mut problem = MemoryProblem::new(5, TabuMode::Entity);
    let mut selector = ValueSelector::new(vec![4, 0]);
    let backend = ValueBackend;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 2).with_tabu_tenure(3),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus(), 0);
    assert_eq!(report.accepted_count, 2);
    assert_eq!(report.rejected_count, 0);
    assert!(report.iterations[1].accepted);
    let Some(memory) = report.iterations[1].memory.as_ref() else {
        panic!("expected tabu memory evidence");
    };
    let Some(tabu) = memory.tabu.as_ref() else {
        panic!("expected tabu report");
    };
    assert!(!tabu.rejected);
    assert!(tabu.aspiration);
    assert_eq!(tabu.hit_keys, vec![TabuKey::Entity(EntityId::from(FOCUS))]);
}

#[test]
fn late_acceptance_and_tabu_memory_are_composable() {
    let backend = ValueBackend;
    let mut allowed_problem = MemoryProblem::new(3, TabuMode::None);
    let mut allowed_selector = ValueSelector::new(vec![2, 3]);

    let allowed_report = run_lns(
        &mut allowed_problem,
        &mut allowed_selector,
        &backend,
        LnsOptions::synthetic(17, 2).with_acceptance(MultiLevelAcceptancePolicyConfig::late(2)),
    )
    .expect("LNS run should succeed");

    assert_eq!(allowed_problem.focus(), 3);
    assert_eq!(allowed_report.accepted_count, 2);
    let Some(allowed_acceptance) = allowed_report.iterations[1].acceptance.as_ref() else {
        panic!("expected late-acceptance evidence");
    };
    assert_eq!(
        allowed_acceptance.outcome,
        AcceptanceOutcome::AcceptedNonImprovement
    );

    let mut tabu_problem = MemoryProblem::new(3, TabuMode::Entity);
    let mut tabu_selector = ValueSelector::new(vec![2, 3]);
    let tabu_report = run_lns(
        &mut tabu_problem,
        &mut tabu_selector,
        &backend,
        LnsOptions::synthetic(17, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_tabu_tenure(3),
    )
    .expect("LNS run should succeed");

    assert_eq!(tabu_problem.focus(), 2);
    assert_eq!(tabu_report.accepted_count, 1);
    assert_eq!(tabu_report.rejected_count, 1);
    assert_eq!(tabu_report.iterations[1].acceptance, None);
    let Some(memory) = tabu_report.iterations[1].memory.as_ref() else {
        panic!("expected tabu memory evidence");
    };
    assert!(memory.tabu.as_ref().is_some_and(|tabu| tabu.rejected));
}

#[test]
fn zero_memory_options_preserve_normal_acceptance_path() {
    let mut problem = MemoryProblem::new(5, TabuMode::Entity);
    let mut selector = ValueSelector::new(vec![4, 6]);
    let backend = ValueBackend;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 2),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus(), 4);
    assert_eq!(report.accepted_count, 1);
    assert_eq!(report.rejected_count, 1);
    let Some(acceptance) = report.iterations[1].acceptance.as_ref() else {
        panic!("expected acceptance evidence without enabled memory");
    };
    assert_eq!(acceptance.outcome, AcceptanceOutcome::Rejected);
}

#[test]
fn memory_rejection_feedback_reaches_compound_selector_stats() {
    let mut problem = MemoryProblem::new(5, TabuMode::MoveByValue);
    let mut selector = CompoundNeighborhoodSelector::sequence("compound").with_slot(
        SelectorSlot::new("memory-slot", ValueSelector::new(vec![4, 4])),
    );
    let backend = ValueBackend;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 2).with_tabu_tenure(3),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus(), 4);
    assert_eq!(report.rejected_count, 1);
    assert_eq!(
        selector.stats("memory-slot").map(|stats| stats.rejected),
        Some(1)
    );
    let Some(memory) = report.iterations[1].memory.as_ref() else {
        panic!("expected memory-rejection evidence");
    };
    assert!(memory.tabu.as_ref().is_some_and(|tabu| tabu.rejected));
}

#[test]
fn state_fingerprint_tabu_keys_are_domain_supplied_and_reported() {
    let mut problem = MemoryProblem::new(5, TabuMode::StateByValue);
    let mut selector = ValueSelector::new(vec![4, 4]);
    let backend = ValueBackend;
    let expected_key = TabuKey::State(fingerprint_for_value(4));

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 2).with_memory(LnsMemoryOptions::disabled().with_tabu_tenure(3)),
    )
    .expect("LNS run should succeed");

    let Some(memory) = report.iterations[1].memory.as_ref() else {
        panic!("expected state-fingerprint tabu evidence");
    };
    let Some(tabu) = memory.tabu.as_ref() else {
        panic!("expected state-fingerprint tabu report");
    };
    assert_eq!(tabu.keys, vec![expected_key.clone()]);
    assert_eq!(tabu.hit_keys, vec![expected_key]);
}

#[test]
fn not_worse_acceptance_takes_equal_score_sideways_move() {
    let mut problem = MemoryProblem::new(2, TabuMode::None);
    let mut selector = ValueSelector::new(vec![-2]);
    let backend = ValueBackend;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 1)
            .with_repeat_window(4)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::not_worse()),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus(), -2);
    assert_eq!(report.accepted_count, 1);
    assert_eq!(report.rejected_count, 0);
    let Some(acceptance) = report.iterations[0].acceptance.as_ref() else {
        panic!("expected acceptance evidence for the sideways move");
    };
    assert_eq!(
        acceptance.outcome,
        AcceptanceOutcome::AcceptedNonImprovement
    );
    assert_eq!(
        acceptance.reason,
        constraint_solver_core::AcceptanceReason::EqualsCurrent
    );
}

#[test]
fn not_worse_acceptance_cannot_cycle_back_to_remembered_fingerprint() {
    let mut problem = MemoryProblem::new(2, TabuMode::None);
    let mut selector = ValueSelector::new(vec![-2, 2]);
    let backend = ValueBackend;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 2)
            .with_repeat_window(4)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::not_worse()),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus(), -2);
    assert_eq!(report.accepted_count, 1);
    assert_eq!(report.rejected_count, 1);
    assert_eq!(report.stop_reason, StopReason::IterationLimit);
    assert!(!report.iterations[1].accepted);
    assert_eq!(report.iterations[1].acceptance, None);
    let Some(memory) = report.iterations[1].memory.as_ref() else {
        panic!("expected repeated-state memory evidence");
    };
    let Some(repeat) = memory.repeat.as_ref() else {
        panic!("expected repeated-state report");
    };
    assert!(repeat.repeated);
    assert_eq!(repeat.fingerprint, fingerprint_for_value(2));
}

#[test]
fn not_worse_acceptance_without_repeat_detection_cycles_until_iteration_budget() {
    // The policy docs warn that sideways moves can revisit earlier states
    // unless repeat detection is enabled. With the default memory options
    // (repeat detection disabled) a plateau oscillation is accepted every
    // iteration and the run still terminates via the iteration budget.
    let mut problem = MemoryProblem::new(2, TabuMode::None);
    let mut selector = ValueSelector::new(vec![-2, 2, -2, 2]);
    let backend = ValueBackend;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 4).with_acceptance(MultiLevelAcceptancePolicyConfig::not_worse()),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.accepted_count, 4);
    assert_eq!(report.rejected_count, 0);
    assert_eq!(report.stop_reason, StopReason::IterationLimit);
}

#[test]
fn not_worse_acceptance_still_rejects_strictly_worse_candidates() {
    let mut problem = MemoryProblem::new(2, TabuMode::None);
    let mut selector = ValueSelector::new(vec![3]);
    let backend = ValueBackend;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 1)
            .with_repeat_window(4)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::not_worse()),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus(), 2);
    assert_eq!(report.accepted_count, 0);
    assert_eq!(report.rejected_count, 1);
    let Some(acceptance) = report.iterations[0].acceptance.as_ref() else {
        panic!("expected acceptance evidence for the rejected move");
    };
    assert_eq!(acceptance.outcome, AcceptanceOutcome::Rejected);
    assert_eq!(
        acceptance.reason,
        constraint_solver_core::AcceptanceReason::StrictlyWorseThanCurrent
    );
}

/// Conformance law: a repeated state disqualifies the candidate, never the run.
///
/// Sabharwal et al. prescribe not *revisiting* a terminal state; nothing in the
/// corpus says a revisit should abandon the search. Terminating on the first
/// fully-repeated iteration spends the entire remaining budget on one visit,
/// even though the next iteration selects a different neighborhood and can
/// reach fresh states. This is the same defect class as an unsupported
/// operator consuming the run, and it had the same symptom: it read as "the
/// search is too weak" while killing five of eleven corpus diagrams, one of
/// them mid-descent from 14 violations to 1.
#[test]
fn a_repeated_state_leaves_the_remaining_budget_to_the_search() {
    let horizon = 6;
    let mut problem = MemoryProblem::new(2, TabuMode::None);
    // Replays the same two values, so every iteration past the first revisits a
    // remembered fingerprint: the worst case for a repeat-triggered stop.
    let mut selector = ValueSelector::new(vec![1, 2, 1, 2, 1, 2]);
    let backend = ValueBackend;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, horizon).with_repeat_window(4),
    )
    .expect("LNS run should succeed");

    assert_ne!(
        report.stop_reason,
        StopReason::NoAcceptedMove,
        "a repeat must not masquerade as an exhausted neighborhood: {report:#?}"
    );
    assert_eq!(
        report.iterations.len(),
        usize::try_from(horizon).expect("horizon fits usize"),
        "every iteration must still be attempted: {report:#?}"
    );
    assert!(
        report.iterations.iter().any(|iteration| iteration
            .memory
            .as_ref()
            .and_then(|memory| memory.repeat.as_ref())
            .is_some_and(|repeat| repeat.repeated)),
        "the fixture must actually exercise repeat detection: {report:#?}"
    );
}

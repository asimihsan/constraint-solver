// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Initial LNS tabu-memory seed tests.

use constraint_solver_core::{LnsOptions, run_lns};

#[path = "support/lns_memory.rs"]
mod lns_memory_support;

use lns_memory_support::{MemoryProblem, TabuMode, ValueBackend, ValueSelector, move_key};

#[test]
fn initial_move_tabu_key_rejects_first_non_improving_candidate() {
    let key = move_key(6);
    let mut problem = MemoryProblem::new(5, TabuMode::MoveByValue);
    let mut selector = ValueSelector::new(vec![6]);
    let backend = ValueBackend;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 1)
            .with_tabu_tenure(3)
            .with_initial_tabu_key(key.clone()),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus(), 5);
    assert_eq!(report.accepted_count, 0);
    assert_eq!(report.rejected_count, 1);
    assert!(!report.iterations[0].accepted);
    assert_eq!(report.iterations[0].acceptance, None);
    let Some(memory) = report.iterations[0].memory.as_ref() else {
        panic!("expected initial tabu memory evidence");
    };
    let Some(tabu) = memory.tabu.as_ref() else {
        panic!("expected initial tabu report");
    };
    assert_eq!(tabu.keys, vec![key.clone()]);
    assert_eq!(tabu.hit_keys, vec![key]);
    assert!(!tabu.aspiration);
    assert!(tabu.rejected);
}

#[test]
fn initial_move_tabu_key_allows_aspirational_first_candidate() {
    let key = move_key(4);
    let mut problem = MemoryProblem::new(5, TabuMode::MoveByValue);
    let mut selector = ValueSelector::new(vec![4]);
    let backend = ValueBackend;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 1)
            .with_tabu_tenure(3)
            .with_initial_tabu_key(key.clone()),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus(), 4);
    assert_eq!(report.accepted_count, 1);
    assert_eq!(report.rejected_count, 0);
    assert!(report.iterations[0].accepted);
    let Some(memory) = report.iterations[0].memory.as_ref() else {
        panic!("expected initial tabu memory evidence");
    };
    let Some(tabu) = memory.tabu.as_ref() else {
        panic!("expected initial tabu report");
    };
    assert_eq!(tabu.keys, vec![key.clone()]);
    assert_eq!(tabu.hit_keys, vec![key]);
    assert!(tabu.aspiration);
    assert!(!tabu.rejected);
}

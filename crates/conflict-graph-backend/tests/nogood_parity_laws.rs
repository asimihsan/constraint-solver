// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(missing_docs, reason = "integration test module has no public API")]
#![expect(
    clippy::expect_used,
    reason = "laws require valid models and non-zero request sizes"
)]
#![cfg(not(target_arch = "wasm32"))]

//! Evidence-isolation, permutation-stability and cross-backend parity laws.
//!
//! | Law | Negative control that must kill it |
//! | --- | --- |
//! | L3 evidence isolation | Applying a learned clause through propagation records a `PairConflictElimination` whose pair is not declared, and replay refuses exactly that. The crate-internal seeded-clause test drives the same boundary after a learned clause has actually pruned. |
//! | L9 permutation stability | Keying the store or the reported clause order by source order rather than canonical public identity breaks it. |
//! | L10 three-way parity | The existing conflict-graph / small / Pumpkin control. |

use std::num::NonZeroUsize;

use constraint_solver_model::{
    CandidateConflict, CandidateSelectionBackend as _, CandidateSelectionProblem,
    SmallCandidateSelectionBackend,
};
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;

#[path = "support/families.rs"]
mod families;
#[path = "support/nogood_harness.rs"]
mod harness;

use families::Family;
use harness::{LEARNING, assert_same_results, request, run};

/// **L3 — evidence isolation.** Learning writes nothing to the logical trail,
/// so every retained public contradiction still replays against the authored
/// inventory. A learned pair on the trail would fail replay's `declared` check.
///
/// The families that actually prune are included deliberately: on those, the
/// traversal has applied learned clauses before most conflicts occur, so the
/// sealed chain is a post-learning derivation rather than a pre-learning one.
#[test]
fn learning_leaves_the_sealed_contradiction_replayable() {
    let mut replayed = 0_usize;
    for family in families::oracle_reachable()
        .into_iter()
        .chain(families::leading_independent())
    {
        let Family {
            problem,
            exhaustive_request,
        } = family;
        let learned = run(&problem, exhaustive_request, LEARNING);
        let retained_witness = learned.report.evidence().iter().find_map(|evidence| {
            let retained = evidence.candidate_selection_retained_contradiction()?;
            match retained {
                constraint_solver_model::CandidateSelectionRetainedContradiction::Replayable {
                    chain: witness,
                    ..
                } => Some(witness.as_ref().clone()),
                constraint_solver_model::CandidateSelectionRetainedContradiction::Absent(_) => None,
            }
        });
        let Some(witness) = retained_witness else {
            continue;
        };
        replayed += 1;
        request(&problem, exhaustive_request)
            .replay_contradiction(&witness)
            .unwrap_or_else(|error| {
                panic!(
                    "{}: retained contradiction must replay: {error:?}",
                    problem.name
                )
            });
    }
    assert!(
        replayed > 0,
        "the corpus must retain at least one contradiction for this law to bind"
    );
}

/// **L9 — permutation stability.** Renaming and reordering the public model
/// must not change the result or **any part** of the conflict-analysis record.
///
/// The whole `LearnedNogoodStatistics` value is compared rather than a chosen
/// list of its accessors. A field-by-field comparison silently stops covering
/// each field added after it was written — the same omission that let the
/// learned policy go missing from published evidence — so the comparison is
/// the value itself, and a new field is covered the day it exists.
#[test]
fn learning_is_stable_under_full_input_permutation() {
    for family in families::oracle_reachable()
        .into_iter()
        .chain(families::leading_independent())
    {
        let Family {
            problem,
            exhaustive_request,
        } = family;
        let permuted = CandidateSelectionProblem::new(problem.name.clone())
            .with_items(problem.items.iter().rev().cloned().map(|mut item| {
                item.candidates.reverse();
                item
            }))
            .with_conflicts(problem.conflicts.iter().rev().map(|conflict| {
                CandidateConflict::new(conflict.right.clone(), conflict.left.clone())
            }));
        let direct = run(&problem, exhaustive_request, LEARNING);
        let flipped = run(&permuted, exhaustive_request, LEARNING);
        assert_same_results(&problem.name, &direct.report, &flipped.report, "permuted");
        assert_eq!(
            direct.learning, flipped.learning,
            "{}: no part of the conflict-analysis record may depend on source order",
            problem.name
        );
    }
}

/// **L10 — three-way parity with learning on.** The learning engine agrees
/// with the small reference backend and with Pumpkin on every named family.
#[test]
fn learning_preserves_three_way_family_parity() {
    for family in families::oracle_reachable()
        .into_iter()
        .chain(families::leading_independent())
    {
        let Family { problem, .. } = family;
        let single = NonZeroUsize::MIN;
        let learned = run(&problem, single, LEARNING).report;
        let small = SmallCandidateSelectionBackend
            .solve_request(request(&problem, single))
            .into_pool_report();
        let pumpkin = PumpkinCandidateSelectionBackend
            .solve_request(request(&problem, single))
            .into_pool_report();
        assert_eq!(
            learned.status(),
            small.status(),
            "{} graph/small",
            problem.name
        );
        assert_eq!(
            learned.status(),
            pumpkin.status(),
            "{} graph/pumpkin",
            problem.name
        );
        assert_eq!(
            learned.solutions(),
            small.solutions(),
            "{} assignment",
            problem.name
        );
    }
}

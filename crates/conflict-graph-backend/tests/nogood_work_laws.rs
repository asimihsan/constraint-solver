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

//! Search-work and cut-shape laws.
//!
//! The shape laws exist because the first measurement of this increment
//! reported zero reusable cuts and nearly concluded that a wider clause store
//! could never pay. That was an artefact of the fixtures: every family
//! happened to order its conflicting variables first, so every cut occupied a
//! decision-level prefix, and a prefix-shaped cut refutes a combination that
//! depth-first search over a static order visits exactly once. Adding one
//! independent variable that sorts first — `families::leading_independent` —
//! makes the same cuts gapped and immediately reusable. The laws below pin
//! both halves so neither can quietly regress into the other.
//!
//! | Law | Negative control that must kill it |
//! | --- | --- |
//! | L4 work never increases | Dropping a literal from a derived cut changes results, which L1 catches; charging learned work to an existing counter would make this comparison meaningless. |
//! | L6 reuse requires a gapped cut | Classifying every cut as gapped, or inverting the prefix test, breaks it. |
//! | L7 every reusable in-bound cut pays | Removing the branch-point filter drops `branch_prunes` to zero and the work deltas to nothing. |
//! | L8 analysis honesty | Restoring the first-conflict-wins guard on the analysis path makes the counts diverge. |

use constraint_solver_conflict_graph_backend::LearnedNogoodWork;

#[path = "support/families.rs"]
mod families;
#[path = "support/nogood_harness.rs"]
mod harness;

use families::Family;
use harness::{BASELINE, LEARNING, run, work};

fn all_families() -> impl Iterator<Item = Family> {
    families::oracle_reachable()
        .into_iter()
        .chain(families::search_heavy())
        .chain(families::leading_independent())
}

/// **L4 — learning changes work, not results.** Under `Unbounded`, completed
/// assignments are equal and every search-work counter the filter can affect
/// is no larger with learning on.
#[test]
fn learning_never_increases_search_work() {
    for family in all_families() {
        let Family {
            problem,
            exhaustive_request,
        } = family;
        let learned = work(&run(&problem, exhaustive_request, LEARNING).report);
        let baseline = work(&run(&problem, exhaustive_request, BASELINE).report);
        assert_eq!(
            learned.completed_assignments, baseline.completed_assignments,
            "{}: learning must not change how many assignments complete",
            problem.name
        );
        for (name, left, right) in [
            (
                "candidate_trials",
                learned.candidate_trials,
                baseline.candidate_trials,
            ),
            ("decisions", learned.decisions, baseline.decisions),
            ("backtracks", learned.backtracks, baseline.backtracks),
            (
                "arc_revisions",
                learned.arc_revisions,
                baseline.arc_revisions,
            ),
            (
                "support_words_examined",
                learned.support_words_examined,
                baseline.support_words_examined,
            ),
            (
                "empty_domain_prunes",
                learned.empty_domain_prunes,
                baseline.empty_domain_prunes,
            ),
        ] {
            assert!(
                left <= right,
                "{}: learning increased {name} ({left} > {right})",
                problem.name
            );
        }
    }
}

/// **L6 — reuse requires a gapped cut.**
///
/// A retained clause fires again only at a node where all but its deepest
/// literal still hold and the deepest literal is offered once more. A cut
/// occupying exactly the first `k` decision levels — a *prefix-shaped* cut —
/// refutes a combination that never recurs, so pruning implies at least one
/// gapped cut.
///
/// The obvious objection is that a decision *level* is not a stable
/// coordinate: `descend` takes the first still-open item, so which item
/// occupies level `j` varies between subtrees. It does not break the
/// implication. If every literal of a prefix cut still holds, then
/// deterministic propagation plus static next-open-item selection reconstruct
/// the same ancestor decisions, and that frame's monotone candidate cursor has
/// already consumed the deepest literal. If an earlier decision changed enough
/// to change a level's occupant, then some included prefix literal no longer
/// holds.
///
/// That argument is specific to **this** search: solve-local clauses, a static
/// order, deterministic propagation, and chronological backtracking. Restarts,
/// dynamic variable ordering, cross-solve clause retention, and backjumping
/// each invalidate a step of it and would need the argument redone.
///
/// Accepted residue: this compares per-family aggregates, so a wrongly-firing
/// prefix clause alongside an unrelated gapped derivation would still pass.
/// Pinning it per prune needs the store to carry each clause's shape, which is
/// instrumentation this increment does not otherwise need.
#[test]
fn pruning_implies_a_gapped_cut() {
    for family in all_families() {
        let counters = *run(&family.problem, family.exhaustive_request, LEARNING)
            .learning
            .work();
        assert_eq!(
            counters
                .prefix_shaped_cuts
                .saturating_add(counters.gapped_cuts),
            counters.nogoods_derived,
            "{}: every derivation must be classified exactly once",
            family.problem.name
        );
        if counters.branch_prunes > 0 {
            assert!(
                counters.gapped_cuts > 0,
                "{}: a prefix-shaped-only corpus cannot prune",
                family.problem.name
            );
        }
    }
}

/// **L7 — every reusable, in-bound cut pays.**
///
/// Stated over each leading-independent family individually, not as an
/// existence claim over the corpus: an aggregate `families_that_paid > 0`
/// would stay green if both binary controls regressed and only odd-cycle's
/// unit clause kept pruning. A family whose cuts are all wider than the size
/// bound is asserted to retain nothing and prune nothing — that is the
/// increment-B case, and it must not be confused with a mechanism that failed.
///
/// Scoped to the **exhaustive** request deliberately. Under `requested = 1`
/// the traversal stops at the first solution, so `n-queens-6+leading-free`
/// retains four gapped binary clauses and still prunes nothing: a gapped
/// retained cut is necessary for reuse, not sufficient. It must also recur
/// before search terminates.
#[test]
fn every_reusable_in_bound_cut_prunes_and_reduces_work() {
    let mut in_bound_families = 0_usize;
    let mut over_bound_families = 0_usize;
    for family in families::leading_independent() {
        let Family {
            problem,
            exhaustive_request,
        } = family;
        let learned = run(&problem, exhaustive_request, LEARNING);
        let counters: LearnedNogoodWork = *learned.learning.work();
        assert_eq!(
            counters.prefix_shaped_cuts, 0,
            "{}: a leading independent variable must make every cut gapped",
            problem.name
        );
        assert!(
            counters.gapped_cuts > 0,
            "{}: this family exists to produce gapped cuts",
            problem.name
        );
        let baseline = work(&run(&problem, exhaustive_request, BASELINE).report);
        let with_learning = work(&learned.report);
        let retained = counters.retained_unit + counters.retained_binary;
        if retained == 0 {
            over_bound_families += 1;
            assert!(
                counters.discarded_over_bound > 0,
                "{}: a family that retained nothing must have discarded for arity",
                problem.name
            );
            assert_eq!(
                counters.branch_prunes, 0,
                "{}: nothing retained cannot prune",
                problem.name
            );
            continue;
        }
        in_bound_families += 1;
        assert!(
            counters.branch_prunes > 0,
            "{}: a retained, gapped, recurring cut must prune",
            problem.name
        );
        assert!(
            with_learning.candidate_trials < baseline.candidate_trials,
            "{}: pruning must reduce candidate trials ({} vs {})",
            problem.name,
            with_learning.candidate_trials,
            baseline.candidate_trials
        );
        assert!(
            with_learning.empty_domain_prunes < baseline.empty_domain_prunes,
            "{}: pruning must reduce conflicts reached ({} vs {})",
            problem.name,
            with_learning.empty_domain_prunes,
            baseline.empty_domain_prunes
        );
    }
    assert!(
        in_bound_families > 0,
        "the controls must include a family inside the size bound; \
         otherwise the branch-point filter is never exercised"
    );
    assert!(
        over_bound_families > 0,
        "the controls must include a family whose cuts are all wider than the \
         size bound; that is the case a clause store would capture"
    );
}

/// **L8 — analysis honesty.** Conflict analysis is decoupled from the retained
/// public witness's first-wins policy, so it must see every conflict the
/// traversal counted.
#[test]
fn analysis_sees_every_conflict_on_every_family() {
    for family in all_families() {
        let learned = run(&family.problem, family.exhaustive_request, LEARNING);
        assert_eq!(
            learned.learning.work().conflicts_analyzed,
            work(&learned.report).empty_domain_prunes,
            "{}: every conflict must reach analysis",
            family.problem.name
        );
        assert_eq!(
            learned.learning.work().incomplete_analyses,
            0,
            "{}: the sealed chain must be antecedent-closed",
            family.problem.name
        );
    }
}

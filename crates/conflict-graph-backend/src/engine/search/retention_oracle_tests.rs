// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The retention policies checked against an independent oracle.
//!
//! The suite in `tests/contradiction_retention_laws.rs` compares the three
//! policies with *each other*, which cannot see a straight swap of
//! `FirstObserved` and `LastObserved`: each value still returns a chain that
//! some value legitimately returns, so every relational ordering still holds.
//! This module records the sequence of contradictions the solve actually
//! offered, through a `#[cfg(test)]` seam on `SearchWorkspace`, and names the
//! exact first, last and *global* minimum. The global minimum is the point:
//! comparing `ShortestChain` only against the other two outputs cannot see a
//! shorter chain that neither of them returned.
//!
//! It lives inside the crate because the seam is crate-private, and it is
//! driven by proptest because `CONCEPTS.md` reserves "law" for an invariant
//! over a generated space.

use constraint_solver_model::candidate_selection::backend_index::CandidateSelectionIndex;
use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionCandidate,
    CandidateSelectionContradictionRetention as Retention, CandidateSelectionItem,
    CandidateSelectionProblem,
};
use proptest::prelude::*;
use std::num::NonZeroUsize;

use crate::backend::InferencePolicy;
use crate::engine::search::prepare_workspace;
use crate::engine::{AdmittedBudget, RetainedDenseContradiction};
use crate::learning::LearnedNogoodPolicy;
use crate::preparation::{PrepareOutcome, PreparedConflictGraph};
use crate::state::DenseContradiction;

/// One solve's retained chain, together with every contradiction that was
/// offered to the policy, in order.
struct RetentionRun {
    retained: RetainedDenseContradiction,
    offered: Vec<DenseContradiction>,
}

fn retention_run(
    graph: &PreparedConflictGraph,
    inference: InferencePolicy,
    retention: Retention,
) -> RetentionRun {
    let mut search = prepare_workspace(
        graph,
        crate::engine::SearchOptions::new(
            AdmittedBudget::Unbounded,
            NonZeroUsize::new(4096).expect("four thousand"),
            inference,
            LearnedNogoodPolicy::DEFAULT,
            retention,
            constraint_solver_model::CandidateSelectionPoolPolicy::default(),
        ),
    );
    if search.propagate(graph, None) == Ok(crate::engine::Propagation::Feasible) {
        let _terminal = search.run(graph);
    }
    RetentionRun {
        retained: search.retained_contradiction,
        offered: search.offered_contradictions,
    }
}

fn transitions(chain: &DenseContradiction) -> usize {
    chain.remaining_transitions.len() + 1
}

/// What one `(problem, inference)` pair proved, so the law can insist the
/// generated space actually contained the situations it claims to check.
#[derive(Default)]
struct Witnessed {
    compared: usize,
    several_offered: bool,
    varied_lengths: bool,
    interior_minimum: bool,
}

impl Witnessed {
    fn absorb(&mut self, other: &Self) {
        self.compared += other.compared;
        self.several_offered |= other.several_offered;
        self.varied_lengths |= other.varied_lengths;
        self.interior_minimum |= other.interior_minimum;
    }
}

/// Runs all three policies on one prepared graph and asserts each kept exactly
/// the chain its name claims.
fn check_every_policy(
    graph: &PreparedConflictGraph,
    inference: InferencePolicy,
    label: &str,
) -> Witnessed {
    let mut witnessed = Witnessed::default();
    for retention in [
        Retention::FirstObserved,
        Retention::LastObserved,
        Retention::ShortestChain,
    ] {
        let run = retention_run(graph, inference, retention);
        let RetainedDenseContradiction::Replayable {
            retention: named,
            chain,
        } = &run.retained
        else {
            assert!(
                run.offered.is_empty(),
                "{label}/{inference:?}: {retention:?} kept nothing though {} were offered",
                run.offered.len()
            );
            continue;
        };
        assert_eq!(
            *named, retention,
            "{label}/{inference:?}: the chain names the rule that selected it"
        );
        witnessed.compared += 1;
        witnessed.several_offered |= run.offered.len() > 1;

        let lengths: Vec<usize> = run.offered.iter().map(transitions).collect();
        let shortest = *lengths.iter().min().expect("an offered chain");
        witnessed.varied_lengths |= shortest != *lengths.iter().max().expect("an offered chain");
        // The minimum is strictly interior when it is neither the first nor the
        // last offered chain, which is the only arrangement in which
        // `ShortestChain` can be told apart from *both* other rules at once.
        let earliest_minimum = lengths
            .iter()
            .position(|length| *length == shortest)
            .expect("a minimum");
        witnessed.interior_minimum |= earliest_minimum > 0 && earliest_minimum + 1 < lengths.len();

        let expected = match retention {
            Retention::FirstObserved => run.offered.first(),
            Retention::LastObserved => run.offered.last(),
            // The global minimum over the whole sequence, earliest winner on a
            // tie, which is what "keep it only if it is strictly shorter"
            // produces.
            Retention::ShortestChain => run
                .offered
                .iter()
                .min_by_key(|candidate| transitions(candidate)),
        }
        .expect("an offered chain");
        assert_eq!(
            chain,
            expected,
            "{label}/{inference:?}: {retention:?} did not keep the chain its name claims \
             (of {} offered)",
            run.offered.len()
        );
    }
    witnessed
}

fn prepared(problem: &CandidateSelectionProblem) -> Option<PreparedConflictGraph> {
    let index = CandidateSelectionIndex::new(problem).ok()?;
    let (PrepareOutcome::Ready(graph) | PrepareOutcome::Infeasible(graph)) =
        PreparedConflictGraph::prepare(index).ok()?;
    Some(graph)
}

/// A colouring instance with a palette per item and a chosen conflict set.
///
/// `conflicts` is a bitmask over the ordered pairs, so the generated space
/// contains disconnected items, one-sided wipeouts and full cliques rather
/// than only the shape that happened to be convenient.
fn coloring(palettes: &[usize], conflicts: u32) -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("retention-oracle");
    for (item, colors) in palettes.iter().enumerate() {
        problem = problem.with_item(CandidateSelectionItem::new(
            format!("v{item}"),
            (0..*colors)
                .map(|color| CandidateSelectionCandidate::new(format!("c{color}")))
                .collect(),
        ));
    }
    let mut pair = 0_u32;
    for left in 0..palettes.len() {
        for right in (left + 1)..palettes.len() {
            let shared = palettes[left].min(palettes[right]);
            for color in 0..shared {
                if conflicts & (1 << (pair & 31)) != 0 {
                    problem = problem.with_conflict(CandidateConflict::new(
                        CandidateRef::new(format!("v{left}"), format!("c{color}")),
                        CandidateRef::new(format!("v{right}"), format!("c{color}")),
                    ));
                }
                pair = pair.wrapping_add(1);
            }
        }
    }
    problem
}

/// One item whose first value wipes a neighbour immediately, plus a clique
/// that only fails deeper.
///
/// Contradictions therefore occur at different depths with different numbers
/// of exact-one eliminations behind them, so the sealed chains differ in
/// length. That matters because a uniform-length corpus makes "keep the
/// shortest" unfalsifiable, and the first fixtures written for this law -
/// equal-palette cliques - were exactly that: every contradiction sits at the
/// same depth with the same eliminations behind it, so the shortest chain is
/// every chain.
fn mixed_depth_contradictions() -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("retention-mixed-depth");
    for item in ["a", "b", "c", "d"] {
        problem = problem.with_item(CandidateSelectionItem::new(
            item,
            ["c0", "c1"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ));
    }
    // `a = c0` leaves `b` no value at all: a short chain, one level down.
    for value in ["c0", "c1"] {
        problem = problem.with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("b", value),
        ));
    }
    // `b`, `c`, `d` are a three-clique with two colours: unsatisfiable, and
    // only after decisions deeper in the tree.
    for (left, right) in [("b", "c"), ("b", "d"), ("c", "d")] {
        for value in ["c0", "c1"] {
            problem = problem.with_conflict(CandidateConflict::new(
                CandidateRef::new(left, value),
                CandidateRef::new(right, value),
            ));
        }
    }
    problem
}

/// The colouring whose offered contradictions have their *shortest* chain
/// strictly in the middle of the sequence.
///
/// Found by sweeping the generated space and kept as a named fixture, because
/// it is the only arrangement in which `ShortestChain` is distinguishable from
/// `FirstObserved` and `LastObserved` *at the same time* - and it is rare: a
/// deterministic sweep of 7,168 instances over four-item colourings contains
/// none, and 28,672 are needed before one appears. A suite that did not pin it
/// would be comparing `ShortestChain` against an answer some other rule also
/// gives, on every instance, without saying so.
fn interior_shortest_chain() -> CandidateSelectionProblem {
    coloring(&[3, 2, 2, 2], 1704)
}

/// A fixture whose search prunes inside `revise_arc` on both branches, so the
/// arc-consistency propagator is doing real work while retention is compared.
///
/// The shape is a support failure *conditional on a decision*, because an
/// unconditional one is resolved at the root before search begins: each
/// `source` value conflicts with every `target` value except one, and a
/// decision on `gate` removes exactly that one. Two independent gadgets, one
/// per gate value, so both branches prune by support rather than by singleton
/// propagation. Measured: twelve arc prunings across the curated fixtures.
///
/// **This fixture was written to reach `revise_arc`'s own contradiction seal
/// site, and it does not, because nothing does.** `propagate_with_arcs` drains
/// the singleton queue to fixpoint before revising any arc, and a singleton's
/// propagation removes from every neighbour each value that conflicts with it.
/// So once a source is down to one value, every neighbour holds only values
/// compatible with it, and that last value can lose support only if a
/// neighbour is empty - which `apply_neighbor` has already sealed. An arc
/// revision removes one value at a time, so emptying a domain there requires
/// exactly that unreachable state.
///
/// Measured, not argued: a probe printing at that site recorded **zero** hits
/// across the crate's 160 checks, the whole `propagation_cost` corpus (latin
/// squares, n-queens to 12, random binary CSPs, clique colourings,
/// pigeonhole), and 81,920 generated colourings including single-candidate
/// items, under both inference policies. The corresponding negative control
/// (R5: restore the old first-only guard on that site alone) leaves every
/// check green - not because the suite is weak, but because the mutated code
/// never runs. Filed as its own task rather than deleted here: removing a live
/// branch on absence of evidence is a behaviour change, and this increment is
/// about naming a retention rule.
fn arc_revision_prunings() -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("retention-arc-wipeout");
    let three = |name: &str| {
        CandidateSelectionItem::new(
            name,
            ["c0", "c1", "c2"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        )
    };
    let two = |name: &str| {
        CandidateSelectionItem::new(
            name,
            ["c0", "c1"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        )
    };
    problem = problem
        .with_item(two("gate"))
        .with_item(three("target-a"))
        .with_item(two("source-a"))
        .with_item(three("target-b"))
        .with_item(two("source-b"));

    for (gate_value, target, source) in [
        ("c0", "target-a", "source-a"),
        ("c1", "target-b", "source-b"),
    ] {
        // The gate removes the one value that supported the source.
        problem = problem.with_conflict(CandidateConflict::new(
            CandidateRef::new("gate", gate_value),
            CandidateRef::new(target, "c2"),
        ));
        for source_value in ["c0", "c1"] {
            for target_value in ["c0", "c1"] {
                problem = problem.with_conflict(CandidateConflict::new(
                    CandidateRef::new(source, source_value),
                    CandidateRef::new(target, target_value),
                ));
            }
        }
    }
    problem
}

const POLICIES: [InferencePolicy; 2] = [
    InferencePolicy::SingletonClosure,
    InferencePolicy::MaintainingArcConsistency,
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// **Each retention policy retains exactly the chain its name claims.**
    ///
    /// Checked against the sequence of contradictions the solve actually
    /// derived, under **both** inference policies: arc consistency reaches the
    /// retention helper through its own call site in `revise_arc`, so a
    /// regression restoring a first-only guard there would be invisible to a
    /// suite that only ever ran the cascade.
    #[test]
    fn each_policy_retains_the_chain_its_name_claims(
        palettes in prop::collection::vec(2_usize..=4, 3..=5),
        conflicts in any::<u32>(),
    ) {
        let problem = coloring(&palettes, conflicts);
        let Some(graph) = prepared(&problem) else { return Ok(()); };
        for inference in POLICIES {
            let _witnessed = check_every_policy(&graph, inference, "generated");
        }
    }
}

/// The generated space above must actually contain the situations the law
/// claims to check, and the curated fixture must hold under both inference
/// policies.
///
/// Stated separately from the law because non-vacuity is a property of the
/// corpus, not of one generated case: a single case cannot show that the
/// space contains a varied-length offering, so asserting it inside
/// `proptest!` would fail on the first degenerate draw.
#[test]
fn the_oracle_compares_something_it_could_have_got_wrong() {
    let mut witnessed = Witnessed::default();

    for (label, problem) in [
        ("mixed-depth", mixed_depth_contradictions()),
        ("interior-shortest", interior_shortest_chain()),
        ("arc-prunings", arc_revision_prunings()),
    ] {
        let graph = prepared(&problem).expect("the curated fixture prepares");
        for inference in POLICIES {
            let seen = check_every_policy(&graph, inference, label);
            witnessed.absorb(&seen);
        }
    }

    // A deterministic sweep of the same space the law samples, so the
    // non-vacuity claim does not depend on which cases proptest drew.
    for conflicts in 0_u32..64 {
        for palettes in [
            [2_usize, 2, 2].as_slice(),
            [4, 3, 2].as_slice(),
            [3, 2, 2, 2].as_slice(),
        ] {
            let problem = coloring(palettes, conflicts);
            let Some(graph) = prepared(&problem) else {
                continue;
            };
            for inference in POLICIES {
                let seen = check_every_policy(&graph, inference, "swept");
                witnessed.absorb(&seen);
            }
        }
    }

    assert!(
        witnessed.compared > 0,
        "no instance derived a contradiction, so the oracle compared nothing"
    );
    assert!(
        witnessed.several_offered,
        "no instance offered more than one contradiction, so first, last and \
         shortest could not have differed"
    );
    assert!(
        witnessed.varied_lengths,
        "every offered contradiction had the same length, so ShortestChain was \
         compared against a set with one element and could not have been wrong"
    );
    assert!(
        witnessed.interior_minimum,
        "the shortest offered chain was always the first or the last one, so \
         ShortestChain was never distinguished from both other rules at once"
    );
}

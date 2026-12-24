// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(missing_docs, reason = "integration test helper has no public API")]
#![allow(dead_code, reason = "the catalogue is shared by two test binaries")]
#![allow(
    clippy::redundant_pub_crate,
    clippy::field_scoped_visibility_modifiers,
    reason = "helpers are shared with the private integration-test parent module"
)]

//! Non-domain CP families shared by the nogood laws and the measurement.
//!
//! The catalogue is split by whether an independent brute-force oracle can
//! reach the family. `oracle_reachable` instances have a small enough
//! assignment product for `SmallCandidateSelectionBackend` to enumerate the
//! whole space, which is what makes the governing law statable exactly.
//! `search_heavy` instances are too wide for that; they exist because
//! `n-queens-4` and the other tiny families have too little search to measure
//! a work delta at all, and reporting a noisy number from them would be worse
//! than reporting none.
//!
//! # What each family can and cannot answer
//!
//! A corpus that cannot separate two policies will be used to compare them
//! anyway unless it says so in writing. This table is that statement.
//!
//! | Family | Constraint shape | Can answer | **Cannot** answer |
//! | --- | --- | --- | --- |
//! | the `oracle_reachable` `!=` families — `pigeonhole-*`, `coloring-clique-k4-k3`, `coloring-clique-k5-k4`, `odd-cycle`, `bipartite-cycle`, `australia-map-coloring`, `latin-square-3` | binary `!=` (fan-out 1) | correctness against an exhaustive oracle; learning ablations; contradiction replay | **anything about propagation strength** — see below |
//! | the wider `!=` families — `coloring-clique-k6-k5`, `coloring-clique-k7-k6`, `latin-square-4` | binary `!=` (fan-out 1) | work deltas with enough search to be visible | propagation strength; **correctness against an independent oracle** — `search_heavy` exists precisely because no oracle can enumerate these |
//! | `n-queens-*` | `!=` plus two diagonal constraints | propagation strength, weakly: one value can forbid up to three at a neighbour | how a wide many-to-many constraint behaves |
//! | `*+leading-free` | its base, plus one disconnected leading item | reusable (gapped) nogood cuts, which no other family here can show | nothing its base could not already answer — the extra item participates in no conflict, so `queens(6)+leading-free` keeps the diagonals and their propagation capability |
//! | `random-binary-fanout-*` | parameterised fan-out, regular in both directions | propagation strength, at the fan-out the caller names | correctness against an exhaustive oracle at the wide sizes |
//!
//! ## Why the `!=` families cannot distinguish forward checking from arc consistency
//!
//! On a binary `!=` decomposition the two are *provably* the same algorithm.
//! Value `a` of `X` loses support at `Y` only when every live value of `Y`
//! conflicts with `a`, and under `!=` only `a` itself does — so the support
//! test can fail only when `Y`'s domain is exactly `{a}`, which is the
//! singleton case the cheap cascade already handles. The Handbook of
//! Constraint Programming states the rule directly (ch. 11, Smith,
//! "Modelling", §11.6): "Enforcing AC on a set of binary ≠ constraints,
//! representing an allDifferent constraint, removes a value from the domain of
//! a variable if that value is the only one value in the domain of another
//! variable."
//!
//! Measured 2026-09-01 over this catalogue by
//! `examples/propagation_cost.rs`: on every pure colouring family and both
//! latin squares, `MaintainingArcConsistency`'s `decisions`,
//! `candidate_trials`, `backtracks`, `empty_domain_prunes`,
//! `completed_assignments` and `removed_values` are bit-identical to
//! `SingletonClosure`'s. On `latin-square-4` that identity costs 157,152 arc
//! revisions for exactly zero extra pruning.
//!
//! This is a named trap, not a local surprise. The same Handbook, ch. 4 (van
//! Beek, "Backtracking Search Algorithms", §4.3): early experimental work
//! "found that FC was much superior to MAC. However, this superiority turned
//! out to be partially an artifact of the easiness of the benchmarks."

use std::num::NonZeroUsize;
use std::sync::OnceLock;

use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem,
};
use deterministic_rng::{DeterministicRng, ReproducibleRng as _};

/// One named instance together with a request size that exhausts its search.
pub(crate) struct Family {
    pub(crate) problem: CandidateSelectionProblem,
    /// Requested solutions large enough that the bounded heap never drops one.
    pub(crate) exhaustive_request: NonZeroUsize,
}

impl Family {
    fn new(problem: CandidateSelectionProblem, exhaustive_request: usize) -> Self {
        Self {
            problem,
            exhaustive_request: NonZeroUsize::new(exhaustive_request)
                .expect("a family must admit at least one request"),
        }
    }

    pub(crate) fn name(&self) -> &str {
        &self.problem.name
    }
}

pub(crate) fn coloring(
    name: &str,
    vertices: usize,
    colors: usize,
    edges: &[(usize, usize)],
) -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new(name);
    for vertex in 0..vertices {
        problem = problem.with_item(CandidateSelectionItem::new(
            format!("v{vertex}"),
            (0..colors)
                .map(|color| CandidateSelectionCandidate::new(format!("c{color}")))
                .collect(),
        ));
    }
    for &(left, right) in edges {
        for color in 0..colors {
            problem = problem.with_conflict(CandidateConflict::new(
                CandidateRef::new(format!("v{left}"), format!("c{color}")),
                CandidateRef::new(format!("v{right}"), format!("c{color}")),
            ));
        }
    }
    problem
}

/// Prefixes a problem with a disconnected item that sorts first by public ID.
///
/// This shifts every decision one level deeper without participating in any
/// conflict, so a cut that was the prefix `0..k` becomes the gapped set
/// `1..=k` — and the skipped leading level can advance while the rest of the
/// cut still holds, which is the only way a retained clause can fire again.
/// Without a family of this shape a corpus can report "no reusable cut exists"
/// when it has merely never ordered an independent variable first.
pub(crate) fn with_leading_independent_item(
    problem: &CandidateSelectionProblem,
    values: usize,
) -> CandidateSelectionProblem {
    CandidateSelectionProblem::new(format!("{}+leading-free", problem.name))
        .with_item(CandidateSelectionItem::new(
            "a-free",
            (0..values)
                .map(|value| CandidateSelectionCandidate::new(format!("f{value}")))
                .collect(),
        ))
        .with_items(problem.items.iter().cloned())
        .with_conflicts(problem.conflicts.iter().cloned())
}

pub(crate) fn clique(name: &str, vertices: usize, colors: usize) -> CandidateSelectionProblem {
    let mut edges = Vec::new();
    for left in 0..vertices {
        for right in (left + 1)..vertices {
            edges.push((left, right));
        }
    }
    coloring(name, vertices, colors, &edges)
}

pub(crate) fn queens(size: usize) -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new(format!("n-queens-{size}"));
    for row in 0..size {
        problem = problem.with_item(CandidateSelectionItem::new(
            format!("r{row}"),
            (0..size)
                .map(|column| CandidateSelectionCandidate::new(format!("c{column}")))
                .collect(),
        ));
    }
    for left in 0..size {
        for right in (left + 1)..size {
            for column in 0..size {
                problem = problem.with_conflict(CandidateConflict::new(
                    CandidateRef::new(format!("r{left}"), format!("c{column}")),
                    CandidateRef::new(format!("r{right}"), format!("c{column}")),
                ));
                let distance = right - left;
                if column + distance < size {
                    problem = problem.with_conflict(CandidateConflict::new(
                        CandidateRef::new(format!("r{left}"), format!("c{column}")),
                        CandidateRef::new(format!("r{right}"), format!("c{}", column + distance)),
                    ));
                }
                if column >= distance {
                    problem = problem.with_conflict(CandidateConflict::new(
                        CandidateRef::new(format!("r{left}"), format!("c{column}")),
                        CandidateRef::new(format!("r{right}"), format!("c{}", column - distance)),
                    ));
                }
            }
        }
    }
    problem
}

pub(crate) fn latin_square(size: usize) -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new(format!("latin-square-{size}"));
    for row in 0..size {
        for column in 0..size {
            problem = problem.with_item(CandidateSelectionItem::new(
                format!("{row}:{column}"),
                (0..size)
                    .map(|symbol| CandidateSelectionCandidate::new(format!("s{symbol}")))
                    .collect(),
            ));
        }
    }
    for line in 0..size {
        for left in 0..size {
            for right in (left + 1)..size {
                for symbol in 0..size {
                    problem = problem.with_conflict(CandidateConflict::new(
                        CandidateRef::new(format!("{line}:{left}"), format!("s{symbol}")),
                        CandidateRef::new(format!("{line}:{right}"), format!("s{symbol}")),
                    ));
                    problem = problem.with_conflict(CandidateConflict::new(
                        CandidateRef::new(format!("{left}:{line}"), format!("s{symbol}")),
                        CandidateRef::new(format!("{right}:{line}"), format!("s{symbol}")),
                    ));
                }
            }
        }
    }
    problem
}

pub(crate) fn australia_map_coloring() -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("australia-map-coloring");
    for region in ["wa", "nt", "sa", "q", "nsw", "v", "t"] {
        problem = problem.with_item(CandidateSelectionItem::new(
            region,
            ["red", "green", "blue"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ));
    }
    for (left, right) in [
        ("wa", "nt"),
        ("wa", "sa"),
        ("nt", "sa"),
        ("nt", "q"),
        ("sa", "q"),
        ("sa", "nsw"),
        ("sa", "v"),
        ("q", "nsw"),
        ("nsw", "v"),
    ] {
        for color in ["red", "green", "blue"] {
            problem = problem.with_conflict(CandidateConflict::new(
                CandidateRef::new(left, color),
                CandidateRef::new(right, color),
            ));
        }
    }
    problem
}

/// Families an independent brute-force oracle can enumerate exhaustively.
pub(crate) fn oracle_reachable() -> Vec<Family> {
    vec![
        Family::new(coloring("pigeonhole-sat", 2, 2, &[(0, 1)]), 4),
        Family::new(clique("pigeonhole-unsat", 3, 2), 8),
        Family::new(clique("coloring-clique-k4-k3", 4, 3), 81),
        Family::new(
            coloring("odd-cycle", 5, 2, &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 0)]),
            32,
        ),
        Family::new(
            coloring("bipartite-cycle", 4, 2, &[(0, 1), (1, 2), (2, 3), (3, 0)]),
            16,
        ),
        Family::new(queens(4), 256),
        Family::new(clique("coloring-clique-k5-k4", 5, 4), 1024),
        Family::new(australia_map_coloring(), 2187),
        Family::new(latin_square(3), 19683),
    ]
}

/// Families whose decision order puts an independent variable first, so a cut
/// can be gapped and a retained clause can actually fire.
///
/// These exist because the first measurement reported zero gapped cuts over a
/// corpus in which no family ordered an independent variable ahead of the
/// conflicting ones. That is a property of the fixtures, not of the engine,
/// and reporting it as the latter would have been the wrong conclusion.
pub(crate) fn leading_independent() -> Vec<Family> {
    vec![
        Family::new(
            with_leading_independent_item(&clique("coloring-clique-k4-k3", 4, 3), 2),
            256,
        ),
        Family::new(
            with_leading_independent_item(&clique("coloring-clique-k5-k4", 5, 4), 2),
            2048,
        ),
        Family::new(
            with_leading_independent_item(
                &coloring("odd-cycle", 5, 2, &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 0)]),
                2,
            ),
            64,
        ),
        Family::new(with_leading_independent_item(&queens(6), 2), 8192),
    ]
}

/// Families with enough search to measure a work delta, and too wide for an
/// exhaustive independent oracle. `n-queens-4` deliberately is not one of
/// these: it terminates in a handful of trials, so any delta measured on it is
/// noise rather than evidence.
pub(crate) fn search_heavy() -> Vec<Family> {
    vec![
        Family::new(queens(6), 8192),
        Family::new(queens(8), 8192),
        Family::new(latin_square(4), 8192),
        Family::new(clique("coloring-clique-k6-k5", 6, 5), 8192),
        Family::new(clique("coloring-clique-k7-k6", 7, 6), 8192),
    ]
}

/// One random binary CSP with a controlled conflict fan-out.
///
/// `fan_out` is the parameter the rest of this catalogue lacks: the number of
/// target values each source value forbids, **and** the number of source
/// values each target value is forbidden by. The relation is regular in both
/// directions, which is what makes fan-out one exactly a relabelled `!=` and
/// therefore provably unable to separate the two inference policies.
///
/// The symmetry is not decoration. A first version of this generator sampled
/// `fan_out` targets independently per source value, which controls one
/// direction only; conflicts are symmetric, so the induced reverse relation
/// had a higher fan-out and arc consistency separated at "fan-out one". The
/// generated-space law in `tests/propagation_separation_laws.rs` caught it on
/// its fifth case. A corpus parameter that does not name the property it
/// claims is worse than no parameter, because every number reported against it
/// is mislabelled.
///
/// Above one, a value can lose support while its neighbour still holds several
/// values, which is the only shape on which the stronger inference can pay.
/// One candidate can conflict with several candidates of a neighboring item
/// when constraints filter pairs from the Cartesian product of their domains.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RandomBinaryCsp {
    /// Stable family name. The fan-out belongs in it, because two points of
    /// the sweep differ in nothing else a report can see.
    pub(crate) name: &'static str,
    /// Number of variables.
    pub(crate) items: usize,
    /// Uniform domain size.
    pub(crate) domain: usize,
    /// Percentage of variable pairs carrying a constraint (Model B density).
    pub(crate) density_percent: u64,
    /// Degree of the conflict relation, in both directions.
    pub(crate) fan_out: usize,
    /// Seed for the deterministic stream; the instance is a pure function of it.
    pub(crate) seed: u64,
}

type PairPermutation = (usize, usize, Vec<usize>);

#[derive(serde::Deserialize)]
struct FixedBinaryPlan {
    items: usize,
    domain: usize,
    density_percent: u64,
    seed: u64,
    pairs: Vec<PairPermutation>,
}

/// Reconstructs a saved synthetic case, independent of the current RNG stream.
pub(crate) fn fixed_binary_csp(spec: RandomBinaryCsp) -> CandidateSelectionProblem {
    static PLANS: OnceLock<Vec<FixedBinaryPlan>> = OnceLock::new();
    let plans = PLANS.get_or_init(|| {
        serde_json::from_str(include_str!("../fixtures/binary_csp_plans.json"))
            .expect("checked-in binary CSP plans")
    });
    let plan = plans
        .iter()
        .find(|plan| {
            (plan.items, plan.domain, plan.density_percent, plan.seed)
                == (spec.items, spec.domain, spec.density_percent, spec.seed)
        })
        .expect("saved plan for the specified synthetic case");
    binary_csp_from_plan(spec, &plan.pairs)
}

/// Samples new cases from the versioned deterministic test stream.
pub(crate) fn random_binary_csp(spec: RandomBinaryCsp) -> CandidateSelectionProblem {
    let mut rng = DeterministicRng::with_stream(spec.seed, "conflict-graph/binary-csp-v1");
    let mut pairs = Vec::new();
    let mut permutation: Vec<usize> = (0..spec.domain).collect();
    for left in 0..spec.items {
        for right in (left + 1)..spec.items {
            let draw = rng
                .choose_u64_below(100)
                .expect("a hundred is a valid exclusive bound");
            if draw >= spec.density_percent {
                continue;
            }
            for slot in 0..spec.domain {
                let pick = slot
                    + rng
                        .choose_index(spec.domain - slot)
                        .expect("a non-empty remaining range");
                permutation.swap(slot, pick);
            }
            pairs.push((left, right, permutation.clone()));
        }
    }
    binary_csp_from_plan(spec, &pairs)
}

/// At fan-out k, source value i forbids k cyclic entries in the target permutation.
/// Each side therefore has the same degree, and fan-out one is relabelled inequality.
fn binary_csp_from_plan(
    spec: RandomBinaryCsp,
    pairs: &[PairPermutation],
) -> CandidateSelectionProblem {
    assert!(
        spec.fan_out <= spec.domain,
        "a source value cannot forbid more values than the target domain holds"
    );
    let mut problem =
        CandidateSelectionProblem::new(spec.name).with_items((0..spec.items).map(|item| {
            CandidateSelectionItem::new(
                format!("x{item}"),
                (0..spec.domain)
                    .map(|value| CandidateSelectionCandidate::new(format!("v{value}")))
                    .collect(),
            )
        }));
    for (left, right, permutation) in pairs {
        for value in 0..spec.domain {
            for offset in 0..spec.fan_out {
                // Both inputs are below the domain size, so one wrap suffices.
                let shifted = value + offset;
                let index = if shifted < spec.domain {
                    shifted
                } else {
                    shifted - spec.domain
                };
                let target = permutation[index];
                problem = problem.with_conflict(CandidateConflict::new(
                    CandidateRef::new(format!("x{left}"), format!("v{value}")),
                    CandidateRef::new(format!("x{right}"), format!("v{target}")),
                ));
            }
        }
    }
    problem
}

/// The pure binary-`!=` families: cliques, colourings, the map colouring and
/// the latin squares.
///
/// Named as a group because it is the group that **cannot** answer a
/// propagation-strength question, so a caller reaching for a corpus can name
/// that set rather than rediscover it. `n-queens` is deliberately absent: its
/// diagonal constraints are not `!=` between equal values.
pub(crate) fn pure_not_equals() -> Vec<Family> {
    vec![
        Family::new(clique("pigeonhole-unsat", 3, 2), 8),
        Family::new(clique("coloring-clique-k4-k3", 4, 3), 81),
        Family::new(
            coloring("odd-cycle", 5, 2, &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 0)]),
            32,
        ),
        Family::new(
            coloring("bipartite-cycle", 4, 2, &[(0, 1), (1, 2), (2, 3), (3, 0)]),
            16,
        ),
        Family::new(clique("coloring-clique-k5-k4", 5, 4), 1024),
        Family::new(clique("coloring-clique-k6-k5", 6, 5), 8192),
        Family::new(australia_map_coloring(), 2187),
        Family::new(latin_square(3), 19683),
        Family::new(latin_square(4), 8192),
    ]
}

/// The corpus point at which the two policies must separate.
///
/// Chosen from the measured sweep in the module header, not guessed, on two
/// criteria. It has the largest search of any separating point - 361 candidate
/// trials under forward checking against 157 under arc consistency - and it is
/// **satisfiable**. Satisfiability matters for the result-parity check below:
/// on a fixture both policies refute, over-pruning cannot lose a solution that
/// does not exist, so an unsatisfiable separating point would leave that check
/// unable to fail.
pub(crate) const WIDE_SEPARATING: RandomBinaryCsp = RandomBinaryCsp {
    name: "random-binary-n15-fanout-3",
    items: 15,
    domain: 8,
    density_percent: 60,
    fan_out: 3,
    seed: 238,
};

/// A pair small enough to enumerate a whole solution pool on, so the
/// discrimination law can compare complete ordered lists rather than a
/// truncated prefix. The wide pair above sits near the phase transition and is
/// exhausted by nothing in reasonable time.
pub(crate) const SMALL_SEPARATING: RandomBinaryCsp = RandomBinaryCsp {
    name: "random-binary-small-fanout-3",
    items: 7,
    domain: 5,
    density_percent: 50,
    fan_out: 3,
    seed: 238,
};

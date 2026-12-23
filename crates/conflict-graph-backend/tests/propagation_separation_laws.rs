// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(missing_docs, reason = "integration test module has no public API")]
#![expect(
    clippy::expect_used,
    reason = "laws require valid models and non-zero request sizes"
)]
#![cfg(not(target_arch = "wasm32"))]

//! What this corpus can and cannot say about propagation strength.
//!
//! Most of the families here are graph colouring or latin squares, whose hard
//! constraints are binary `!=`. On that shape arc consistency and forward
//! checking are provably the same algorithm, so a measurement taken over those
//! families would conclude "stronger propagation does not pay" for reasons
//! that have nothing to do with propagation. The module header of
//! `support/families.rs` carries the argument and its citations; these laws
//! pin it so a future reader cannot repeat the inference by accident.
//!
//! One **law** in the repository's sense — an invariant over a generated space
//! — plus the fixed-corpus **contract tests** that put measured numbers behind
//! it.
//!
//! | Check | Kind | What kills it |
//! | --- | --- | --- |
//! | `fan_out_one_never_separates_the_two_policies` | law (proptest) | Any inference that prunes differently at fan-out one; equivalently, any claim that a `!=`-shaped corpus can measure propagation strength. |
//! | `not_equals_families_cannot_separate_forward_checking_from_arc_consistency` | contract | Widening a named family's conflicts; charging a shared counter differently per policy. |
//! | `a_many_to_many_family_separates_the_two_policies_and_fan_out_one_does_not` | contract | Losing the extra pruning at the separating fan-out. Its control half — the same generator at fan-out one — is what makes the separation the fan-out's doing rather than the generator's. |
//! | `the_separating_family_returns_the_same_ordered_solutions_under_both_policies` | contract | Any pruning bug in the arc revision. |
//!
//! Measured 2026-09-01 by `examples/propagation_cost.rs`: `--release`, three
//! untimed warm-up runs per policy, then nine timed runs with the two policies
//! interleaved, median reported. The named families use their exhaustive
//! request; **n-queens and the random families are K=1 first-solution runs**,
//! because this backend stops at the first solution when no objective is
//! declared.
//!
//! | family | status | FC trials | AC trials | AC arc revisions | FC removals | AC removals |
//! | --- | --- | --- | --- | --- | --- | --- |
//! | `coloring-clique-k6-k5` | Infeasible | 205 | 205 | 9,400 | 645 | 645 |
//! | `latin-square-4` | Optimal | 1,096 | 1,096 | 157,152 | 5,484 | 5,484 |
//! | `n-queens-12` (K=1) | Optimal | 142 | 72 | 35,377 | 1,289 | 963 |
//! | `random-binary` n12 d8 p50 fan-out 1 (K=1) | Optimal | 12 | 12 | 2,216 | 27 | 27 |
//! | `random-binary` n12 d8 p50 fan-out 2 (K=1) | Optimal | 11 | 11 | 2,296 | 48 | 49 |
//! | `random-binary` n12 d8 p50 fan-out 3 (K=1) | Optimal | 10 | 8 | 2,025 | 86 | 83 |
//! | `random-binary` n12 d8 p50 fan-out 4 (K=1) | Optimal | 97 | 36 | 6,837 | 1,339 | 963 |
//! | `random-binary` n15 d8 p60 fan-out 1 (K=1) | Optimal | 15 | 15 | 5,512 | 50 | 50 |
//! | `random-binary` n15 d8 p60 fan-out 2 (K=1) | Optimal | 8 | 7 | 4,688 | 80 | 81 |
//! | `random-binary` n15 d8 p60 fan-out 3 (K=1) | Optimal | **361** | **157** | 52,243 | 6,514 | 4,763 |
//! | `random-binary` n15 d8 p60 fan-out 5 (K=1) | Infeasible | 32 | 8 | 2,415 | 753 | 520 |
//!
//! Three things in that table are worth saying out loud.
//!
//! On `latin-square-4` arc consistency performs 157,152 arc revisions and
//! removes exactly the same 5,484 values as the cheap cascade. That is the
//! corpus's central defect in one row: the strongest inference this engine has
//! is doing six figures of work for nothing, and no family in the old
//! catalogue could show it.
//!
//! The fan-out at which the policies begin to separate is
//! **instance-dependent**, and so is how much. Fan-out 2 separates nothing at
//! n=12 and by a single trial at n=15 (8 against 7); fan-out 3 separates by
//! two trials at n=12 and by 2.3x at n=15. A reader adding a separating family
//! must measure it rather than assume that "more than one" is enough.
//! Satisfiability is instance-dependent too, and matters: the widest
//! separations here (fan-out 5 and 6) are refutations, on which a
//! result-parity check cannot fail.
//!
//! These checks pin search work. The propagation-cost example measures timing separately.

use std::num::NonZeroUsize;

use constraint_solver_conflict_graph_backend::{
    ConflictGraphCandidateSelectionBackend, InferencePolicy,
};
use constraint_solver_model::{
    BackendEvidence, CandidateSelectionBackend as _, CandidateSelectionPoolReport,
    CandidateSelectionPoolStatus, CandidateSelectionProblem, CandidateSelectionSearchWork,
    CandidateSelectionSolveRequest, CpSolveBudget, ValidatedCandidateModel,
};
use proptest::prelude::*;

#[path = "support/families.rs"]
mod families;

use families::{
    Family, RandomBinaryCsp, SMALL_SEPARATING, WIDE_SEPARATING as SEPARATING, fixed_binary_csp,
    random_binary_csp,
};

/// The same saved pair permutations at fan-out one, where each constraint
/// is equivalent to inequality under relabeling.
const CONTROL: RandomBinaryCsp = RandomBinaryCsp {
    fan_out: 1,
    name: "random-binary-fanout-1",
    ..SEPARATING
};

const SMALL_CONTROL: RandomBinaryCsp = RandomBinaryCsp {
    fan_out: 1,
    name: "random-binary-small-fanout-1",
    ..SMALL_SEPARATING
};

fn solve(
    problem: &CandidateSelectionProblem,
    requested: NonZeroUsize,
    policy: InferencePolicy,
) -> CandidateSelectionPoolReport {
    ConflictGraphCandidateSelectionBackend::with_inference(policy)
        .solve_request(
            CandidateSelectionSolveRequest::builder()
                .model(ValidatedCandidateModel::new(problem).expect("valid model"))
                .budget(CpSolveBudget::Unbounded)
                .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
                    requested,
                    constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
                ))
                .build(),
        )
        .into_pool_report()
}

fn work(report: &CandidateSelectionPoolReport) -> CandidateSelectionSearchWork {
    report
        .evidence()
        .iter()
        .find_map(|evidence| {
            if let BackendEvidence::CandidateSelectionSearchWork { work, .. } = evidence {
                return Some(*work);
            }
            None
        })
        .expect("a terminated search publishes work counters")
}

/// **L1 — the `!=` families cannot separate the two policies.**
///
/// Every counter the two policies share is bit-identical on every pure `!=`
/// family, while arc consistency performs arc revisions that buy nothing. A
/// suite that reported a propagation verdict from these families would be
/// reporting the shape of its fixtures.
#[test]
fn not_equals_families_cannot_separate_forward_checking_from_arc_consistency() {
    for Family {
        problem,
        exhaustive_request,
    } in families::pure_not_equals()
    {
        let closure = work(&solve(
            &problem,
            exhaustive_request,
            InferencePolicy::SingletonClosure,
        ));
        let arc = work(&solve(
            &problem,
            exhaustive_request,
            InferencePolicy::MaintainingArcConsistency,
        ));
        for (name, left, right) in [
            ("decisions", closure.decisions, arc.decisions),
            (
                "candidate_trials",
                closure.candidate_trials,
                arc.candidate_trials,
            ),
            ("backtracks", closure.backtracks, arc.backtracks),
            (
                "empty_domain_prunes",
                closure.empty_domain_prunes,
                arc.empty_domain_prunes,
            ),
            (
                "completed_assignments",
                closure.completed_assignments,
                arc.completed_assignments,
            ),
            ("removed_values", closure.removed_values, arc.removed_values),
        ] {
            assert_eq!(
                left, right,
                "{}: {name} must be identical under both policies on a `!=` family",
                problem.name
            );
        }
        assert!(
            arc.arc_revisions > 0,
            "{}: arc consistency must actually revise arcs, or the identity above is vacuous",
            problem.name
        );
        assert_eq!(
            closure.arc_revisions, 0,
            "{}: the cheap cascade must revise no arcs, or the counters are not comparable",
            problem.name
        );
    }
}

/// **L2 — a many-to-many family does separate them, and fan-out one does not.**
///
/// Both halves live in one test on purpose: the control is what makes the
/// separation a property of the fan-out rather than of the generator.
#[test]
fn a_many_to_many_family_separates_the_two_policies_and_fan_out_one_does_not() {
    let requested = NonZeroUsize::MIN;

    let control = fixed_binary_csp(CONTROL);
    let control_closure = work(&solve(
        &control,
        requested,
        InferencePolicy::SingletonClosure,
    ));
    let control_arc = work(&solve(
        &control,
        requested,
        InferencePolicy::MaintainingArcConsistency,
    ));
    assert_eq!(
        control_closure.candidate_trials, control_arc.candidate_trials,
        "at fan-out one the two policies must explore the same tree"
    );

    let separating = fixed_binary_csp(SEPARATING);
    let closure = work(&solve(
        &separating,
        requested,
        InferencePolicy::SingletonClosure,
    ));
    let arc = work(&solve(
        &separating,
        requested,
        InferencePolicy::MaintainingArcConsistency,
    ));
    // Threshold at 1.5x against a measured 2.3x. The margin is deliberate: a
    // threshold set at the measured value turns any future improvement to the
    // cheap cascade into a red test rather than into news.
    assert!(
        arc.candidate_trials * 3 <= closure.candidate_trials * 2,
        "the separating fan-out must cut trials by at least half again \
         ({} against {})",
        arc.candidate_trials,
        closure.candidate_trials
    );
}

/// How much of the solution set a comparison actually covered.
///
/// Naming it is the point. "The two policies returned the same list" means
/// something very different for a truncated prefix than for an exhausted pool,
/// and a check that does not distinguish them will be read as the stronger
/// claim.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Coverage {
    /// The whole solution set was enumerated and compared.
    Exhausted,
    /// Only the first `requested` solutions in canonical order were compared.
    /// A bug that changes only solutions beyond the prefix survives this.
    Prefix,
}

/// Asserts that two policies agree on status, pool status and the returned
/// ordered solution list, that the list is not empty, and that the comparison
/// covered what it claims to.
///
/// The emptiness check is not decoration: two empty lists are equal, so a
/// comparison without it passes on a fixture where neither policy found
/// anything, which is exactly the case where it proves least.
fn assert_same_ordered_results(
    name: &str,
    problem: &CandidateSelectionProblem,
    requested: NonZeroUsize,
    coverage: Coverage,
) {
    let closure = solve(problem, requested, InferencePolicy::SingletonClosure);
    let arc = solve(
        problem,
        requested,
        InferencePolicy::MaintainingArcConsistency,
    );
    assert_eq!(closure.status(), arc.status(), "{name} status");
    assert_eq!(
        closure.pool_status(),
        arc.pool_status(),
        "{name} pool status"
    );
    assert_eq!(
        closure.solutions(),
        arc.solutions(),
        "{name} ordered solution list"
    );
    assert!(
        !closure.solutions().is_empty(),
        "{name} must return at least one solution, or the comparison is vacuous"
    );
    let exhausted = closure.pool_status() == CandidateSelectionPoolStatus::Exhausted;
    assert_eq!(
        exhausted,
        coverage == Coverage::Exhausted,
        "{name} claimed {coverage:?} coverage but reported {:?}",
        closure.pool_status()
    );
}

/// **The separating family discriminates work, not results.**
///
/// A family that changed the answer as well as the effort would be useless for
/// comparing policies, and would be hiding a pruning bug.
///
/// Both the measured separating fixture and a small one are checked, because
/// each covers what the other cannot.
///
/// The wide fixture is the one the work separation is measured on, so a pruning
/// bug that only shows there would otherwise escape. It is far too wide to
/// enumerate, so it is compared at K=1 — a **prefix** comparison of exactly one
/// solution, which a bug affecting only later solutions survives.
///
/// The small fixture is compared over a genuinely **exhausted** pool: the
/// request is large enough that the backend reports `Exhausted` rather than
/// `Truncated`, which is asserted rather than assumed. It is also asserted to
/// separate, so it is not a fixture on which the two policies happen to behave
/// identically.
#[test]
fn the_separating_family_returns_the_same_ordered_solutions_under_both_policies() {
    let single = NonZeroUsize::MIN;
    for spec in [SEPARATING, CONTROL] {
        assert_same_ordered_results(spec.name, &fixed_binary_csp(spec), single, Coverage::Prefix);
    }

    // Larger than the measured solution counts of both small fixtures (110 and
    // 13,420), so the pool exhausts rather than truncating.
    let pool = NonZeroUsize::new(0x4000).expect("sixteen thousand three hundred and eighty-four");
    let small = fixed_binary_csp(SMALL_SEPARATING);
    let small_closure = work(&solve(&small, single, InferencePolicy::SingletonClosure));
    let small_arc = work(&solve(
        &small,
        single,
        InferencePolicy::MaintainingArcConsistency,
    ));
    assert!(
        small_arc.candidate_trials < small_closure.candidate_trials,
        "the small fixture must separate too, or the pool comparison is run on a \
         fixture where the policies never diverge ({} against {})",
        small_arc.candidate_trials,
        small_closure.candidate_trials
    );
    assert_same_ordered_results(SMALL_SEPARATING.name, &small, pool, Coverage::Exhausted);
    assert_same_ordered_results(
        SMALL_CONTROL.name,
        &fixed_binary_csp(SMALL_CONTROL),
        pool,
        Coverage::Exhausted,
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// **The law: fan-out one never separates the two policies.**
    ///
    /// Over a generated space of random binary CSPs whose every constraint has
    /// fan-out one, arc consistency and forward checking take bit-identical
    /// decisions and remove bit-identical values. This is the corpus claim
    /// stated as an invariant rather than as a sentence: no `!=`-shaped
    /// instance, of any size, density or seed, can measure propagation
    /// strength.
    ///
    /// Non-vacuity: the run asserts that arc consistency actually revised
    /// arcs, so a policy that quietly stopped propagating would not pass by
    /// doing nothing.
    #[test]
    fn fan_out_one_never_separates_the_two_policies(
        items in 3_usize..=7_usize,
        domain in 2_usize..=5_usize,
        density_percent in 30_u64..=80_u64,
        seed in any::<u64>(),
    ) {
        let problem = random_binary_csp(RandomBinaryCsp {
            name: "generated-fanout-1",
            items,
            domain,
            density_percent,
            fan_out: 1,
            seed,
        });
        assert_fanout_one_policy_equivalence(&problem)?;
    }
}

fn assert_fanout_one_policy_equivalence(
    problem: &CandidateSelectionProblem,
) -> Result<(), proptest::test_runner::TestCaseError> {
    let requested = NonZeroUsize::MIN;
    let closure = work(&solve(
        problem,
        requested,
        InferencePolicy::SingletonClosure,
    ));
    let arc = work(&solve(
        problem,
        requested,
        InferencePolicy::MaintainingArcConsistency,
    ));
    prop_assert_eq!(closure.decisions, arc.decisions, "decisions");
    prop_assert_eq!(
        closure.candidate_trials,
        arc.candidate_trials,
        "candidate_trials"
    );
    prop_assert_eq!(closure.backtracks, arc.backtracks, "backtracks");
    prop_assert_eq!(
        closure.empty_domain_prunes,
        arc.empty_domain_prunes,
        "empty_domain_prunes"
    );
    prop_assert_eq!(closure.removed_values, arc.removed_values, "removed_values");
    prop_assert_eq!(
        closure.completed_assignments,
        arc.completed_assignments,
        "completed_assignments"
    );
    // Non-vacuity as an implication rather than as a blanket assertion: a
    // sparse draw can produce an instance with no constraint at all, and
    // "arc consistency revised nothing" is the right answer there. What
    // must never happen is an instance with arcs on which it revised none.
    prop_assert_eq!(
        arc.arc_revisions > 0,
        !problem.conflicts.is_empty(),
        "arc consistency revises arcs exactly when the instance has one"
    );
    Ok(())
}

#[test]
fn saved_binary_csp_regressions() {
    for (items, domain, density_percent, seed) in [
        (6, 2, 37, 5_257_364_914_496_289_782),
        (3, 2, 30, 630_527_983_668_380_218),
    ] {
        assert_fanout_one_policy_equivalence(&fixed_binary_csp(RandomBinaryCsp {
            name: "fixed-fanout-one",
            items,
            domain,
            density_percent,
            fan_out: 1,
            seed,
        }))
        .expect("saved fan-out one regression");
    }
}

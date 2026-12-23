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

//! Laws for the split search-cycle budget.
//!
//! One counter charged for an arc pop, a candidate trial and a singleton pop
//! alike cannot compare two propagation policies: it varies the budget's
//! meaning at the same time as the policy, and the published `Optimal` status
//! then depends on the propagation policy through the budget rather than
//! through the search.
//!
//! | Check | Kind | What kills it |
//! | --- | --- | --- |
//! | `branching_budget_is_the_same_across_policies_on_every_generated_problem` | law (proptest) | Charging a propagation step to the branching counter, or the reverse. |
//! | `a_split_budget_stops_both_policies_at_the_same_branching_point` | contract | A branching limit that is also consumed by propagation. |
//! | `a_propagation_heavy_instance_still_terminates_on_its_propagation_budget` | contract | Splitting the budget by removing the propagation limit rather than bounding it. |
//! | `a_truncated_run_names_the_budget_that_stopped_it` | contract | Re-deriving the exhausted limit at the report boundary. |
//! | `the_total_budget_still_bounds_both_kinds_together` | contract | Turning one number into one bound per kind, doubling a consumer's worst case. |
//! | `every_backend_accepts_exactly_the_budgets_it_advertises` | law (every backend x every budget shape) | A backend advertising a budget family it rejects at solve time, or rejecting one it advertises. |
//!
//! Measured 2026-09-01 by `examples/propagation_cost.rs`, exhaustive request:
//!
//! | family | FC branching | AC branching | FC propagation | AC propagation |
//! | --- | --- | --- | --- | --- |
//! | `coloring-clique-k6-k5` | 205 | 205 | 325 | 9,725 |
//! | `latin-square-4` | 1,096 | 1,096 | 4,768 | 161,920 |
//! | `coloring-clique-k5-k4` | 40 | 40 | 64 | 1,232 |
//!
//! Branching is identical to the unit; propagation differs by 30x and 34x.
//! Summed onto one counter, as the budget used to be, those two columns are
//! indistinguishable — which is exactly why a cycle-budgeted A/B of the two
//! policies was measuring the budget rather than the policy.

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_conflict_graph_backend::{
    ConflictGraphCandidateSelectionBackend, InferencePolicy,
};
use constraint_solver_model::{
    BackendEvidence, CandidateSelectionBackend, CandidateSelectionPoolReport,
    CandidateSelectionProblem, CandidateSelectionSearchTermination, CandidateSelectionSearchWork,
    CandidateSelectionSolveRequest, CandidateSelectionStatus,
    CandidateSelectionTerminationDisposition, CpSolveBudget, ExhaustedSearchCycleLimit,
    SmallCandidateSelectionBackend, ValidatedCandidateModel,
};
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;
use proptest::prelude::*;

#[path = "support/families.rs"]
mod families;

use families::{Family, RandomBinaryCsp, fixed_binary_csp, random_binary_csp};

const POLICIES: [InferencePolicy; 2] = [
    InferencePolicy::SingletonClosure,
    InferencePolicy::MaintainingArcConsistency,
];

fn solve(
    problem: &CandidateSelectionProblem,
    requested: NonZeroUsize,
    budget: CpSolveBudget,
    policy: InferencePolicy,
) -> CandidateSelectionPoolReport {
    ConflictGraphCandidateSelectionBackend::with_inference(policy)
        .solve_request(
            CandidateSelectionSolveRequest::builder()
                .model(ValidatedCandidateModel::new(problem).expect("valid model"))
                .budget(budget)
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

fn termination(report: &CandidateSelectionPoolReport) -> CandidateSelectionSearchTermination {
    report
        .evidence()
        .iter()
        .find_map(|evidence| {
            let BackendEvidence::CandidateSelectionSearchTermination { disposition, .. } = evidence
            else {
                return None;
            };
            match disposition {
                CandidateSelectionTerminationDisposition::Terminated(termination) => {
                    Some(*termination)
                }
                CandidateSelectionTerminationDisposition::NotStarted
                | CandidateSelectionTerminationDisposition::BackendFailed => None,
            }
        })
        .expect("a terminated search publishes a termination")
}

/// A limit far above anything the fixtures here consume, so it bounds nothing.
fn unbounded_in_practice() -> NonZeroU64 {
    NonZeroU64::new(1_000_000).expect("a million")
}

/// **The law: branching budget is the policy-independent half.**
///
/// On a generated space of fan-out-one binary CSPs — the regime in which the
/// two inference policies provably explore the same tree — they must consume
/// the *same* branching cycles and differ only in propagation cycles. That is
/// the property the split exists to provide: a budget that bounds branching
/// bounds the same thing under either policy.
///
/// Non-vacuity is asserted, not assumed: an instance with constraints must
/// make arc consistency spend strictly more propagation cycles, or the two
/// halves are not actually being metered apart.
#[test]
fn branching_budget_is_the_same_across_policies_on_every_generated_problem() {
    // Kept out of `proptest!` so the assertions can name the counters; the
    // generated space is the same shape the corpus law uses.
    for seed in 0..24_u64 {
        let problem = fixed_binary_csp(RandomBinaryCsp {
            name: "generated-budget",
            items: 6,
            domain: 4,
            density_percent: 60,
            fan_out: 1,
            seed,
        });
        let requested = NonZeroUsize::new(64).expect("sixty-four");
        let closure = work(&solve(
            &problem,
            requested,
            CpSolveBudget::Unbounded,
            InferencePolicy::SingletonClosure,
        ));
        let arc = work(&solve(
            &problem,
            requested,
            CpSolveBudget::Unbounded,
            InferencePolicy::MaintainingArcConsistency,
        ));
        assert_eq!(
            closure.branching_cycles, arc.branching_cycles,
            "seed {seed}: branching budget must not depend on the inference policy"
        );
        assert_eq!(
            closure.branching_cycles, closure.candidate_trials,
            "seed {seed}: a branching cycle is a candidate trial"
        );
        if problem.conflicts.is_empty() {
            continue;
        }
        assert!(
            arc.propagation_cycles > closure.propagation_cycles,
            "seed {seed}: arc consistency must spend more propagation budget \
             ({} against {}), or the two halves are not metered apart",
            arc.propagation_cycles,
            closure.propagation_cycles
        );
    }
}

/// **A split budget stops both policies at the same branching point.**
///
/// This is the experiment the old counter could not run. With the branching
/// half fixed and the propagation half generous, the two policies must consume
/// exactly the branching limit, whatever their propagation costs.
#[test]
fn a_split_budget_stops_both_policies_at_the_same_branching_point() {
    let problem = families::clique("coloring-clique-k6-k5", 6, 5);
    let branching = NonZeroU64::new(16).expect("sixteen");
    let requested = NonZeroUsize::new(8192).expect("eight thousand");
    for policy in POLICIES {
        let report = solve(
            &problem,
            requested,
            CpSolveBudget::split_search_cycle_limit(branching, unbounded_in_practice()),
            policy,
        );
        assert_eq!(
            work(&report).branching_cycles,
            branching.get(),
            "{policy:?} must consume exactly the branching limit"
        );
        assert_eq!(
            termination(&report),
            CandidateSelectionSearchTermination::SearchCycleBudgetExhausted {
                exhausted: ExhaustedSearchCycleLimit::Branching(branching)
            },
            "{policy:?} must stop on, and name, the branching limit"
        );
    }
}

/// **Negative control: the split did not simply remove a limit.**
///
/// A propagation-heavy instance under a small propagation budget must still
/// stop, and must name the propagation limit rather than the branching one.
#[test]
fn a_propagation_heavy_instance_still_terminates_on_its_propagation_budget() {
    let problem = families::latin_square(4);
    let propagation = NonZeroU64::new(32).expect("thirty-two");
    let requested = NonZeroUsize::new(8192).expect("eight thousand");
    let report = solve(
        &problem,
        requested,
        CpSolveBudget::split_search_cycle_limit(unbounded_in_practice(), propagation),
        InferencePolicy::MaintainingArcConsistency,
    );
    assert_eq!(work(&report).propagation_cycles, propagation.get());
    assert_eq!(
        termination(&report),
        CandidateSelectionSearchTermination::SearchCycleBudgetExhausted {
            exhausted: ExhaustedSearchCycleLimit::Propagation(propagation)
        }
    );
    assert_ne!(
        report.status(),
        CandidateSelectionStatus::Optimal,
        "a run stopped by a budget has not proved anything"
    );
}

/// **A truncated run names the budget that stopped it.**
///
/// All three limits are exercised, because the projection used to re-derive
/// the answer from the budget family and could only ever have named one.
#[test]
fn a_truncated_run_names_the_budget_that_stopped_it() {
    let problem = families::latin_square(4);
    let requested = NonZeroUsize::new(8192).expect("eight thousand");
    let small = NonZeroU64::new(8).expect("eight");

    let total = solve(
        &problem,
        requested,
        CpSolveBudget::search_cycle_limit(small),
        InferencePolicy::MaintainingArcConsistency,
    );
    assert_eq!(
        termination(&total),
        CandidateSelectionSearchTermination::SearchCycleBudgetExhausted {
            exhausted: ExhaustedSearchCycleLimit::Total(small)
        }
    );

    let assignments = solve(
        &problem,
        requested,
        CpSolveBudget::AssignmentLimit(small),
        InferencePolicy::SingletonClosure,
    );
    assert_eq!(
        termination(&assignments),
        CandidateSelectionSearchTermination::AssignmentBudgetExhausted { limit: small }
    );
}

/// **The single-number contract is unchanged.**
///
/// One number still bounds branching and propagation *together*. If it had
/// become one bound per kind, a consumer's worst case would have doubled with
/// no call site changing.
#[test]
fn the_total_budget_still_bounds_both_kinds_together() {
    let problem = families::latin_square(4);
    let requested = NonZeroUsize::new(8192).expect("eight thousand");
    let limit = NonZeroU64::new(64).expect("sixty-four");
    for policy in POLICIES {
        let report = solve(
            &problem,
            requested,
            CpSolveBudget::search_cycle_limit(limit),
            policy,
        );
        let counters = work(&report);
        assert_eq!(
            counters.branching_cycles + counters.propagation_cycles,
            limit.get(),
            "{policy:?}: one number must bound the sum, not each half"
        );
    }
}

/// **`Optimal` still requires a proved frontier.**
///
/// The status contract is what a budget change is most likely to break
/// silently: a run that stopped early must never claim optimality, under any
/// of the three limits.
#[test]
fn a_budget_stopped_run_never_claims_optimality() {
    let requested = NonZeroUsize::new(8192).expect("eight thousand");
    let small = NonZeroU64::new(4).expect("four");
    for Family { problem, .. } in families::pure_not_equals() {
        for budget in [
            CpSolveBudget::search_cycle_limit(small),
            CpSolveBudget::split_search_cycle_limit(small, small),
            CpSolveBudget::AssignmentLimit(small),
        ] {
            for policy in POLICIES {
                let report = solve(&problem, requested, budget, policy);
                if matches!(
                    termination(&report),
                    CandidateSelectionSearchTermination::FrontierExhausted
                        | CandidateSelectionSearchTermination::GoalSatisfied
                ) {
                    continue;
                }
                assert_ne!(
                    report.status(),
                    CandidateSelectionStatus::Optimal,
                    "{} under {policy:?} claimed optimality after a budget stop",
                    problem.name
                );
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// **The law: a branching limit bounds branching and nothing else.**
    ///
    /// Over a generated space, under either policy, a run stopped by the
    /// branching half consumes exactly that many branching cycles - never
    /// fewer because propagation ate them, never more.
    #[test]
    fn a_branching_limit_bounds_exactly_the_branching_cycles(
        items in 4_usize..=7_usize,
        domain in 2_usize..=5_usize,
        density_percent in 40_u64..=90_u64,
        fan_out in 1_usize..=2_usize,
        limit in 1_u64..=12_u64,
    ) {
        prop_assume!(fan_out <= domain);
        let problem = random_binary_csp(RandomBinaryCsp {
            name: "generated-branching-limit",
            items,
            domain,
            density_percent,
            fan_out,
            seed: 239,
        });
        assert_branching_limit(&problem, limit)?;
    }
}

fn assert_branching_limit(
    problem: &CandidateSelectionProblem,
    limit: u64,
) -> Result<(), proptest::test_runner::TestCaseError> {
    let branching = NonZeroU64::new(limit).expect("a non-zero limit");
    let requested = NonZeroUsize::new(4096).expect("four thousand");
    for policy in POLICIES {
        let report = solve(
            problem,
            requested,
            CpSolveBudget::split_search_cycle_limit(branching, unbounded_in_practice()),
            policy,
        );
        let counters = work(&report);
        prop_assert!(
            counters.branching_cycles <= branching.get(),
            "{policy:?} exceeded the branching limit"
        );
        // Stated in the direction that is actually a law. Reaching the
        // limit does not imply stopping on it: a search can exhaust its
        // frontier on exactly the last permitted trial. What must hold is
        // the converse - a run that stopped on a search-cycle budget
        // stopped on the *branching* one, since propagation is unbounded
        // in practice here, and consumed exactly that many.
        if let CandidateSelectionSearchTermination::SearchCycleBudgetExhausted { exhausted } =
            termination(&report)
        {
            prop_assert_eq!(exhausted, ExhaustedSearchCycleLimit::Branching(branching));
            prop_assert_eq!(counters.branching_cycles, branching.get());
        }
    }
    Ok(())
}

#[test]
fn saved_binary_csp_regressions() {
    for (items, domain, density_percent, limit) in [(4, 2, 40, 2), (7, 4, 62, 7)] {
        let problem = fixed_binary_csp(RandomBinaryCsp {
            name: "fixed-branching-limit",
            items,
            domain,
            density_percent,
            fan_out: 2,
            seed: 239,
        });
        assert_branching_limit(&problem, limit).expect("saved branching-limit regression");
    }
}

/// **The law: preflight and the solve agree, for every backend and every
/// budget shape.**
///
/// Splitting the search-cycle limit created a way for the two to disagree:
/// Pumpkin's termination hook is a single counter, so it accepts a total limit
/// and rejects a split one — while `BudgetKind` had one family covering both,
/// so `supports_budget` said yes to a request the solve would refuse. Routing
/// reads the advertisement, so the disagreement is a request accepted by a
/// backend that cannot serve it.
///
/// `BudgetKind` now distinguishes the two, which makes the disagreement
/// unconstructible; this law is what keeps it that way as backends change.
#[test]
fn every_backend_accepts_exactly_the_budgets_it_advertises() {
    let problem = families::coloring("pigeonhole-sat", 2, 2, &[(0, 1)]);
    let one = NonZeroU64::MIN;
    let budgets = [
        CpSolveBudget::Unbounded,
        CpSolveBudget::AssignmentLimit(one),
        CpSolveBudget::search_cycle_limit(one),
        CpSolveBudget::split_search_cycle_limit(one, one),
        CpSolveBudget::time_limit(std::time::Duration::from_millis(1)),
    ];
    let backends: [(&str, &dyn CandidateSelectionBackend); 4] = [
        ("conflict-graph", &ConflictGraphCandidateSelectionBackend),
        (
            "conflict-graph-mac",
            &ConflictGraphCandidateSelectionBackend::with_inference(
                InferencePolicy::MaintainingArcConsistency,
            ),
        ),
        ("pumpkin", &PumpkinCandidateSelectionBackend),
        ("small", &SmallCandidateSelectionBackend),
    ];
    for (name, backend) in backends {
        let capabilities = backend.capabilities();
        for budget in budgets {
            let advertised = capabilities.supports_budget(budget);
            let report = backend
                .solve_request(
                    CandidateSelectionSolveRequest::builder()
                        .model(ValidatedCandidateModel::new(&problem).expect("valid model"))
                        .budget(budget)
                        .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(NonZeroUsize::MIN, constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder))
                        .build(),
                )
                .into_pool_report();
            let accepted = !matches!(
                report.status(),
                CandidateSelectionStatus::Unsupported { .. }
            );
            assert_eq!(
                advertised,
                accepted,
                "{name} advertises {advertised} for {} but the solve {}",
                budget.label(),
                if accepted {
                    "accepted it"
                } else {
                    "refused it"
                }
            );
        }
    }
}

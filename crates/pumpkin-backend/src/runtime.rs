// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "rustfmt rewrites pub(in crate) to pub(crate), while plain pub would leak private runtime helpers"
)]

use std::ops::ControlFlow;

use constraint_solver_core::CpSolveBudget;
use pumpkin_conflict_resolvers::resolvers::ResolutionResolver;
use pumpkin_core::{
    DefaultBrancher, Solver,
    constraints::Constraint,
    options::SolverOptions,
    results::{CSPSolverExecutionFlag, SolutionReference},
    termination::{Indefinite, TerminationCondition, TimeBudget},
};

use pumpkin_core::optimisation::solution_callback::SolutionCallback;

#[derive(Clone, Copy, Debug)]
pub(crate) struct ContinueOptimisation;

/// Deterministic cap on Pumpkin's documented search-loop termination polls.
///
/// A cycle is consumed before its corresponding search-loop body runs. This
/// is intentionally a backend work unit, not an assignment-count claim.
#[derive(Debug)]
struct SearchCycleLimit {
    remaining: u64,
}

impl SearchCycleLimit {
    const fn new(limit: u64) -> Self {
        Self { remaining: limit }
    }
}

impl TerminationCondition for SearchCycleLimit {
    fn should_stop(&mut self) -> bool {
        if self.remaining == 0 {
            true
        } else {
            self.remaining -= 1;
            false
        }
    }
}

impl SolutionCallback<DefaultBrancher, ResolutionResolver> for ContinueOptimisation {
    type Stop = ();

    fn on_solution_callback(
        &mut self,
        _solver: &Solver,
        _solution: SolutionReference<'_>,
        _brancher: &DefaultBrancher,
        _resolver: &ResolutionResolver,
    ) -> ControlFlow<Self::Stop> {
        ControlFlow::Continue(())
    }
}

#[derive(Debug)]
pub(crate) enum TranslationFailure {
    Unsupported(String),
    Infeasible(String),
    CandidateSelection(constraint_solver_core::CandidateSelectionTerminalCause),
}

impl TranslationFailure {
    pub(crate) fn unsupported(reason: impl Into<String>) -> Self {
        Self::Unsupported(reason.into())
    }

    pub(crate) fn infeasible(reason: impl Into<String>) -> Self {
        Self::Infeasible(reason.into())
    }

    pub(crate) const fn candidate_selection(
        cause: constraint_solver_core::CandidateSelectionTerminalCause,
    ) -> Self {
        Self::CandidateSelection(cause)
    }
}

/// Nogood-arena preallocation in MB for solvers built by this backend.
///
/// Pumpkin's default preallocates 50MB per solver, which dominates allocation
/// profiles when many short-lived solvers run inside one process. The arena is
/// a growable `Vec`, so this only sizes the initial reservation; solves that
/// learn more nogoods than this reallocate transparently. The problems this
/// backend translates are small finite-domain selection and exact models, so a
/// few MB covers typical learned-nogood volume.
const NOGOOD_ARENA_PREALLOCATED_MB: usize = 4;

/// Creates a Pumpkin solver with a right-sized nogood-arena preallocation.
///
/// Behaves identically to `Solver::default()` (same deterministic RNG seed and
/// learning options) apart from the smaller initial arena reservation.
pub(crate) fn new_solver() -> Solver {
    Solver::with_options(SolverOptions {
        memory_preallocated: NOGOOD_ARENA_PREALLOCATED_MB,
        ..SolverOptions::default()
    })
}

pub(crate) fn termination_from_budget(
    backend_name: &str,
    budget: CpSolveBudget,
) -> Result<Box<dyn TerminationCondition>, String> {
    match budget {
        CpSolveBudget::Unbounded => Ok(Box::new(Indefinite)),
        // Pumpkin's `should_stop` hook is a single counter over its whole solver
        // loop; it cannot distinguish a branching poll from a propagation poll.
        // A split limit is therefore rejected rather than mapped onto that one
        // counter by summing or by picking one half, either of which would
        // silently give the limit a meaning the caller did not ask for.
        CpSolveBudget::SearchCycleLimit(limits) => limits.total().map_or_else(
            || {
                Err(format!(
                    "backend {backend_name} does not support a split search-cycle budget {}",
                    limits.label()
                ))
            },
            |limit| {
                let condition: Box<dyn TerminationCondition> =
                    Box::new(SearchCycleLimit::new(limit.get()));
                Ok(condition)
            },
        ),
        CpSolveBudget::TimeLimit(duration) => Ok(Box::new(TimeBudget::starting_now(duration))),
        // Pumpkin cannot honor a complete-assignments budget: its
        // `TerminationCondition::should_stop` hook receives no solver state,
        // is polled once per propagate/decide step rather than per complete
        // assignment, and the engine exposes no assignment or decision
        // counters to termination conditions. Mapping the limit onto poll
        // counts would silently change the budget's meaning, so the budget
        // stays typed-unsupported until upstream exposes a countable hook.
        CpSolveBudget::AssignmentLimit(max_assignments) => Err(format!(
            "backend {backend_name} does not support assignment budget of {}",
            max_assignments.get()
        )),
    }
}

pub(crate) fn i32_value(value: i64, context: impl AsRef<str>) -> Result<i32, TranslationFailure> {
    i32::try_from(value).map_err(|_error| {
        TranslationFailure::unsupported(format!("{} is outside i32 range", context.as_ref()))
    })
}

pub(crate) fn post(
    solver: &mut Solver,
    constraint: impl Constraint,
    label: &str,
) -> Result<(), TranslationFailure> {
    solver.add_constraint(constraint).post();
    // Pumpkin queues the propagators on post. Run root propagation before
    // the caller inspects domains or starts its budgeted search.
    match solver.propagate_to_fixpoint() {
        CSPSolverExecutionFlag::Feasible => Ok(()),
        CSPSolverExecutionFlag::Infeasible => Err(TranslationFailure::infeasible(format!(
            "constraint {label} proved infeasible at root"
        ))),
        CSPSolverExecutionFlag::Timeout => Err(TranslationFailure::unsupported(format!(
            "root propagation for constraint {label} stopped unexpectedly"
        ))),
    }
}

#[cfg(test)]
mod root_propagation_tests {
    use pumpkin_constraints::{binary_not_equals, equals};
    use pumpkin_core::results::SatisfactionResult;

    use super::*;

    #[test]
    fn posting_updates_root_domains_and_reports_root_contradiction() {
        let mut solver = new_solver();
        let item = solver.new_bounded_integer(0, 1);

        let tag = solver.new_constraint_tag();
        assert!(post(&mut solver, equals([item], 0, tag), "choose zero").is_ok());
        assert_eq!(solver.upper_bound(&item), 0);

        let tag = solver.new_constraint_tag();
        let result = post(&mut solver, equals([item], 1, tag), "choose one");
        assert!(matches!(
            result,
            Err(TranslationFailure::Infeasible(reason))
                if reason.contains("choose one") && reason.contains("root")
        ));
    }

    #[test]
    fn posting_does_not_search_an_inconsistent_two_color_triangle() {
        let mut solver = new_solver();
        let first = solver.new_bounded_integer(0, 1);
        let second = solver.new_bounded_integer(0, 1);
        let third = solver.new_bounded_integer(0, 1);

        for (left, right) in [(first, second), (second, third), (third, first)] {
            let tag = solver.new_constraint_tag();
            assert!(post(&mut solver, binary_not_equals(left, right, tag), "edge").is_ok());
        }

        let mut brancher = solver.default_brancher();
        let mut resolver = ResolutionResolver::default();
        let result = solver.satisfy(&mut brancher, &mut Indefinite, &mut resolver);
        assert!(matches!(result, SatisfactionResult::Unsatisfiable(..)));
    }
}

#[cfg(test)]
mod search_cycle_limit_tests {
    use super::*;

    #[test]
    fn one_cycle_allows_one_continuation_then_stops() {
        let mut limit = SearchCycleLimit::new(1);
        assert!(
            !limit.should_stop(),
            "the first poll should admit one cycle"
        );
        assert!(limit.should_stop(), "the second poll should stop the solve");
        assert!(
            limit.should_stop(),
            "an exhausted limit must remain stopped"
        );
    }
}

// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Study-run phase allowance construction.

use crate::StudyBudget;
use crate::fixtures::rectangles::ClusteredRectangles;
use crate::selector::UnweightedRelated;
use constraint_solver_lns::{
    DeclaredEvaluationAllowance, DeclaredValidationAllowance, PhaseWorkBudget,
    PhaseWorkBudgetComponents, Problem,
};

fn units(iterations: u64, destroy: usize) -> u64 {
    iterations
        .saturating_mul(u64::try_from(destroy).unwrap_or(u64::MAX))
        .saturating_mul(128)
        .saturating_add(iterations)
}

fn counted<W: Problem<Work = constraint_solver_lns::CountedWorkSpec>>(
    iterations: u64,
    destroy: usize,
) -> PhaseWorkBudget<W::Work> {
    let work = constraint_solver_lns::CountedWork(units(iterations, destroy));
    PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: work,
        realization: work,
        repair_construction: work,
        backend: work,
        materialization: work,
        evaluation: work,
        validation: work,
    })
}

impl StudyBudget for ClusteredRectangles {
    fn phase_work_budget(&self, iterations: u64, destroy: usize) -> PhaseWorkBudget<Self::Work> {
        counted::<Self>(iterations, destroy)
    }
}
impl StudyBudget for constraint_solver_example_lns_graph_coloring::GraphColouring {
    fn phase_work_budget(&self, iterations: u64, destroy: usize) -> PhaseWorkBudget<Self::Work> {
        counted::<Self>(iterations, destroy)
    }
}
impl<V, Q> StudyBudget for constraint_solver_lns::CspProblem<V, Q>
where
    V: Copy + Eq,
    Q: Copy + Ord,
{
    fn phase_work_budget(&self, iterations: u64, destroy: usize) -> PhaseWorkBudget<Self::Work> {
        let work_units = units(iterations, destroy);
        let work = constraint_solver_lns::CountedWork(work_units);
        PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
            selection: work,
            realization: work,
            repair_construction: work,
            backend: work,
            materialization: work,
            evaluation: DeclaredEvaluationAllowance {
                evaluations: work_units,
                constraint_tests: work_units,
                soft_objective_evaluations: work_units,
            },
            validation: DeclaredValidationAllowance {
                validations: work_units,
                decisions: work_units,
                constraint_tests: work_units,
                soft_objective_evaluations: work_units,
                evaluation_comparisons: work_units,
            },
        })
    }
}
impl<P: StudyBudget> StudyBudget for UnweightedRelated<P> {
    fn phase_work_budget(&self, iterations: u64, destroy: usize) -> PhaseWorkBudget<Self::Work> {
        self.inner().phase_work_budget(iterations, destroy)
    }
}

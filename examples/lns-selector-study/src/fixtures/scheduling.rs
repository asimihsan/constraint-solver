// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Frozen two-week employee-scheduling cells.

use constraint_solver_example_lns_employee_scheduling::{
    Instance, Shift, schedule_problem, two_week_instance,
};
use constraint_solver_lns::{DeterministicRng, ReproducibleRng as _};

use crate::manifest::{
    EmployeeDeclaration, FixtureDeclaration, FixtureInputs, InitialAssignment, ShiftDeclaration,
};

/// One realized scheduling start and complete instance declaration.
pub struct SchedulingCase {
    /// Random total assignment from the frozen start stream.
    pub initial: Vec<Shift>,
    /// Numeric start-seed namespace, distinct from search seeds.
    pub start_seed: u64,
    /// Complete readable declaration.
    pub declaration: FixtureDeclaration,
}

impl SchedulingCase {
    /// Returns the direct structural inputs represented by this case.
    #[must_use]
    pub fn inputs(&self) -> FixtureInputs {
        FixtureInputs {
            declaration: self.declaration.clone(),
            initial_assignment: InitialAssignment::EmployeeShifts(
                self.initial.iter().copied().map(shift).collect(),
            ),
        }
    }
}

/// Realizes cell `0..50` without touching the search stream.
#[must_use]
pub fn cell(index: u64) -> SchedulingCase {
    assert!(index < 50, "the frozen study has fifty scheduling starts");
    let instance = two_week_instance();
    let problem = schedule_problem(&instance);
    let start_seed = 30_000_u64.saturating_add(index);
    let mut start_rng = DeterministicRng::new(start_seed).fork("initial-assignment");
    SchedulingCase {
        initial: problem.random_assignment(&mut start_rng),
        start_seed,
        declaration: declaration(&instance),
    }
}

fn declaration(instance: &Instance) -> FixtureDeclaration {
    FixtureDeclaration::EmployeeScheduling {
        days: instance.days,
        employees: instance
            .employees
            .iter()
            .map(|employee| EmployeeDeclaration {
                name: employee.name.to_owned(),
                can_work: employee.can_work.iter().copied().map(shift).collect(),
                requests: employee
                    .requests
                    .iter()
                    .map(|(day, wanted)| (*day, shift(*wanted)))
                    .collect(),
            })
            .collect(),
        coverage_minimums: instance.coverage_minimums,
        max_consecutive_workdays: instance.max_consecutive_workdays,
        forbidden_successions: instance
            .forbidden_successions
            .iter()
            .map(|(today, tomorrow)| (shift(*today), shift(*tomorrow)))
            .collect(),
    }
}

const fn shift(value: Shift) -> ShiftDeclaration {
    match value {
        Shift::Off => ShiftDeclaration::Off,
        Shift::Early => ShiftDeclaration::Early,
        Shift::Late => ShiftDeclaration::Late,
        Shift::Night => ShiftDeclaration::Night,
    }
}

#[cfg(test)]
mod tests {
    use constraint_solver_example_lns_employee_scheduling::{Shift, two_week_instance};

    use super::declaration;

    #[test]
    fn readable_public_instance_field_mutants_differ_directly() {
        let original = two_week_instance();
        let expected = declaration(&original);
        let mut mutants = Vec::new();

        let mut days = original.clone();
        days.days = days.days.saturating_add(1);
        mutants.push(("days", days));
        let mut employee_order = original.clone();
        employee_order.employees.swap(0, 1);
        mutants.push(("employee order", employee_order));
        let mut employee_name = original.clone();
        employee_name.employees[0].name = "Ada-mutant";
        mutants.push(("employee name", employee_name));
        let mut availability = original.clone();
        availability.employees[0].can_work.rotate_left(1);
        mutants.push(("availability", availability));
        let mut request = original.clone();
        request.employees[0].requests[0].0 = request.employees[0].requests[0].0.saturating_add(1);
        mutants.push(("request", request));
        let mut coverage = original.clone();
        coverage.coverage_minimums[0] = coverage.coverage_minimums[0].saturating_sub(1);
        mutants.push(("coverage", coverage));
        let mut workdays = original.clone();
        workdays.max_consecutive_workdays = workdays.max_consecutive_workdays.saturating_add(1);
        mutants.push(("maximum workdays", workdays));
        let mut succession = original;
        succession.forbidden_successions[0] = (Shift::Early, Shift::Night);
        mutants.push(("forbidden succession", succession));

        for (name, mutant) in mutants {
            assert_ne!(
                declaration(&mutant),
                expected,
                "the readable {name} field must participate in structural equality"
            );
        }
    }
}

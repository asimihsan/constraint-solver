// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent validation for generated employee-scheduling instances.
//!
//! This module deliberately does not call [`crate::schedule_problem`] or
//! [`crate::quality`]. It is the second implementation of the scheduling
//! rules used by generated-family laws and therefore catches declaration and
//! objective drift.

use crate::{Instance, ScheduleQuality, Shift, WORKING_SHIFTS};

/// One concrete failure found by the independent checker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScheduleFailure {
    /// The state has no value for one or more cells.
    StateArity {
        /// Number of cells declared by the instance.
        expected: usize,
        /// Number of cells supplied by the state.
        actual: usize,
    },
    /// A cell contains a shift outside its employee's availability.
    Unavailable {
        /// Employee owning the cell.
        employee: usize,
        /// Day owning the cell.
        day: u32,
        /// Invalid submitted shift.
        shift: Shift,
    },
    /// A day and shift does not meet its minimum coverage.
    Coverage {
        /// Day with insufficient staffing.
        day: u32,
        /// Understaffed shift.
        shift: Shift,
        /// Required number of employees.
        minimum: u32,
        /// Number of assigned employees.
        staffed: u32,
    },
    /// A forbidden pair occurs for one employee.
    ForbiddenSuccession {
        /// Employee owning the pair.
        employee: usize,
        /// Second day in the pair.
        day: u32,
        /// First shift in the pair.
        previous: Shift,
        /// Second shift in the pair.
        current: Shift,
    },
    /// A working window is longer than the instance allows.
    ConsecutiveWorkdays {
        /// Employee owning the run.
        employee: usize,
        /// First day in the reported run.
        start: u32,
        /// Length of the reported run.
        length: u32,
    },
}

/// Direct feasibility and objective results for one complete schedule.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScheduleCheck {
    /// Whether no hard rule was violated.
    pub feasible: bool,
    /// Every hard-rule violation, in deterministic instance order.
    pub failures: Vec<ScheduleFailure>,
    /// Objective recomputed directly from the instance.
    pub quality: ScheduleQuality,
}

impl ScheduleCheck {
    /// Returns whether the independently checked state is feasible.
    #[must_use]
    pub fn is_feasible(&self) -> bool {
        self.feasible
    }
}

/// Checks availability, coverage, forbidden successions, and maximum runs.
///
/// The quality is returned even when the state is infeasible so that a study
/// can retain one row for every attempted repair and separately rank it by a
/// feasibility-first policy.
#[must_use]
pub fn check_schedule(instance: &Instance, state: &[Shift]) -> ScheduleCheck {
    let days = usize::try_from(instance.days).unwrap_or(usize::MAX);
    let expected = instance.employees.len().saturating_mul(days);
    let mut failures = Vec::new();
    if state.len() != expected {
        failures.push(ScheduleFailure::StateArity {
            expected,
            actual: state.len(),
        });
        return ScheduleCheck {
            feasible: false,
            failures,
            quality: ScheduleQuality {
                worst_overshoot: 0,
                preference_violations: 0,
            },
        };
    }

    for (employee, spec) in instance.employees.iter().enumerate() {
        for day in 0..instance.days {
            let shift = state[instance.slot(employee, day)];
            if shift != Shift::Off && !spec.can_work.contains(&shift) {
                failures.push(ScheduleFailure::Unavailable {
                    employee,
                    day,
                    shift,
                });
            }
        }
    }

    let staffing = staffing_by_day(instance, state);
    let mut worst_overshoot = 0_u32;
    for day in 0..instance.days {
        for (index, shift) in WORKING_SHIFTS.iter().enumerate() {
            let staffed = staffing[usize::try_from(day).unwrap_or(usize::MAX)][index];
            let minimum = instance.coverage_minimums[index];
            if staffed < minimum {
                failures.push(ScheduleFailure::Coverage {
                    day,
                    shift: *shift,
                    minimum,
                    staffed,
                });
            }
            worst_overshoot = worst_overshoot.max(staffed.saturating_sub(minimum));
        }
    }

    for employee in 0..instance.employees.len() {
        for day in 1..instance.days {
            let previous = state[instance.slot(employee, day - 1)];
            let current = state[instance.slot(employee, day)];
            if instance
                .forbidden_successions
                .iter()
                .any(|(first, second)| *first == previous && *second == current)
            {
                failures.push(ScheduleFailure::ForbiddenSuccession {
                    employee,
                    day,
                    previous,
                    current,
                });
            }
        }
        let mut run = 0_u32;
        for day in 0..instance.days {
            if state[instance.slot(employee, day)] == Shift::Off {
                run = 0;
            } else {
                run += 1;
                if run > instance.max_consecutive_workdays {
                    failures.push(ScheduleFailure::ConsecutiveWorkdays {
                        employee,
                        start: day + 1 - run,
                        length: run,
                    });
                }
            }
        }
    }

    ScheduleCheck {
        feasible: failures.is_empty(),
        failures,
        quality: direct_quality(instance, state, worst_overshoot),
    }
}

fn staffing_by_day(instance: &Instance, state: &[Shift]) -> Vec<[u32; 3]> {
    let mut staffing = vec![[0_u32; 3]; usize::try_from(instance.days).unwrap_or(usize::MAX)];
    for employee in 0..instance.employees.len() {
        for day in 0..instance.days {
            let assigned = state[instance.slot(employee, day)];
            if let Some(index) = WORKING_SHIFTS.iter().position(|shift| *shift == assigned) {
                let day_index = usize::try_from(day).unwrap_or(usize::MAX);
                staffing[day_index][index] = staffing[day_index][index].saturating_add(1);
            }
        }
    }
    staffing
}

fn direct_quality(instance: &Instance, state: &[Shift], worst_overshoot: u32) -> ScheduleQuality {
    let preference_violations = instance
        .employees
        .iter()
        .enumerate()
        .flat_map(|(employee, spec)| {
            spec.requests
                .iter()
                .map(move |(day, wanted)| (employee, day, wanted))
        })
        .filter(|(employee, day, wanted)| state[instance.slot(*employee, **day)] != **wanted)
        .count();
    let preference_violation_count = u32::try_from(preference_violations).unwrap_or(u32::MAX);
    ScheduleQuality {
        worst_overshoot,
        preference_violations: preference_violation_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, FamilySplit, InstanceFamily, ScheduleGeneratorSpec, tiny_instance};
    use constraint_solver_lns::{Evaluation as _, EvaluationContext, Problem as _};

    #[test]
    fn checker_reports_wrong_arity_without_indexing_the_state() {
        let check = check_schedule(&tiny_instance(), &[Shift::Off]);
        assert_eq!(
            check.failures,
            vec![ScheduleFailure::StateArity {
                expected: 6,
                actual: 1
            }]
        );
        assert!(!check.is_feasible());
    }

    #[test]
    fn checker_finds_a_hand_constructed_window_violation() {
        let instance = tiny_instance();
        let state = vec![
            Shift::Early,
            Shift::Early,
            Shift::Early,
            Shift::Off,
            Shift::Off,
            Shift::Off,
        ];
        let check = check_schedule(&instance, &state);
        assert!(
            check
                .failures
                .contains(&ScheduleFailure::ConsecutiveWorkdays {
                    employee: 0,
                    start: 0,
                    length: 3
                })
        );
        assert!(!check.is_feasible());
    }

    #[test]
    fn generated_family_replays_and_keeps_whole_instances_disjoint() {
        let family = InstanceFamily::new(ScheduleGeneratorSpec::default(), 41)
            .expect("default generator specification");
        let first = family.all();
        assert_eq!(first, family.all());
        let training = family.training();
        let validation = family.validation();
        let test = family.test();
        assert_eq!(training.len(), 9);
        assert_eq!(validation.len(), 4);
        assert_eq!(test.len(), 4);
        assert!(
            training
                .iter()
                .all(|item| item.split == FamilySplit::Training)
        );
        assert!(
            validation
                .iter()
                .all(|item| item.split == FamilySplit::Validation)
        );
        assert!(test.iter().all(|item| item.split == FamilySplit::Test));
        assert!(training.iter().all(|item| {
            !validation
                .iter()
                .any(|other| item.instance == other.instance)
                && !test.iter().any(|other| item.instance == other.instance)
        }));
        assert_ne!(family.held_out().as_slice(), []);
    }

    #[test]
    fn held_out_size_changes_instance_scale() {
        let family = InstanceFamily::new(ScheduleGeneratorSpec::default(), 41)
            .expect("default family is valid");
        let smallest = family.generate(FamilySplit::Training, 0, 1);
        let largest = family.generate(FamilySplit::Test, 0, 6);
        assert_eq!(smallest.instance.employees.len(), 3);
        assert_eq!(smallest.instance.days, 3);
        assert_eq!(largest.instance.employees.len(), 8);
        assert_eq!(largest.instance.days, 14);
        let beyond_family = family.generate(FamilySplit::Test, 0, u32::MAX);
        assert_eq!(beyond_family.instance.employees.len(), 8);
        assert_eq!(beyond_family.instance.days, 14);
    }

    #[test]
    fn generated_small_instance_agrees_with_the_declared_problem() {
        let spec = ScheduleGeneratorSpec {
            employees: Bounds::new(2, 2),
            horizon_days: Bounds::new(3, 3),
            coverage_minimum: Bounds::new(0, 0),
            availability_per_mille: Bounds::new(1_000, 1_000),
            preference_per_mille: Bounds::new(1_000, 1_000),
            max_consecutive_workdays: Bounds::new(3, 3),
            forbidden_succession_per_mille: 0,
            training_lineages: 1,
            validation_lineages: 1,
            test_lineages: 1,
            training_sizes: vec![1],
            validation_sizes: vec![2],
            test_sizes: vec![3],
            held_out_sizes: vec![4],
        };
        let generated = InstanceFamily::new(spec, 17)
            .expect("small generator specification")
            .generate(FamilySplit::Training, 0, 1);
        let state = vec![Shift::Off; generated.instance.employees.len() * 3];
        let checked = check_schedule(&generated.instance, &state);
        let declared = crate::schedule_problem(&generated.instance)
            .evaluate_with_work(&state, EvaluationContext::RunSetup)
            .0;
        assert_eq!(checked.quality, *declared.score().quality());
        assert_eq!(checked.feasible, declared.conflicts().is_empty());
    }
}

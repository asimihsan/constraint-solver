// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Direct initial-score oracle over the retained readable fixture inputs.

use crate::manifest::{FixtureDeclaration, FixtureInputs, InitialAssignment, ShiftDeclaration};

/// Direct feasibility-first score fields retained by a study row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InitialScore {
    /// Number of violated hard constraints.
    pub violations: u32,
    /// Fixture-specific quality tuple.
    pub quality: Vec<u32>,
}

/// Recomputes a start score without consulting runner state or generated outcomes.
#[must_use]
pub fn recompute_initial_score(inputs: &FixtureInputs) -> Option<InitialScore> {
    match (&inputs.declaration, &inputs.initial_assignment) {
        (
            FixtureDeclaration::GraphColouring { order, edges, .. },
            InitialAssignment::GraphColours(colours),
        ) => graph_score(*order, edges, colours),
        (
            FixtureDeclaration::DeclaredNQueens {
                domains,
                constraints,
                ..
            },
            InitialAssignment::QueenRows(rows),
        ) => {
            if rows.len() != domains.len()
                || rows
                    .iter()
                    .zip(domains)
                    .any(|(row, domain)| !domain.contains(row))
            {
                return None;
            }
            let violations = constraints.iter().try_fold(0_u32, |count, constraint| {
                let [left, right] = constraint.scope.map(usize::from);
                let (&left_row, &right_row) = (rows.get(left)?, rows.get(right)?);
                let satisfied =
                    left_row != right_row && left_row.abs_diff(right_row) != constraint.column_gap;
                count.checked_add(u32::from(!satisfied))
            })?;
            Some(InitialScore {
                violations,
                quality: Vec::new(),
            })
        }
        (
            FixtureDeclaration::ClusteredRectangles {
                rectangle_size,
                gap,
                domains,
                hard_pairs,
            },
            InitialAssignment::RectanglePositions(positions),
        ) => rectangle_score(*rectangle_size, *gap, domains, hard_pairs, positions),
        (
            FixtureDeclaration::EmployeeScheduling {
                days,
                employees,
                coverage_minimums,
                max_consecutive_workdays,
                forbidden_successions,
            },
            InitialAssignment::EmployeeShifts(shifts),
        ) => schedule_score(
            *days,
            employees,
            *coverage_minimums,
            *max_consecutive_workdays,
            forbidden_successions,
            shifts,
        ),
        _ => None,
    }
}

fn graph_score(order: usize, edges: &[(usize, usize)], colours: &[u8]) -> Option<InitialScore> {
    if colours.len() != order {
        return None;
    }
    let violations = edges.iter().try_fold(0_u32, |count, &(left, right)| {
        let equal = colours.get(left)? == colours.get(right)?;
        count.checked_add(u32::from(equal))
    })?;
    Some(InitialScore {
        violations,
        quality: Vec::new(),
    })
}

fn rectangle_score(
    size: (i32, i32),
    gap: i32,
    domains: &[Vec<(i32, i32)>],
    hard_pairs: &[(usize, usize)],
    positions: &[(i32, i32)],
) -> Option<InitialScore> {
    if positions.len() != domains.len()
        || positions
            .iter()
            .zip(domains)
            .any(|(position, domain)| !domain.contains(position))
    {
        return None;
    }
    let violations = hard_pairs.iter().try_fold(0_u32, |count, &(left, right)| {
        let too_close =
            rectangles_too_close(*positions.get(left)?, *positions.get(right)?, size, gap);
        count.checked_add(u32::from(too_close))
    })?;
    Some(InitialScore {
        violations,
        quality: Vec::new(),
    })
}

fn rectangles_too_close(
    first: (i32, i32),
    second: (i32, i32),
    size: (i32, i32),
    minimum_gap: i32,
) -> bool {
    let (width, height, gap) = (i64::from(size.0), i64::from(size.1), i64::from(minimum_gap));
    let (first_x, first_y) = (i64::from(first.0), i64::from(first.1));
    let (second_x, second_y) = (i64::from(second.0), i64::from(second.1));
    first_x < second_x + width + gap
        && second_x < first_x + width + gap
        && first_y < second_y + height + gap
        && second_y < first_y + height + gap
}

fn schedule_score(
    days: u32,
    employees: &[crate::manifest::EmployeeDeclaration],
    coverage_minimums: [u32; 3],
    max_consecutive_workdays: u32,
    forbidden_successions: &[(ShiftDeclaration, ShiftDeclaration)],
    shifts: &[ShiftDeclaration],
) -> Option<InitialScore> {
    let day_count = usize::try_from(days).ok()?;
    if shifts.len() != employees.len().checked_mul(day_count)? {
        return None;
    }
    let working = [
        ShiftDeclaration::Early,
        ShiftDeclaration::Late,
        ShiftDeclaration::Night,
    ];
    let mut violations = 0_u32;
    let mut worst_overshoot = 0_u32;
    for day in 0..day_count {
        for (index, wanted) in working.iter().enumerate() {
            let raw_staffed_count = employees
                .iter()
                .enumerate()
                .filter(|(employee, _)| shifts[employee * day_count + day] == *wanted)
                .count();
            let staffed_count = u32::try_from(raw_staffed_count).ok()?;
            violations =
                violations.checked_add(u32::from(staffed_count < coverage_minimums[index]))?;
            worst_overshoot =
                worst_overshoot.max(staffed_count.saturating_sub(coverage_minimums[index]));
        }
    }
    for employee in 0..employees.len() {
        let assignments = &shifts[employee * day_count..(employee + 1) * day_count];
        for pair in assignments.windows(2) {
            let forbidden = matches!(pair, [previous, next]
                if forbidden_successions.contains(&(*previous, *next)));
            violations = violations.checked_add(u32::from(forbidden))?;
        }
        let window = usize::try_from(max_consecutive_workdays)
            .ok()?
            .checked_add(1)?;
        if window <= assignments.len() {
            for span in assignments.windows(window) {
                violations =
                    violations.checked_add(u32::from(!span.contains(&ShiftDeclaration::Off)))?;
            }
        }
    }
    let preference_violations =
        employees
            .iter()
            .enumerate()
            .try_fold(0_u32, |total, (employee, declaration)| {
                declaration.requests.iter().try_fold(
                    total,
                    |preference_total, (requested_day, wanted)| {
                        let day_index = usize::try_from(*requested_day).ok()?;
                        let mismatch = shifts.get(employee * day_count + day_index)? != wanted;
                        preference_total.checked_add(u32::from(mismatch))
                    },
                )
            })?;
    Some(InitialScore {
        violations,
        quality: vec![worst_overshoot, preference_violations],
    })
}

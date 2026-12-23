// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Readable realized fixture declarations and complete starting assignments.

use serde::{Deserialize, Serialize};

use crate::fixtures::colouring::{queen_five, sparse};
use crate::fixtures::nqueens;
use crate::fixtures::rectangles::ClusteredRectangles;
use crate::fixtures::scheduling;

/// One shift in the readable scheduling declaration and assignment.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShiftDeclaration {
    /// Not working.
    Off,
    /// Early shift.
    Early,
    /// Late shift.
    Late,
    /// Night shift.
    Night,
}

/// One employee in the complete scheduling declaration.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EmployeeDeclaration {
    /// Display name.
    pub name: String,
    /// Shifts this employee can work.
    pub can_work: Vec<ShiftDeclaration>,
    /// Requested day and shift pairs.
    pub requests: Vec<(u32, ShiftDeclaration)>,
}

/// One binary constraint in the declared n-queens model.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NQueensConstraintDeclaration {
    /// Pair of queen variables.
    pub scope: [u8; 2],
    /// Distance between their columns.
    pub column_gap: u8,
}

/// Complete readable declaration of one study instance.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case", tag = "family")]
pub enum FixtureDeclaration {
    /// Fixed-colour graph declaration.
    GraphColouring {
        /// Vertex count.
        order: usize,
        /// Complete undirected edge list.
        edges: Vec<(usize, usize)>,
        /// Available colours.
        colours: u8,
    },
    /// Declared n-queens model.
    DeclaredNQueens {
        /// Board side and queen count.
        side: u8,
        /// Complete domain for every queen.
        domains: Vec<Vec<u8>>,
        /// Complete binary constraint declarations.
        constraints: Vec<NQueensConstraintDeclaration>,
    },
    /// Finite clustered-rectangle model.
    ClusteredRectangles {
        /// Shared rectangle width and height.
        rectangle_size: (i32, i32),
        /// Required gap.
        gap: i32,
        /// Complete domain for every rectangle.
        domains: Vec<Vec<(i32, i32)>>,
        /// Complete hard-factor edge list.
        hard_pairs: Vec<(usize, usize)>,
    },
    /// Complete two-week employee-scheduling declaration.
    EmployeeScheduling {
        /// Planning horizon.
        days: u32,
        /// Staff declarations.
        employees: Vec<EmployeeDeclaration>,
        /// Minimum staff for early, late, and night shifts.
        coverage_minimums: [u32; 3],
        /// Maximum consecutive work days.
        max_consecutive_workdays: u32,
        /// Forbidden adjacent shift pairs.
        forbidden_successions: Vec<(ShiftDeclaration, ShiftDeclaration)>,
    },
}

/// Complete realized starting assignment, with its domain vocabulary explicit.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(
    deny_unknown_fields,
    rename_all = "snake_case",
    tag = "family",
    content = "values"
)]
pub enum InitialAssignment {
    /// One colour per graph vertex.
    GraphColours(Vec<u8>),
    /// One row per queen column.
    QueenRows(Vec<u8>),
    /// One position per rectangle.
    RectanglePositions(Vec<(i32, i32)>),
    /// One shift per employee/day slot.
    EmployeeShifts(Vec<ShiftDeclaration>),
}

/// Direct structural inputs shared by every arm in one matched cell.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FixtureInputs {
    /// Complete instance declaration.
    pub declaration: FixtureDeclaration,
    /// Complete realized initial assignment.
    pub initial_assignment: InitialAssignment,
}

/// One readable instance declaration in the frozen manifest.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FixtureDeclarationEntry {
    /// Protocol fixture identifier.
    pub fixture_id: String,
    /// Instance seed when generated.
    pub instance_seed: Option<u64>,
    /// Complete instance declaration.
    pub declaration: FixtureDeclaration,
}

/// One complete realized starting assignment in the frozen manifest.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct InitialAssignmentEntry {
    /// Protocol fixture identifier.
    pub fixture_id: String,
    /// Start seed when generated.
    pub start_seed: Option<u64>,
    /// Complete starting assignment.
    pub initial_assignment: InitialAssignment,
}

/// Normalized readable census of every instance declaration and complete start.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FixtureManifest {
    /// Fixed and seeded declarations, without repeating fixed models per start.
    pub declarations: Vec<FixtureDeclarationEntry>,
    /// Fixed and seeded starts, without repeating declarations.
    pub initial_assignments: Vec<InitialAssignmentEntry>,
}

impl FixtureManifest {
    /// Realizes every frozen instance and start without executing search.
    #[must_use]
    pub fn realize() -> Self {
        let mut declarations = Vec::with_capacity(54);
        let mut initial_assignments = Vec::with_capacity(102);
        let q5 = queen_five();
        let q5_inputs = q5.inputs();
        declarations.push(FixtureDeclarationEntry {
            fixture_id: "q5".to_owned(),
            instance_seed: None,
            declaration: q5_inputs.declaration,
        });
        initial_assignments.push(InitialAssignmentEntry {
            fixture_id: "q5".to_owned(),
            start_seed: None,
            initial_assignment: q5_inputs.initial_assignment,
        });
        for index in 0..50 {
            let sparse = sparse(index);
            let sparse_inputs = sparse.inputs();
            declarations.push(FixtureDeclarationEntry {
                fixture_id: "sparse-er-24".to_owned(),
                instance_seed: Some(10_000 + index),
                declaration: sparse_inputs.declaration,
            });
            if index == 0 {
                initial_assignments.push(InitialAssignmentEntry {
                    fixture_id: "sparse-er-24".to_owned(),
                    start_seed: None,
                    initial_assignment: sparse_inputs.initial_assignment,
                });
            }
            let queens = nqueens::cell(index);
            let queen_inputs = queens.inputs();
            if index == 0 {
                declarations.push(FixtureDeclarationEntry {
                    fixture_id: "declared-nqueens-16".to_owned(),
                    instance_seed: None,
                    declaration: queen_inputs.declaration,
                });
            }
            initial_assignments.push(InitialAssignmentEntry {
                fixture_id: "declared-nqueens-16".to_owned(),
                start_seed: Some(queens.start_seed),
                initial_assignment: queen_inputs.initial_assignment,
            });
            let schedule = scheduling::cell(index);
            let schedule_inputs = schedule.inputs();
            if index == 0 {
                declarations.push(FixtureDeclarationEntry {
                    fixture_id: "two-week".to_owned(),
                    instance_seed: None,
                    declaration: schedule_inputs.declaration,
                });
            }
            initial_assignments.push(InitialAssignmentEntry {
                fixture_id: "two-week".to_owned(),
                start_seed: Some(schedule.start_seed),
                initial_assignment: schedule_inputs.initial_assignment,
            });
        }
        let rectangles = ClusteredRectangles::study_fixture();
        let rectangle_inputs = rectangles.inputs();
        declarations.push(FixtureDeclarationEntry {
            fixture_id: "clustered-rectangles".to_owned(),
            instance_seed: None,
            declaration: rectangle_inputs.declaration,
        });
        initial_assignments.push(InitialAssignmentEntry {
            fixture_id: "clustered-rectangles".to_owned(),
            start_seed: None,
            initial_assignment: rectangle_inputs.initial_assignment,
        });
        Self {
            declarations,
            initial_assignments,
        }
    }

    /// Finds the exact realized declaration/start cell named by a row.
    #[must_use]
    pub fn find(
        &self,
        fixture_id: &str,
        instance_seed: Option<u64>,
        start_seed: Option<u64>,
    ) -> Option<FixtureInputs> {
        let declaration = self
            .declarations
            .iter()
            .find(|entry| entry.fixture_id == fixture_id && entry.instance_seed == instance_seed)
            .map(|entry| entry.declaration.clone())?;
        let initial_assignment = self
            .initial_assignments
            .iter()
            .find(|entry| entry.fixture_id == fixture_id && entry.start_seed == start_seed)
            .map(|entry| entry.initial_assignment.clone())?;
        Some(FixtureInputs {
            declaration,
            initial_assignment,
        })
    }
}

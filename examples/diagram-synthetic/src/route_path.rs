// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Full route-path candidate-selection proof fixture.
//!
//! This proves that generic candidate selection can choose whole precomputed
//! route paths, enforce path-pair conflicts, optimize path costs, and return
//! assignments that a domain applies before rescoring. Application-specific route
//! enumeration, metric attribution, and production apply semantics remain
//! downstream responsibilities.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use constraint_solver_core::{
    AssignmentCheckReport, CandidateConflict, CandidateCost, CandidateRef,
    CandidateSelectionAssignment, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem, CandidateSelectionReport, CpSolveBudget, EntityId, EvaluatedScore,
    FeatureKey, SmallCandidateSelectionBackend, check_candidate_selection_assignment,
};
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;

use crate::{Point, candidate_solve::report as solve_candidate};

const ROUTE_A: &str = "route:path-a";
const ROUTE_B: &str = "route:path-b";
const PATH_A_DIRECT: &str = "path:shared-spine";
const PATH_A_OUTSIDE: &str = "path:upper-detour";
const PATH_B_DIRECT: &str = "path:shared-spine";
const PATH_B_OUTSIDE: &str = "path:lower-detour";

/// Orthogonal segment between two synthetic diagram points.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OrthogonalSegment {
    /// Segment start.
    pub start: Point,
    /// Segment end.
    pub end: Point,
}

impl OrthogonalSegment {
    /// Creates an orthogonal segment.
    #[must_use]
    pub const fn new(start: Point, end: Point) -> Self {
        Self { start, end }
    }

    /// Returns the Manhattan length of the segment.
    #[must_use]
    pub fn length(&self) -> i64 {
        u64_to_i64(
            self.start
                .x
                .abs_diff(self.end.x)
                .saturating_add(self.start.y.abs_diff(self.end.y)),
        )
    }

    const fn is_vertical(&self) -> bool {
        self.start.x == self.end.x
    }

    const fn is_horizontal(&self) -> bool {
        self.start.y == self.end.y
    }

    fn shared_length(&self, other: &Self) -> i64 {
        if self.is_vertical() && other.is_vertical() && self.start.x == other.start.x {
            return overlap_length(self.start.y, self.end.y, other.start.y, other.end.y);
        }
        if self.is_horizontal() && other.is_horizontal() && self.start.y == other.start.y {
            return overlap_length(self.start.x, self.end.x, other.start.x, other.end.x);
        }
        0
    }
}

/// One full precomputed path candidate for a route item.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RoutePathCandidate {
    /// Candidate ID scoped to the route item.
    pub id: EntityId,
    /// Complete Manhattan/polyline path points.
    pub points: Vec<Point>,
    /// Extra synthetic pressure used to make the optimum deterministic.
    pub clearance_pressure: i64,
}

impl RoutePathCandidate {
    /// Creates a route path candidate.
    #[must_use]
    pub fn new(id: impl Into<EntityId>, points: Vec<Point>, clearance_pressure: i64) -> Self {
        Self {
            id: id.into(),
            points,
            clearance_pressure,
        }
    }

    /// Returns the orthogonal segments in the full path.
    #[must_use]
    pub fn segments(&self) -> Vec<OrthogonalSegment> {
        self.points
            .windows(2)
            .filter_map(|window| match window {
                [start, end] => Some(OrthogonalSegment::new(*start, *end)),
                _ => None,
            })
            .collect()
    }

    /// Returns the full Manhattan path length.
    #[must_use]
    pub fn length(&self) -> i64 {
        self.segments().iter().map(OrthogonalSegment::length).sum()
    }

    /// Returns the number of bends in the path.
    #[must_use]
    pub fn bend_count(&self) -> i64 {
        usize_to_i64(self.segments().len().saturating_sub(1))
    }

    fn path_cost(&self, shortest_length: i64) -> i64 {
        self.length()
            .saturating_sub(shortest_length)
            .saturating_add(self.clearance_pressure)
    }
}

/// Combined backend and applied-domain evidence for the route-path proof.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RoutePathProofReport {
    /// Small exhaustive backend report.
    pub small_backend: CandidateSelectionReport,
    /// Independent checker report for the small backend assignment before domain apply.
    pub small_assignment_check: Option<AssignmentCheckReport>,
    /// Pumpkin-backed candidate-selection report.
    pub pumpkin_backend: CandidateSelectionReport,
    /// Independent checker report for the Pumpkin backend assignment before domain apply.
    pub pumpkin_assignment_check: Option<AssignmentCheckReport>,
    /// Domain score after applying the small backend assignment.
    pub small_applied_score: EvaluatedScore,
    /// Domain score after applying the Pumpkin backend assignment.
    pub pumpkin_applied_score: EvaluatedScore,
}

/// Runs the full route-path candidate-selection proof fixture.
#[must_use]
pub fn route_path_proof_report() -> RoutePathProofReport {
    let fixture = route_path_fixture();
    let problem = fixture.candidate_selection_problem();
    let small_backend = solve_candidate(
        &SmallCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );
    let pumpkin_backend = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );
    let small_assignment_check = small_backend.assignment().map(|assignment| {
        check_candidate_selection_assignment(&problem, assignment, "route-path-small")
    });
    let pumpkin_assignment_check = pumpkin_backend.assignment().map(|assignment| {
        check_candidate_selection_assignment(&problem, assignment, "route-path-pumpkin")
    });

    let mut small_domain = RoutePathDomain::new(fixture.clone());
    if let Some(assignment) = small_backend.assignment().filter(|_| {
        small_assignment_check
            .as_ref()
            .is_some_and(|check| check.valid)
    }) {
        small_domain.apply_assignment(assignment);
    }
    let mut pumpkin_domain = RoutePathDomain::new(fixture);
    if let Some(assignment) = pumpkin_backend.assignment().filter(|_| {
        pumpkin_assignment_check
            .as_ref()
            .is_some_and(|check| check.valid)
    }) {
        pumpkin_domain.apply_assignment(assignment);
    }

    RoutePathProofReport {
        small_backend,
        small_assignment_check,
        pumpkin_backend,
        pumpkin_assignment_check,
        small_applied_score: small_domain.current_score(),
        pumpkin_applied_score: pumpkin_domain.current_score(),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RoutePathFixture {
    routes: Vec<RoutePathChoiceSet>,
}

impl RoutePathFixture {
    fn candidate_selection_problem(&self) -> CandidateSelectionProblem {
        let mut problem = CandidateSelectionProblem::new("diagram-full-route-path-candidates");
        for route in &self.routes {
            let candidates = route
                .candidates
                .iter()
                .map(|candidate| CandidateSelectionCandidate::new(candidate.id.clone()))
                .collect();
            problem = problem.with_item(CandidateSelectionItem::new(route.id.clone(), candidates));
        }

        problem = self.with_path_conflicts(problem);

        let shortest_lengths = self.shortest_lengths();
        for route in &self.routes {
            let shortest_length = shortest_lengths.get(&route.id).copied().unwrap_or_default();
            for candidate in &route.candidates {
                let candidate_ref = CandidateRef::new(route.id.clone(), candidate.id.clone());
                problem = problem.with_cost(CandidateCost::new(
                    candidate_ref,
                    FeatureKey::new(format!(
                        "feature:route-path-cost:{}:{}",
                        route.id, candidate.id
                    )),
                    1,
                    candidate.path_cost(shortest_length),
                    format!("route path cost for {} {}", route.id, candidate.id),
                ));
            }
        }
        problem
    }

    fn with_path_conflicts(
        &self,
        mut problem: CandidateSelectionProblem,
    ) -> CandidateSelectionProblem {
        for (left_route_index, left_route) in self.routes.iter().enumerate() {
            for right_route in self.routes.iter().skip(left_route_index + 1) {
                problem = append_route_pair_conflicts(problem, left_route, right_route);
            }
        }
        problem
    }

    fn shortest_lengths(&self) -> BTreeMap<EntityId, i64> {
        self.routes
            .iter()
            .map(|route| {
                let shortest = route
                    .candidates
                    .iter()
                    .map(RoutePathCandidate::length)
                    .min()
                    .unwrap_or_default();
                (route.id.clone(), shortest)
            })
            .collect()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RoutePathChoiceSet {
    id: EntityId,
    candidates: Vec<RoutePathCandidate>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RoutePathDomain {
    fixture: RoutePathFixture,
    selected: BTreeMap<EntityId, RoutePathCandidate>,
}

impl RoutePathDomain {
    const fn new(fixture: RoutePathFixture) -> Self {
        Self {
            fixture,
            selected: BTreeMap::new(),
        }
    }

    fn apply_assignment(&mut self, assignment: &CandidateSelectionAssignment) {
        self.selected.clear();
        for route in &self.fixture.routes {
            let Some(candidate_id) = assignment.get(&route.id) else {
                continue;
            };
            if let Some(candidate) = route
                .candidates
                .iter()
                .find(|candidate| &candidate.id == candidate_id)
            {
                self.selected.insert(route.id.clone(), candidate.clone());
            }
        }
    }

    fn current_score(&self) -> EvaluatedScore {
        let selected_paths = self.selected.values().collect::<Vec<_>>();
        let hard_conflicts = shared_segment_pairs(&selected_paths);
        let shortest_lengths = self.fixture.shortest_lengths();
        let soft: i64 = self.selected.iter().fold(0, |total, (route_id, path)| {
            total.saturating_add(
                path.path_cost(shortest_lengths.get(route_id).copied().unwrap_or_default()),
            )
        });
        crate::diagram_score("route-path", usize_to_i64(hard_conflicts.len()), soft)
    }
}

fn append_route_pair_conflicts(
    mut problem: CandidateSelectionProblem,
    left_route: &RoutePathChoiceSet,
    right_route: &RoutePathChoiceSet,
) -> CandidateSelectionProblem {
    for left_candidate in &left_route.candidates {
        for right_candidate in &right_route.candidates {
            if !paths_share_segment(left_candidate, right_candidate) {
                continue;
            }
            problem = problem.with_conflict(CandidateConflict::new(
                CandidateRef::new(left_route.id.clone(), left_candidate.id.clone()),
                CandidateRef::new(right_route.id.clone(), right_candidate.id.clone()),
            ));
        }
    }
    problem
}

fn route_path_fixture() -> RoutePathFixture {
    RoutePathFixture {
        routes: vec![
            RoutePathChoiceSet {
                id: EntityId::from(ROUTE_A),
                candidates: vec![
                    RoutePathCandidate::new(
                        PATH_A_DIRECT,
                        vec![point(0, 0), point(5, 0), point(5, 10), point(10, 10)],
                        0,
                    ),
                    RoutePathCandidate::new(
                        PATH_A_OUTSIDE,
                        vec![point(0, 0), point(0, -4), point(10, -4), point(10, 10)],
                        2,
                    ),
                ],
            },
            RoutePathChoiceSet {
                id: EntityId::from(ROUTE_B),
                candidates: vec![
                    RoutePathCandidate::new(
                        PATH_B_DIRECT,
                        vec![point(0, 10), point(5, 10), point(5, 0), point(10, 0)],
                        0,
                    ),
                    RoutePathCandidate::new(
                        PATH_B_OUTSIDE,
                        vec![point(0, 10), point(0, 14), point(10, 14), point(10, 0)],
                        1,
                    ),
                ],
            },
        ],
    }
}

const fn point(x: i64, y: i64) -> Point {
    Point { x, y }
}

fn paths_share_segment(left: &RoutePathCandidate, right: &RoutePathCandidate) -> bool {
    let left_segments = left.segments();
    let right_segments = right.segments();
    left_segments.iter().any(|left_segment| {
        right_segments
            .iter()
            .any(|right_segment| left_segment.shared_length(right_segment) > 0)
    })
}

fn shared_segment_pairs(paths: &[&RoutePathCandidate]) -> BTreeSet<(usize, usize)> {
    let mut pairs = BTreeSet::new();
    for (left_index, left) in paths.iter().enumerate() {
        for (right_index, right) in paths.iter().enumerate().skip(left_index + 1) {
            if paths_share_segment(left, right) {
                pairs.insert((left_index, right_index));
            }
        }
    }
    pairs
}

fn overlap_length(left_start: i64, left_end: i64, right_start: i64, right_end: i64) -> i64 {
    let start = left_start.min(left_end).max(right_start.min(right_end));
    let end = left_start.max(left_end).min(right_start.max(right_end));
    end.saturating_sub(start)
}

fn u64_to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn usize_to_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

#[cfg(test)]
#[path = "route_path_tests.rs"]
mod tests;

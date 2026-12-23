// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Lane-shaped API proof fixture.

use serde::{Deserialize, Serialize};

use constraint_solver_core::{
    AssignmentCheckReport, CandidateConflict, CandidateCost, CandidateRef,
    CandidateSelectionAssignment, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem, CandidateSelectionReport, ConstraintBackend as _, ConstraintProblem,
    CpAssignment, CpConstraint, CpModel, CpObjectiveTerm, CpSolveBudget, CpSolveReport, CpVariable,
    EntityId, EvaluatedScore, FeatureKey, LnsReport, MoveKey, RegionKey, ReversibleProblem,
    SearchBudget, SearchOptions, SearchReport, SmallCandidateSelectionBackend,
    SmallFiniteDomainBackend, ViolationKey, ViolationSummary, check_candidate_selection_assignment,
    check_cp_assignment, run_search,
};

use crate::{CpRepairProofReport, LayoutChoiceProofReport};
use crate::{Point, candidate_solve::report as solve_candidate};

const TARGET_LANES: [i64; 3] = [-1, 0, 1];

/// A rectangular diagram node.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NodeBox {
    /// Stable node ID.
    pub id: EntityId,
    /// Top-left point.
    pub origin: Point,
    /// Width in synthetic units.
    pub width: i64,
    /// Height in synthetic units.
    pub height: i64,
}

/// A routed connector between two node boxes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Route {
    /// Stable route ID.
    pub id: EntityId,
    /// Source node ID.
    pub from: EntityId,
    /// Target node ID.
    pub to: EntityId,
    /// Synthetic lane used between source and target.
    pub lane: i64,
}

/// Diagram data used by the proof fixture.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DiagramFixture {
    /// Nodes participating in the route proof.
    pub nodes: Vec<NodeBox>,
    /// Routes whose lanes can be changed by search.
    pub routes: Vec<Route>,
}

/// Combined proof evidence for the diagram-shaped fixture.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DiagramProofReport {
    /// Reversible local-search report.
    pub local_search: SearchReport,
    /// Backend-neutral bounded exact solve report.
    pub exact_solve: CpSolveReport,
    /// Independent checker report for the exact assignment before domain apply.
    pub exact_assignment_check: Option<AssignmentCheckReport>,
    /// Score after applying the exact assignment to the diagram domain.
    pub exact_applied_score: EvaluatedScore,
    /// Backend-neutral candidate-selection solve report.
    pub candidate_selection: CandidateSelectionReport,
    /// Independent checker report for the candidate-selection assignment before domain apply.
    pub candidate_selection_assignment_check: Option<AssignmentCheckReport>,
    /// Score after applying the candidate-selection assignment to the diagram domain.
    pub candidate_selection_applied_score: EvaluatedScore,
    /// Large-neighborhood search proof report.
    pub large_neighborhood_search: LnsReport,
    /// Expanded label, port, and clearance candidate-choice proof report.
    pub layout_choices: LayoutChoiceProofReport,
    /// CP-backed LNS repair proof report.
    pub cp_repair: CpRepairProofReport,
}

/// Returns the canonical diagram-shaped synthetic fixture.
#[must_use]
pub fn diagram_fixture() -> DiagramFixture {
    DiagramFixture {
        nodes: vec![
            NodeBox {
                id: EntityId::from("box:source-a"),
                origin: Point { x: 0, y: 0 },
                width: 10,
                height: 4,
            },
            NodeBox {
                id: EntityId::from("box:source-b"),
                origin: Point { x: 0, y: 10 },
                width: 10,
                height: 4,
            },
            NodeBox {
                id: EntityId::from("box:sink-a"),
                origin: Point { x: 40, y: 0 },
                width: 10,
                height: 4,
            },
            NodeBox {
                id: EntityId::from("box:sink-b"),
                origin: Point { x: 40, y: 10 },
                width: 10,
                height: 4,
            },
        ],
        routes: vec![
            Route {
                id: EntityId::from("route:e1"),
                from: EntityId::from("box:source-a"),
                to: EntityId::from("box:sink-a"),
                lane: 0,
            },
            Route {
                id: EntityId::from("route:e2"),
                from: EntityId::from("box:source-a"),
                to: EntityId::from("box:sink-b"),
                lane: 0,
            },
            Route {
                id: EntityId::from("route:e3"),
                from: EntityId::from("box:source-b"),
                to: EntityId::from("box:sink-a"),
                lane: 0,
            },
        ],
    }
}

/// Runs the canonical diagram-shaped local-search proof fixture.
#[must_use]
pub fn proof_report() -> SearchReport {
    let mut problem = DiagramRoutingProblem::new(diagram_fixture());
    run_search(
        &mut problem,
        SearchBudget::iterations(41, 8).with_target_score(crate::diagram_score("lane", 0, 0)),
        SearchOptions::default(),
    )
    .expect("diagram lane proof search should be valid")
}

/// Runs both local-search and bounded exact proof paths for the diagram fixture.
pub fn diagram_proof_report() -> Result<DiagramProofReport, Box<constraint_solver_core::LnsRunError>>
{
    let local_search = proof_report();
    let mut problem = DiagramRoutingProblem::new(diagram_fixture());
    let backend = SmallFiniteDomainBackend;
    let exact_model = problem.cp_model();
    let exact_solve = backend.solve(&exact_model, CpSolveBudget::assignment_limit(64));
    let exact_assignment_check = exact_solve
        .assignment()
        .map(|assignment| check_cp_assignment(&exact_model, assignment, "diagram-example-exact"));
    if let Some(assignment) = exact_solve.assignment().filter(|_| {
        exact_assignment_check
            .as_ref()
            .is_some_and(|check| check.valid)
    }) {
        problem.apply_assignment(assignment);
    }
    let exact_applied_score = problem.current_score();
    let mut candidate_problem = DiagramRoutingProblem::new(diagram_fixture());
    let candidate_backend = SmallCandidateSelectionBackend;
    let candidate_selection_problem = candidate_problem.candidate_selection_problem();
    let candidate_selection = solve_candidate(
        &candidate_backend,
        &candidate_selection_problem,
        CpSolveBudget::assignment_limit(64),
    );
    let candidate_selection_assignment_check = candidate_selection.assignment().map(|assignment| {
        check_candidate_selection_assignment(
            &candidate_selection_problem,
            assignment,
            "diagram-example-candidate",
        )
    });
    if let Some(assignment) = candidate_selection.assignment().filter(|_| {
        candidate_selection_assignment_check
            .as_ref()
            .is_some_and(|check| check.valid)
    }) {
        candidate_problem.apply_candidate_assignment(assignment);
    }
    let candidate_selection_applied_score = candidate_problem.current_score();
    Ok(DiagramProofReport {
        local_search,
        exact_solve,
        exact_assignment_check,
        exact_applied_score,
        candidate_selection,
        candidate_selection_assignment_check,
        candidate_selection_applied_score,
        large_neighborhood_search: crate::lns_proof_report()?,
        layout_choices: crate::layout_choice_proof_report(),
        cp_repair: crate::cp_repair_proof_report()?,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DiagramRoutingProblem {
    fixture: DiagramFixture,
}

impl DiagramRoutingProblem {
    const fn new(fixture: DiagramFixture) -> Self {
        Self { fixture }
    }

    fn candidate_selection_problem(&self) -> CandidateSelectionProblem {
        let mut problem = CandidateSelectionProblem::new("diagram-small-port-lane-candidates");
        for route in &self.fixture.routes {
            let candidates = TARGET_LANES
                .into_iter()
                .map(|lane| CandidateSelectionCandidate::new(candidate_lane(lane)))
                .collect();
            problem = problem.with_item(CandidateSelectionItem::new(route.id.clone(), candidates));
        }

        for (left_index, left_route) in self.fixture.routes.iter().enumerate() {
            for right_route in self.fixture.routes.iter().skip(left_index + 1) {
                for lane in TARGET_LANES {
                    problem = problem.with_conflict(CandidateConflict::new(
                        CandidateRef::new(left_route.id.clone(), candidate_lane(lane)),
                        CandidateRef::new(right_route.id.clone(), candidate_lane(lane)),
                    ));
                }
            }
        }

        for (route_index, route) in self.fixture.routes.iter().enumerate() {
            for lane in TARGET_LANES {
                problem = problem.with_cost(CandidateCost::new(
                    CandidateRef::new(route.id.clone(), candidate_lane(lane)),
                    FeatureKey::new(format!(
                        "feature:candidate-lane-preference:{route_index}:{lane}"
                    )),
                    1,
                    lane_distance(lane, TARGET_LANES[route_index]),
                    format!("candidate lane distance for route {route_index}"),
                ));
            }
        }
        problem
    }

    fn apply_candidate_assignment(&mut self, assignment: &CandidateSelectionAssignment) {
        for route in &mut self.fixture.routes {
            if let Some(lane) = assignment.get(&route.id).and_then(candidate_lane_value) {
                route.lane = lane;
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RouteMove {
    route_index: usize,
    next_lane: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RouteUndo {
    route_index: usize,
    previous_lane: i64,
}

impl ReversibleProblem for DiagramRoutingProblem {
    type Move = RouteMove;
    type Undo = RouteUndo;

    fn fixture_name(&self) -> &str {
        "diagram-small-port-lane-exact"
    }

    fn current_score(&self) -> EvaluatedScore {
        let shared_lanes = shared_lane_pairs(&self.fixture.routes);
        let lane_deviation = lane_deviation(&self.fixture.routes);
        crate::diagram_score("lane", usize_to_i64(shared_lanes.len()), lane_deviation)
    }

    fn propose_moves(&self, _iteration: u64, _seed: u64) -> Vec<Self::Move> {
        let Some((route_index, route)) = self
            .fixture
            .routes
            .iter()
            .enumerate()
            .find(|(route_index, route)| route.lane != TARGET_LANES[*route_index])
        else {
            return Vec::new();
        };

        vec![
            RouteMove {
                route_index,
                next_lane: route.lane,
            },
            RouteMove {
                route_index,
                next_lane: TARGET_LANES[route_index],
            },
        ]
    }

    fn move_key(&self, candidate: &Self::Move) -> MoveKey {
        MoveKey::new(format!(
            "route-lane:{}:{}",
            candidate.route_index, candidate.next_lane
        ))
    }

    fn apply(&mut self, candidate: &Self::Move) -> Self::Undo {
        let previous_lane = self.fixture.routes[candidate.route_index].lane;
        self.fixture.routes[candidate.route_index].lane = candidate.next_lane;
        RouteUndo {
            route_index: candidate.route_index,
            previous_lane,
        }
    }

    fn undo(&mut self, undo: Self::Undo) {
        self.fixture.routes[undo.route_index].lane = undo.previous_lane;
    }

    fn dirty_regions(&self, candidate: &Self::Move) -> Vec<RegionKey> {
        let route = &self.fixture.routes[candidate.route_index];
        vec![RegionKey::new(format!("route:{}", route.id))]
    }

    fn top_violations(&self, limit: usize) -> Vec<ViolationSummary> {
        let mut violations = shared_lane_pairs(&self.fixture.routes)
            .into_iter()
            .map(|(left, right)| {
                ViolationSummary::new(
                    ViolationKey::new(format!("violation:route-lane-collision:{left}:{right}")),
                    1,
                    format!("routes {left} and {right} share the same lane"),
                )
            })
            .collect::<Vec<_>>();
        violations.truncate(limit);
        violations
    }
}

impl ConstraintProblem for DiagramRoutingProblem {
    fn cp_model(&self) -> CpModel {
        self.fixture.routes.iter().enumerate().fold(
            CpModel::new("diagram-small-port-lane-exact").with_constraint(
                CpConstraint::AllDifferent {
                    variables: self
                        .fixture
                        .routes
                        .iter()
                        .map(|route| route_variable(&route.id))
                        .collect(),
                },
            ),
            |model, (route_index, route)| {
                let variable = route_variable(&route.id);
                model
                    .with_variable(CpVariable::new(variable.clone(), vec![-1, 0, 1]))
                    .with_objective_term(CpObjectiveTerm::MinimizeAbs {
                        variable,
                        target: TARGET_LANES[route_index],
                        weight: 1,
                        feature: FeatureKey::new(format!("feature:lane-preference:{route_index}")),
                    })
            },
        )
    }

    fn apply_assignment(&mut self, assignment: &CpAssignment) {
        for route in &mut self.fixture.routes {
            if let Some(lane) = assignment.get(&route_variable(&route.id)) {
                route.lane = lane;
            }
        }
    }
}

fn route_variable(route_id: &EntityId) -> EntityId {
    EntityId::new(format!("var:{}:lane", route_id.as_str()))
}

fn candidate_lane(lane: i64) -> EntityId {
    EntityId::new(format!("lane:{lane}"))
}

fn candidate_lane_value(candidate_id: &EntityId) -> Option<i64> {
    candidate_id
        .as_str()
        .strip_prefix("lane:")
        .and_then(|lane| lane.parse::<i64>().ok())
}

fn shared_lane_pairs(routes: &[Route]) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    for (left_index, left_route) in routes.iter().enumerate() {
        for (right_index, right_route) in routes.iter().enumerate().skip(left_index + 1) {
            if left_route.lane == right_route.lane {
                pairs.push((left_index, right_index));
            }
        }
    }
    pairs
}

fn lane_deviation(routes: &[Route]) -> i64 {
    routes
        .iter()
        .zip(TARGET_LANES)
        .map(|(route, target_lane)| lane_distance(route.lane, target_lane))
        .sum()
}

fn lane_distance(left: i64, right: i64) -> i64 {
    i64::try_from(left.abs_diff(right)).unwrap_or(i64::MAX)
}

fn usize_to_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

#[cfg(test)]
#[path = "lane_tests.rs"]
mod tests;

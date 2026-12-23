// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![expect(
    clippy::panic,
    reason = "shared integration-test support exposes tiny domain fixtures"
)]

#[path = "normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use constraint_solver_core::{
    CpAssignment, CpConstraint, CpModel, CpObjectiveTerm, CpVariable, EntityId, EvaluatedScore,
    FeatureKey, LnsProblem, MoveKey, Neighborhood, NeighborhoodSelector, RegionKey,
    RepairAssignment, RepairBatch, RepairBatchBackend, RepairCandidate, RepairCandidates,
    RepairCapabilities, RepairEvidence, RepairSource, RepairSubproblem, ReversibleProblem,
    ViolationKey, ViolationSummary,
};

#[path = "lns_ablation/candidate_repair.rs"]
mod candidate_repair;
pub use candidate_repair::{LabelCandidateRepairProblem, LabelRepairSelector};

const ROUTE_A: &str = "route:ablation-a";
const ROUTE_B: &str = "route:ablation-b";
const ROUTE_C: &str = "route:ablation-c";

#[derive(Clone, Debug, Eq, PartialEq)]
/// Tiny lane-placement fixture used by LNS ablation tests.
pub struct LaneAblationProblem {
    routes: Vec<LaneRoute>,
}

impl LaneAblationProblem {
    /// Creates the deterministic conflicted lane fixture.
    pub fn seeded() -> Self {
        Self {
            routes: vec![
                LaneRoute::new(ROUTE_A, 0, 0),
                LaneRoute::new(ROUTE_B, 0, 1),
                LaneRoute::new(ROUTE_C, 2, 2),
            ],
        }
    }

    /// Returns whether the current lane assignment is feasible by domain score.
    pub fn is_checked_valid(&self) -> bool {
        shared_lane_pairs(&self.routes).is_empty()
    }

    fn route_mut(&mut self, id: &EntityId) -> Option<&mut LaneRoute> {
        self.routes.iter_mut().find(|route| route.id == *id)
    }
}

impl ReversibleProblem for LaneAblationProblem {
    type Move = LaneMove;
    type Undo = LaneUndo;

    fn fixture_name(&self) -> &str {
        "diagram-ablation-shared-lane"
    }

    fn current_score(&self) -> EvaluatedScore {
        lane_score(&self.routes)
    }

    fn propose_moves(&self, _iteration: u64, _seed: u64) -> Vec<Self::Move> {
        let Some(route) = self
            .routes
            .iter()
            .find(|route| route.lane != route.preferred_lane)
        else {
            return Vec::new();
        };
        vec![
            LaneMove::new(route.id.clone(), route.lane),
            LaneMove::new(route.id.clone(), route.preferred_lane),
        ]
    }

    fn move_key(&self, candidate: &Self::Move) -> MoveKey {
        MoveKey::new(format!(
            "lane:{}:{}",
            candidate.route.as_str(),
            candidate.lane
        ))
    }

    fn apply(&mut self, candidate: &Self::Move) -> Self::Undo {
        let Some(route) = self.route_mut(&candidate.route) else {
            panic!("test move should reference a known route");
        };
        let previous_lane = route.lane;
        route.lane = candidate.lane;
        LaneUndo {
            route: candidate.route.clone(),
            previous_lane,
        }
    }

    fn undo(&mut self, undo: Self::Undo) {
        let Some(route) = self.route_mut(&undo.route) else {
            panic!("test undo should reference a known route");
        };
        route.lane = undo.previous_lane;
    }

    fn dirty_regions(&self, _candidate: &Self::Move) -> Vec<RegionKey> {
        vec![RegionKey::from("region:diagram-ablation-lanes")]
    }

    fn top_violations(&self, limit: usize) -> Vec<ViolationSummary> {
        lane_violations(&self.routes, limit)
    }
}

impl constraint_solver_core::ConstraintProblem for LaneAblationProblem {
    fn cp_model(&self) -> CpModel {
        route_targets().iter().fold(
            CpModel::new("diagram-ablation-shared-lane-exact").with_constraint(
                CpConstraint::AllDifferent {
                    variables: route_ids(),
                },
            ),
            |model, (route, target)| {
                model
                    .with_variable(CpVariable::new(EntityId::from(*route), vec![0, 1, 2]))
                    .with_objective_term(CpObjectiveTerm::MinimizeAbs {
                        variable: EntityId::from(*route),
                        target: *target,
                        weight: 1,
                        feature: FeatureKey::new(format!("lane-target:{route}")),
                    })
            },
        )
    }

    fn apply_assignment(&mut self, assignment: &CpAssignment) {
        for route in &mut self.routes {
            if let Some(lane) = assignment.get(&route.id) {
                route.lane = lane;
            }
        }
    }
}

impl LnsProblem for LaneAblationProblem {
    type RepairUndo = CpAssignment;
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        ReversibleProblem::fixture_name(self)
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        ReversibleProblem::current_score(self)
    }

    fn apply_repair_assignment(
        &mut self,
        context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        let assignment = context.assignment;
        let mut undo = CpAssignment::default();
        let RepairAssignment::FiniteDomain(repair_assignment) = assignment else {
            return undo;
        };
        for route in &mut self.routes {
            if let Some(lane) = repair_assignment.get(&route.id) {
                undo.insert(route.id.clone(), route.lane);
                route.lane = lane;
            }
        }
        undo
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        constraint_solver_core::ConstraintProblem::apply_assignment(self, &undo);
    }

    fn top_violations(&self, limit: usize) -> Vec<ViolationSummary> {
        lane_violations(&self.routes, limit)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct LaneRoute {
    id: EntityId,
    lane: i64,
    preferred_lane: i64,
}

impl LaneRoute {
    fn new(id: &'static str, lane: i64, preferred_lane: i64) -> Self {
        Self {
            id: EntityId::from(id),
            lane,
            preferred_lane,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// Candidate local-search lane move for the ablation fixture.
pub struct LaneMove {
    route: EntityId,
    lane: i64,
}

impl LaneMove {
    #[expect(
        clippy::missing_const_for_fn,
        reason = "EntityId is an owned public ID; const construction is not useful here"
    )]
    fn new(route: EntityId, lane: i64) -> Self {
        Self { route, lane }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// Undo record for a lane move.
pub struct LaneUndo {
    route: EntityId,
    previous_lane: i64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
/// Selector that repairs one conflicted lane neighborhood.
pub struct SingleLaneSelector {
    emitted: bool,
}

impl NeighborhoodSelector<LaneAblationProblem> for SingleLaneSelector {
    fn selector_id(&self) -> &str {
        "selector:single-lane"
    }

    fn select(
        &mut self,
        _problem: &LaneAblationProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        if self.emitted {
            return None;
        }
        self.emitted = true;
        Some(lane_neighborhood(
            "diagram-ablation-single-lane",
            vec![ROUTE_B],
        ))
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
/// Selector that repairs all lane entities in one neighborhood.
pub struct AllLaneSelector {
    emitted: bool,
}

impl NeighborhoodSelector<LaneAblationProblem> for AllLaneSelector {
    fn selector_id(&self) -> &str {
        "selector:all-lanes"
    }

    fn select(
        &mut self,
        _problem: &LaneAblationProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        if self.emitted {
            return None;
        }
        self.emitted = true;
        Some(lane_neighborhood(
            "diagram-ablation-all-lanes",
            vec![ROUTE_A, ROUTE_B, ROUTE_C],
        ))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// Selector that releases a fixed number of lane entities.
pub struct FixedDestroySelector {
    free_entity_count: usize,
    emitted: bool,
}

impl FixedDestroySelector {
    /// Creates a fixed-destroy selector for the supplied free-entity count.
    pub const fn new(free_entity_count: usize) -> Self {
        Self {
            free_entity_count,
            emitted: false,
        }
    }
}

impl NeighborhoodSelector<LaneAblationProblem> for FixedDestroySelector {
    fn selector_id(&self) -> &str {
        "selector:fixed-destroy-size"
    }

    fn select(
        &mut self,
        _problem: &LaneAblationProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        if self.emitted {
            return None;
        }
        self.emitted = true;
        let routes = [ROUTE_A, ROUTE_B, ROUTE_C]
            .into_iter()
            .take(self.free_entity_count)
            .collect();
        Some(lane_neighborhood("diagram-ablation-fixed-destroy", routes))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// Scripted repair backend that proposes preferred target lanes.
pub struct LaneRepairBackend;

impl RepairBatchBackend for LaneRepairBackend {
    fn batch_backend_name(&self) -> &'static str {
        "diagram-ablation-scripted-cp-repair"
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        RepairCapabilities {
            finite_domain_variables: true,
            hard_constraints: true,
            weighted_objective: true,
            evidence: true,
            deterministic_limits: true,
            ..RepairCapabilities::default()
        }
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        let mut assignment = CpAssignment::default();
        for route in &subproblem.free_entities {
            if let Some(target_lane) = target_lane(route) {
                assignment.insert(route.clone(), target_lane);
            }
        }
        let candidate = RepairCandidate::new(
            "candidate:scripted-lane-targets",
            RepairSource::new("source:scripted-lane-targets"),
            RepairAssignment::FiniteDomain(assignment),
        )
        .with_score_estimate(Some(lane_score_values(9, 99).score))
        .with_evidence(vec![RepairEvidence::domain_label(
            "fixture:diagram-ablation-shared-lane",
        )]);
        RepairBatch::repaired(subproblem, RepairCandidates::one(candidate))
    }
}

fn lane_neighborhood(name: &'static str, free: Vec<&'static str>) -> Neighborhood {
    let free_entities = free.iter().map(|route| EntityId::from(*route)).collect();
    let frozen_entities = [ROUTE_A, ROUTE_B, ROUTE_C]
        .into_iter()
        .filter(|route| !free.contains(route))
        .map(EntityId::from)
        .collect();
    Neighborhood::new(name, free_entities)
        .with_frozen_entities(frozen_entities)
        .with_dirty_regions(vec![RegionKey::from("region:diagram-ablation-lanes")])
        .with_source_label("diagram-route-lane-options")
        .with_reason("shared route-lane conflict")
}

fn lane_score(routes: &[LaneRoute]) -> EvaluatedScore {
    lane_score_values(
        usize_to_i64(shared_lane_pairs(routes).len()),
        routes
            .iter()
            .map(|route| route.lane.abs_diff(route.preferred_lane))
            .map(|distance| i64::try_from(distance).unwrap_or(i64::MAX))
            .sum(),
    )
}

fn lane_score_values(violations: i64, objective: i64) -> EvaluatedScore {
    normalized_score(violations, objective)
}

fn shared_lane_pairs(routes: &[LaneRoute]) -> Vec<(usize, usize)> {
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

fn lane_violations(routes: &[LaneRoute], limit: usize) -> Vec<ViolationSummary> {
    shared_lane_pairs(routes)
        .into_iter()
        .take(limit)
        .map(|(left, right)| {
            ViolationSummary::new(
                ViolationKey::new(format!("lane-collision:{left}:{right}")),
                1,
                format!("routes {left} and {right} share a lane"),
            )
        })
        .collect()
}

fn target_lane(route: &EntityId) -> Option<i64> {
    route_targets()
        .into_iter()
        .find_map(|(candidate, target)| (route.as_str() == candidate).then_some(target))
}

fn route_ids() -> Vec<EntityId> {
    route_targets()
        .into_iter()
        .map(|(route, _target)| EntityId::from(route))
        .collect()
}

const fn route_targets() -> [(&'static str, i64); 3] {
    [(ROUTE_A, 0), (ROUTE_B, 1), (ROUTE_C, 2)]
}

fn usize_to_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

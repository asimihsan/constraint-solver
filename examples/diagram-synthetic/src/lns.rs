// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Large-neighborhood search proof fixture.

use constraint_solver_core::{
    BackendSlot, CpAssignment, EntityId, EvaluatedScore, LnsOptions, LnsProblem, LnsReport,
    LnsRunError, Neighborhood, NeighborhoodSelector, RegionKey, RepairEvidence, ViolationKey,
    ViolationSummary,
    repair::{
        RepairAssignment, RepairBackend, RepairBatch, RepairBatchBackend, RepairCapabilities,
        RepairResult, RepairSubproblem,
    },
    run_lns,
};

const ROUTE_A: &str = "route:lns-a";
const ROUTE_B: &str = "route:lns-b";
const ROUTE_C: &str = "route:lns-c";

/// Runs the deterministic diagram LNS proof fixture.
pub fn lns_proof_report() -> Result<LnsReport, Box<LnsRunError>> {
    let mut problem = DiagramLnsProblem::seeded();
    let mut selector = SharedLaneSelector;
    let backend = DiagramLnsRepairBackend;
    run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(37, 1).with_violation_limit(3),
    )
    .map_err(Box::new)
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DiagramLnsProblem {
    routes: Vec<LnsRoute>,
}

impl DiagramLnsProblem {
    fn seeded() -> Self {
        Self {
            routes: vec![
                LnsRoute::new(ROUTE_A, 0, 0),
                LnsRoute::new(ROUTE_B, 0, 1),
                LnsRoute::new(ROUTE_C, 2, 2),
            ],
        }
    }

    fn shared_lane_pairs(&self) -> Vec<(usize, usize)> {
        let mut pairs = Vec::new();
        for (left_index, left_route) in self.routes.iter().enumerate() {
            for (right_index, right_route) in self.routes.iter().enumerate().skip(left_index + 1) {
                if left_route.lane == right_route.lane {
                    pairs.push((left_index, right_index));
                }
            }
        }
        pairs
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct LnsRoute {
    id: EntityId,
    lane: i64,
    preferred_lane: i64,
}

impl LnsRoute {
    fn new(id: impl Into<EntityId>, lane: i64, preferred_lane: i64) -> Self {
        Self {
            id: id.into(),
            lane,
            preferred_lane,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DiagramLnsUndo {
    previous_lanes: Vec<(usize, i64)>,
}

impl LnsProblem for DiagramLnsProblem {
    type RepairUndo = DiagramLnsUndo;
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "diagram-lns-shared-lane"
    }

    fn current_score(&self) -> EvaluatedScore {
        crate::diagram_score(
            "lns-lane-repair",
            usize_to_i64(self.shared_lane_pairs().len()),
            self.routes
                .iter()
                .map(|route| lane_distance(route.lane, route.preferred_lane))
                .sum(),
        )
    }

    fn apply_repair_assignment(
        &mut self,
        context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        let assignment = context.assignment;
        let mut previous_lanes = Vec::new();
        let RepairAssignment::FiniteDomain(repair_assignment) = assignment else {
            return DiagramLnsUndo { previous_lanes };
        };
        for (route_index, route) in self.routes.iter_mut().enumerate() {
            let Some(lane) = repair_assignment.get(&route.id) else {
                continue;
            };
            previous_lanes.push((route_index, route.lane));
            route.lane = lane;
        }
        DiagramLnsUndo { previous_lanes }
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        for (route_index, lane) in undo.previous_lanes {
            self.routes[route_index].lane = lane;
        }
    }

    fn top_violations(&self, limit: usize) -> Vec<ViolationSummary> {
        self.shared_lane_pairs()
            .into_iter()
            .take(limit)
            .map(|(left, right)| {
                ViolationSummary::new(
                    ViolationKey::new(format!("violation:lns-shared-lane:{left}:{right}")),
                    1,
                    format!("LNS routes {left} and {right} share a lane"),
                )
            })
            .collect::<Vec<_>>()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct SharedLaneSelector;

impl NeighborhoodSelector<DiagramLnsProblem> for SharedLaneSelector {
    fn select(
        &mut self,
        problem: &DiagramLnsProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        let (_left_index, right_index) = problem.shared_lane_pairs().into_iter().next()?;
        let free_route = problem.routes[right_index].id.clone();
        let frozen_routes = problem
            .routes
            .iter()
            .enumerate()
            .filter_map(|(index, route)| {
                if index == right_index {
                    None
                } else {
                    Some(route.id.clone())
                }
            })
            .collect();

        Some(
            Neighborhood::new("diagram-shared-lane-conflict", vec![free_route])
                .with_frozen_entities(frozen_routes)
                .with_dirty_regions(vec![RegionKey::from("region:diagram-lanes")])
                .with_reason("first shared-lane conflict by route order"),
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DiagramLnsRepairBackend;

impl RepairBackend for DiagramLnsRepairBackend {
    fn backend_name(&self) -> &'static str {
        "diagram-lns-scripted-repair"
    }

    fn backend_slot(&self) -> BackendSlot {
        BackendSlot::new(6)
    }

    fn capabilities(&self) -> RepairCapabilities {
        RepairCapabilities {
            finite_domain_variables: true,
            hard_constraints: true,
            weighted_objective: true,
            evidence: true,
            deterministic_limits: true,
            ..RepairCapabilities::default()
        }
    }

    fn repair(&self, subproblem: &RepairSubproblem) -> RepairResult {
        if !subproblem
            .free_entities
            .iter()
            .any(|entity| entity.as_str() == ROUTE_B)
        {
            return RepairResult::Unsupported {
                reason: "scripted LNS repair only handles route:lns-b".to_owned(),
            };
        }

        let mut assignment = CpAssignment::default();
        assignment.insert(EntityId::from(ROUTE_B), 1);
        RepairResult::Repaired {
            evidence: vec![RepairEvidence::backend_diagnostic(format!(
                "diagram-lns-repair:{}",
                subproblem.name
            ))],
            assignment: RepairAssignment::FiniteDomain(assignment),
            score_estimate: Some(crate::diagram_score("lns-lane-repair", 0, 0).score),
        }
    }
}

impl RepairBatchBackend for DiagramLnsRepairBackend {
    fn batch_backend_name(&self) -> &'static str {
        self.backend_name()
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        self.capabilities()
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        RepairBatch::from_repair_result(self.backend_name(), subproblem, self.repair(subproblem))
    }
}

fn lane_distance(left: i64, right: i64) -> i64 {
    i64::try_from(left.abs_diff(right)).unwrap_or(i64::MAX)
}

fn usize_to_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use constraint_solver_core::RepairPoolStatus;

    #[test]
    fn lns_proof_improves_seed_score() {
        let report =
            lns_proof_report().unwrap_or_else(|error| panic!("LNS proof should run: {error}"));

        assert_eq!(report.fixture, "diagram-lns-shared-lane");
        assert_eq!(report.seed_score.score.values(), &[1, 1]);
        assert_eq!(report.returned_score.score.values(), &[0, 0]);
        assert_eq!(report.accepted_count, 1);
        assert_eq!(report.rejected_count, 0);
        assert_eq!(report.iterations.len(), 1);
        assert!(report.iterations[0].accepted);
    }

    #[test]
    fn lns_proof_records_free_and_frozen_entities() {
        let report =
            lns_proof_report().unwrap_or_else(|error| panic!("LNS proof should run: {error}"));
        let neighborhood = &report.iterations[0].neighborhood;

        assert_eq!(neighborhood.free_entities, vec![EntityId::from(ROUTE_B)]);
        assert_eq!(
            neighborhood.frozen_entities,
            vec![EntityId::from(ROUTE_A), EntityId::from(ROUTE_C)]
        );
        assert_eq!(
            neighborhood.dirty_regions,
            vec![RegionKey::from("region:diagram-lanes")]
        );
        let evidence = &report.iterations[0].backend_evidence;
        assert!(evidence.contains(&RepairEvidence::backend_diagnostic(
            "diagram-lns-repair:diagram-shared-lane-conflict"
        )));
        assert!(evidence.contains(&RepairEvidence::RepairPoolStatus {
            status: RepairPoolStatus::SingleCandidate,
        }));
        assert!(evidence.contains(&RepairEvidence::RepairPoolRequestedCandidateCount { count: 8 }));
        assert!(evidence.contains(&RepairEvidence::RepairPoolEvaluatedCandidateCount { count: 1 }));
    }

    #[test]
    fn accepted_lns_repair_preserves_frozen_routes() {
        let mut problem = DiagramLnsProblem::seeded();
        let mut selector = SharedLaneSelector;
        let backend = DiagramLnsRepairBackend;

        let report = run_lns(
            &mut problem,
            &mut selector,
            &backend,
            LnsOptions::synthetic(37, 1),
        )
        .unwrap_or_else(|error| panic!("LNS proof should run: {error}"));

        assert_eq!(report.returned_score.score.values(), &[0, 0]);
        assert_eq!(problem.routes[0].lane, 0);
        assert_eq!(problem.routes[1].lane, 1);
        assert_eq!(problem.routes[2].lane, 2);
    }
}

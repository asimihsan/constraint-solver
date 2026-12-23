// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent diagram-layout checker regression tests.

#![allow(
    clippy::panic,
    reason = "Checker tests use explicit panic branches for unexpected setup failures."
)]

use constraint_solver_core::{CandidateSelectionAssignment, EntityId};

#[path = "support/diagram_layout.rs"]
mod diagram_layout;

use diagram_layout::{
    DiagramCheckFailureDetail, DiagramCheckFailureKind, DiagramLayoutFamily, DiagramLayoutFixture,
    DiagramRouteEndpoint, Point, Rect, box_non_overlap_infeasible, fixtures,
};

#[test]
fn diagram_layout_checker_reports_named_failures() {
    let fixture = box_non_overlap_infeasible();
    let mut assignment = CandidateSelectionAssignment::default();
    assignment.insert(EntityId::from("node:a"), EntityId::from("fixed"));
    assignment.insert(EntityId::from("node:b"), EntityId::from("overlap"));

    let report = fixture.check_assignment(&assignment, None);

    assert!(!report.valid(), "checker should reject node overlap");
    assert!(report.failures.iter().any(|failure| {
        failure.kind == DiagramCheckFailureKind::NodeOverlap
            && failure.item == Some(EntityId::from("node:a"))
            && failure.candidate == Some(EntityId::from("fixed"))
            && failure.peer == Some(EntityId::from("node:b"))
    }));
}

#[test]
fn diagram_layout_checker_rejects_disconnected_routes() {
    let mut route_fixture =
        fixture_by_family(DiagramLayoutFamily::OrthogonalRoutingAroundObstacles);
    mutate_candidate(
        &mut route_fixture,
        "edge:source-target",
        "detour",
        |candidate| {
            let Some(route) = candidate.route.as_mut() else {
                panic!("detour should be a route candidate");
            };
            route.segments[1] =
                diagram_layout::Segment::new(Point::new(25, 30), Point::new(80, 30));
        },
    );
    let route_report =
        route_fixture.check_assignment(&assignment_from_expected(&route_fixture), None);
    assert_failure_kind(
        &route_report,
        DiagramCheckFailureKind::DisconnectedRoute,
        "edge:source-target",
        "detour",
    );
    assert_disconnected_segment_failure(&route_report, Point::new(20, 30), Point::new(25, 30));

    let mut empty_route_fixture =
        fixture_by_family(DiagramLayoutFamily::OrthogonalRoutingAroundObstacles);
    mutate_candidate(
        &mut empty_route_fixture,
        "edge:source-target",
        "detour",
        |candidate| {
            let Some(route) = candidate.route.as_mut() else {
                panic!("detour should be a route candidate");
            };
            route.segments.clear();
            route.label_rect = None;
        },
    );
    let empty_route_report =
        empty_route_fixture.check_assignment(&assignment_from_expected(&empty_route_fixture), None);
    assert_failure_kind(
        &empty_route_report,
        DiagramCheckFailureKind::DisconnectedRoute,
        "edge:source-target",
        "detour",
    );
    assert_empty_route_failure(&empty_route_report);

    let mut endpoint_fixture =
        fixture_by_family(DiagramLayoutFamily::OrthogonalRoutingAroundObstacles);
    mutate_candidate(
        &mut endpoint_fixture,
        "edge:source-target",
        "detour",
        |candidate| {
            let Some(route) = candidate.route.as_mut() else {
                panic!("detour should be a route candidate");
            };
            route.segments[0] =
                diagram_layout::Segment::new(Point::new(20, 15), Point::new(20, 30));
        },
    );
    let endpoint_report =
        endpoint_fixture.check_assignment(&assignment_from_expected(&endpoint_fixture), None);
    assert_failure_kind(
        &endpoint_report,
        DiagramCheckFailureKind::EdgeEndpointMismatch,
        "edge:source-target",
        "detour",
    );
    assert_route_endpoint_failure(
        &endpoint_report,
        DiagramRouteEndpoint::Source,
        Point::new(20, 10),
        Point::new(20, 15),
    );
}

#[test]
fn diagram_layout_checker_rejects_container_invariant_failures() {
    let mut compound_fixture = fixture_by_family(DiagramLayoutFamily::CompoundContainment);
    mutate_candidate(
        &mut compound_fixture,
        "compound:group",
        "container",
        |candidate| {
            let Some(compound) = candidate.compound.as_mut() else {
                panic!("container should be a compound candidate");
            };
            compound.children = vec!["missing-child"];
        },
    );
    let compound_report =
        compound_fixture.check_assignment(&assignment_from_expected(&compound_fixture), None);
    assert_failure_kind(
        &compound_report,
        DiagramCheckFailureKind::CompoundContainment,
        "compound:group",
        "container",
    );

    let mut swimlane_fixture = fixture_by_family(DiagramLayoutFamily::SwimlaneAssignment);
    mutate_candidate(
        &mut swimlane_fixture,
        "lane:a",
        "contains-task",
        |candidate| {
            let Some(swimlane) = candidate.swimlane.as_mut() else {
                panic!("contains-task should be a swimlane candidate");
            };
            swimlane.member = "missing-task";
        },
    );
    let swimlane_report =
        swimlane_fixture.check_assignment(&assignment_from_expected(&swimlane_fixture), None);
    assert_failure_kind(
        &swimlane_report,
        DiagramCheckFailureKind::SwimlaneMembership,
        "lane:a",
        "contains-task",
    );
}

#[test]
fn diagram_layout_metrics_report_non_preferred_port_side() {
    let fixture = fixture_by_family(DiagramLayoutFamily::PortSideAssignment);
    let mut assignment = assignment_from_expected(&fixture);
    assignment.insert(EntityId::from("port:a"), EntityId::from("top"));

    let report = fixture.check_assignment(&assignment, None);

    assert!(
        report.valid(),
        "non-preferred port side is soft evidence, not a hard failure: {:?}",
        report.failures
    );
    assert_eq!(report.metrics.preferred_port_side_deviation, 1);
}

#[test]
fn diagram_layout_checker_rejects_label_node_overlap() {
    let mut fixture = fixture_by_family(DiagramLayoutFamily::LabelPlacement);
    mutate_candidate(&mut fixture, "label:a", "top", |candidate| {
        let Some(label) = candidate.label.as_mut() else {
            panic!("top should be a label candidate");
        };
        label.rect = Rect::new(5, 5, 10, 10);
    });

    let report = fixture.check_assignment(&assignment_from_expected(&fixture), None);

    assert_failure_kind(
        &report,
        DiagramCheckFailureKind::LabelNodeOverlap,
        "label:a",
        "top",
    );
}

#[test]
fn checker_crate_exercises_shared_fixture_support_surface() {
    let fixture = fixtures().remove(0);
    let oracle = fixture.oracle();
    let _model = fixture.build_model();

    assert_eq!(oracle.status, fixture.expected_status);
    assert!(oracle.assignments_visited > 0);
    assert_ne!(fixture.id, "");
    assert_ne!(fixture.expected_selection, Vec::<(&str, &str)>::new());
    assert_ne!(
        fixture.staged_rows,
        Vec::<diagram_layout::DiagramPublicRow>::new()
    );
    assert_ne!(
        fixture.baseline_hooks,
        Vec::<diagram_layout::DiagramBaselineHook>::new()
    );
    assert!(fixture.downstream_handoff.proof_first);
    assert_ne!(
        fixture.hard_conflicts,
        Vec::<diagram_layout::DiagramHardConflict>::new()
    );
}

fn fixture_by_family(family: DiagramLayoutFamily) -> DiagramLayoutFixture {
    for fixture in fixtures() {
        if fixture.family == family {
            return fixture;
        }
    }
    panic!("missing diagram layout fixture family {family:?}");
}

fn assignment_from_expected(fixture: &DiagramLayoutFixture) -> CandidateSelectionAssignment {
    let mut assignment = CandidateSelectionAssignment::default();
    for (item, candidate) in &fixture.expected_selection {
        assignment.insert(EntityId::from(*item), EntityId::from(*candidate));
    }
    assignment
}

fn mutate_candidate(
    fixture: &mut DiagramLayoutFixture,
    item_id: &'static str,
    candidate_id: &'static str,
    mutate: impl FnOnce(&mut diagram_layout::DiagramCandidate),
) {
    for item in &mut fixture.items {
        if item.id != item_id {
            continue;
        }
        for candidate in &mut item.candidates {
            if candidate.id == candidate_id {
                mutate(candidate);
                return;
            }
        }
    }
    panic!("missing candidate {item_id}/{candidate_id}");
}

fn assert_failure_kind(
    report: &diagram_layout::DiagramCheckReport,
    kind: DiagramCheckFailureKind,
    item: &str,
    candidate: &str,
) {
    assert!(!report.valid(), "checker should reject {kind:?}");
    assert!(
        report.failures.iter().any(|failure| {
            failure.kind == kind
                && failure.item == Some(EntityId::from(item))
                && failure.candidate == Some(EntityId::from(candidate))
        }),
        "{item}/{candidate} should report {kind:?}; failures: {:?}",
        report.failures
    );
}

fn assert_disconnected_segment_failure(
    report: &diagram_layout::DiagramCheckReport,
    expected_previous_end: Point,
    expected_next_start: Point,
) {
    assert!(
        report.failures.iter().any(|failure| {
            matches!(
                &failure.detail,
                DiagramCheckFailureDetail::DisconnectedRouteSegment {
                    previous_segment_index: 0,
                    previous_end,
                    next_segment_index: 1,
                    next_start,
                } if *previous_end == expected_previous_end && *next_start == expected_next_start
            )
        }),
        "disconnected route failure should identify the segment endpoints; failures: {:?}",
        report.failures
    );
}

fn assert_empty_route_failure(report: &diagram_layout::DiagramCheckReport) {
    assert!(
        report
            .failures
            .iter()
            .any(|failure| failure.detail == DiagramCheckFailureDetail::EmptyRouteSegments),
        "empty route failure should identify the missing segments; failures: {:?}",
        report.failures
    );
}

fn assert_route_endpoint_failure(
    report: &diagram_layout::DiagramCheckReport,
    expected_endpoint: DiagramRouteEndpoint,
    expected_point: Point,
    actual_point: Point,
) {
    assert!(
        report.failures.iter().any(|failure| {
            matches!(
                &failure.detail,
                DiagramCheckFailureDetail::RouteEndpointMismatch {
                    endpoint,
                    segment_index: 0,
                    expected_point: point,
                    actual_point: actual,
                    ..
                } if *endpoint == expected_endpoint && *point == expected_point && *actual == actual_point
            )
        }),
        "route endpoint failure should identify segment endpoints; failures: {:?}",
        report.failures
    );
}

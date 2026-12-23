// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::super::{
    DiagramCheckFailure, DiagramCheckFailureDetail, DiagramCheckFailureKind, DiagramRouteEndpoint,
    Point, PortPlacement, RoutePlacement, Segment, SelectedCandidate,
};
use super::failure;
use constraint_solver_core::EntityId;

pub(in crate::diagram_layout::checks) fn check_routes(
    selected: &[SelectedCandidate<'_>],
    failures: &mut Vec<DiagramCheckFailure>,
) {
    for selected_candidate in selected {
        let Some(route) = selected_candidate.candidate.route.as_ref() else {
            continue;
        };
        check_route_endpoints(selected_candidate, route, selected, failures);
        check_route_segments(selected_candidate, route, selected, failures);
        check_edge_label(selected_candidate, route, failures);
    }
}

fn check_route_endpoints(
    selected_candidate: &SelectedCandidate<'_>,
    route: &RoutePlacement,
    selected: &[SelectedCandidate<'_>],
    failures: &mut Vec<DiagramCheckFailure>,
) {
    let Some(source_port) = find_port(selected, route.source_port) else {
        failures.push(route_failure(
            selected_candidate,
            route,
            DiagramCheckFailureDetail::MissingRouteSourcePort,
        ));
        return;
    };
    let Some(target_port) = find_port(selected, route.target_port) else {
        failures.push(route_failure(
            selected_candidate,
            route,
            DiagramCheckFailureDetail::MissingRouteTargetPort,
        ));
        return;
    };
    if route.segments.is_empty() {
        failures.push(failure(
            DiagramCheckFailureKind::DisconnectedRoute,
            selected_candidate.item.id,
            Some(selected_candidate.candidate.id),
            Some(route.edge),
            DiagramCheckFailureDetail::EmptyRouteSegments,
        ));
        return;
    }
    if let Some(segment) = route.segments.first()
        && (source_port.node != route.source_node || segment.start != source_port.point)
    {
        failures.push(route_endpoint_failure(
            selected_candidate,
            route,
            EndpointMismatch::new(
                DiagramRouteEndpoint::Source,
                0,
                route.source_node,
                source_port.node,
                source_port.point,
                segment.start,
            ),
        ));
    }
    if let Some((segment_index, segment)) = route.segments.iter().enumerate().next_back()
        && (target_port.node != route.target_node || segment.end != target_port.point)
    {
        failures.push(route_endpoint_failure(
            selected_candidate,
            route,
            EndpointMismatch::new(
                DiagramRouteEndpoint::Target,
                segment_index,
                route.target_node,
                target_port.node,
                target_port.point,
                segment.end,
            ),
        ));
    }
    if let Some((previous_segment_index, previous, next)) = disconnected_segments(route) {
        failures.push(failure(
            DiagramCheckFailureKind::DisconnectedRoute,
            selected_candidate.item.id,
            Some(selected_candidate.candidate.id),
            Some(route.edge),
            DiagramCheckFailureDetail::DisconnectedRouteSegment {
                previous_segment_index,
                previous_end: previous.end,
                next_segment_index: previous_segment_index + 1,
                next_start: next.start,
            },
        ));
    }
}

fn route_endpoint_failure(
    selected_candidate: &SelectedCandidate<'_>,
    route: &RoutePlacement,
    mismatch: EndpointMismatch,
) -> DiagramCheckFailure {
    route_failure(
        selected_candidate,
        route,
        DiagramCheckFailureDetail::RouteEndpointMismatch {
            endpoint: mismatch.endpoint,
            segment_index: mismatch.segment_index,
            expected_node: EntityId::from(mismatch.expected_node),
            actual_node: EntityId::from(mismatch.actual_node),
            expected_point: mismatch.expected_point,
            actual_point: mismatch.actual_point,
        },
    )
}

struct EndpointMismatch {
    endpoint: DiagramRouteEndpoint,
    segment_index: usize,
    expected_node: &'static str,
    actual_node: &'static str,
    expected_point: Point,
    actual_point: Point,
}

impl EndpointMismatch {
    const fn new(
        endpoint: DiagramRouteEndpoint,
        segment_index: usize,
        expected_node: &'static str,
        actual_node: &'static str,
        expected_point: Point,
        actual_point: Point,
    ) -> Self {
        Self {
            endpoint,
            segment_index,
            expected_node,
            actual_node,
            expected_point,
            actual_point,
        }
    }
}

fn check_route_segments(
    selected_candidate: &SelectedCandidate<'_>,
    route: &RoutePlacement,
    selected: &[SelectedCandidate<'_>],
    failures: &mut Vec<DiagramCheckFailure>,
) {
    if let Some((segment_index, segment)) = route
        .segments
        .iter()
        .copied()
        .enumerate()
        .find(|(_, segment)| route.orthogonal_required && !segment.orthogonal())
    {
        failures.push(failure(
            DiagramCheckFailureKind::NonOrthogonalRoute,
            selected_candidate.item.id,
            Some(selected_candidate.candidate.id),
            Some(route.edge),
            DiagramCheckFailureDetail::NonOrthogonalRouteSegment {
                segment_index,
                segment,
            },
        ));
    }
    for node_selection in selected {
        let Some(node) = node_selection.candidate.node else {
            continue;
        };
        if node_selection.item.id == route.source_node
            || node_selection.item.id == route.target_node
        {
            continue;
        }
        if let Some((segment_index, segment)) = route
            .segments
            .iter()
            .copied()
            .enumerate()
            .find(|(_, segment)| segment.intersects_rect_interior(node.rect))
        {
            failures.push(failure(
                DiagramCheckFailureKind::RouteIntersectsNode,
                selected_candidate.item.id,
                Some(selected_candidate.candidate.id),
                Some(node_selection.item.id),
                DiagramCheckFailureDetail::RouteIntersectsNodeInterior {
                    segment_index,
                    segment,
                },
            ));
        }
    }
}

fn check_edge_label(
    selected_candidate: &SelectedCandidate<'_>,
    route: &RoutePlacement,
    failures: &mut Vec<DiagramCheckFailure>,
) {
    let Some(label_rect) = route.label_rect else {
        return;
    };
    let center = label_rect.center();
    if !route
        .segments
        .iter()
        .any(|segment| point_on_segment(center, *segment))
    {
        failures.push(failure(
            DiagramCheckFailureKind::EdgeLabelAttachment,
            selected_candidate.item.id,
            Some(selected_candidate.candidate.id),
            Some(route.edge),
            DiagramCheckFailureDetail::EdgeLabelCenterDetached,
        ));
    }
}

fn disconnected_segments(route: &RoutePlacement) -> Option<(usize, Segment, Segment)> {
    route
        .segments
        .windows(2)
        .enumerate()
        .find_map(|(previous_segment_index, segments)| match segments {
            [previous, next] if previous.end != next.start => {
                Some((previous_segment_index, *previous, *next))
            }
            _ => None,
        })
}

fn find_port(selected: &[SelectedCandidate<'_>], item: &str) -> Option<PortPlacement> {
    selected
        .iter()
        .find(|selection| selection.item.id == item)
        .and_then(|selection| selection.candidate.port)
}

fn point_on_segment(point: Point, segment: Segment) -> bool {
    if segment.horizontal() {
        let min_x = segment.start.x.min(segment.end.x);
        let max_x = segment.start.x.max(segment.end.x);
        return point.y == segment.start.y && point.x >= min_x && point.x <= max_x;
    }
    if segment.vertical() {
        let min_y = segment.start.y.min(segment.end.y);
        let max_y = segment.start.y.max(segment.end.y);
        return point.x == segment.start.x && point.y >= min_y && point.y <= max_y;
    }
    false
}

fn route_failure(
    selected_candidate: &SelectedCandidate<'_>,
    route: &RoutePlacement,
    detail: DiagramCheckFailureDetail,
) -> DiagramCheckFailure {
    failure(
        DiagramCheckFailureKind::EdgeEndpointMismatch,
        selected_candidate.item.id,
        Some(selected_candidate.candidate.id),
        Some(route.edge),
        detail,
    )
}

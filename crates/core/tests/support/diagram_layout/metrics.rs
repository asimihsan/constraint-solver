// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::collections::BTreeMap;

use super::{
    DiagramQualityMetrics, Point, Rect, RoutePlacement, Segment, SelectedCandidate,
    geometry::{abs_diff_i64, bounding_rect},
};

pub(in crate::diagram_layout) fn metrics(
    selected: &[SelectedCandidate<'_>],
) -> DiagramQualityMetrics {
    let mut metrics = DiagramQualityMetrics::default();
    let mut node_rects = Vec::new();
    let mut route_segments = Vec::new();
    for selected_candidate in selected {
        let candidate = selected_candidate.candidate;
        metrics.encoded_score += candidate.cost;
        metrics.domain_convention_deviation += candidate.convention_penalty;
        if let Some(node) = candidate.node {
            metrics.area += node.rect.area();
            metrics.alignment += grid_penalty(node.rect.center().x);
            metrics.alignment += grid_penalty(node.rect.center().y);
            if let Some(original) = node.preserve_from {
                metrics.incremental_layout_stability +=
                    node.rect.center().manhattan_distance(original.center());
            }
            node_rects.push(node.rect);
        }
        if let Some(port) = candidate.port
            && port
                .preferred_side
                .is_some_and(|preferred| preferred != port.side)
        {
            metrics.preferred_port_side_deviation += 1;
        }
        if let Some(route) = candidate.route.as_ref() {
            metrics.bends += usize_to_i64(route.segments.len().saturating_sub(1));
            let length = route_length(route);
            metrics.total_edge_length += length;
            metrics.route_detour += (length - route.ideal_distance).max(0);
            metrics.orthogonality += usize_to_i64(
                route
                    .segments
                    .iter()
                    .filter(|segment| !segment.orthogonal())
                    .count(),
            );
            route_segments.extend(route.segments.iter().copied());
        }
    }
    metrics.edge_crossings = count_crossings(&route_segments);
    metrics.crossing_angle = metrics.edge_crossings * 90;
    metrics.angular_resolution = shared_route_endpoint_penalty(&route_segments);
    if let Some(bounds) = bounding_rect(&node_rects) {
        metrics.wasted_space = (bounds.area() - metrics.area).max(0);
        metrics.symmetry = symmetry_penalty(&node_rects, bounds.center());
    }
    metrics
}

fn route_length(route: &RoutePlacement) -> i64 {
    route.segments.iter().map(|segment| segment.length()).sum()
}

fn count_crossings(segments: &[Segment]) -> i64 {
    let mut crossings = 0;
    for (left_index, left) in segments.iter().enumerate() {
        for right in segments.iter().skip(left_index + 1) {
            if left.crosses(*right) {
                crossings += 1;
            }
        }
    }
    crossings
}

fn shared_route_endpoint_penalty(segments: &[Segment]) -> i64 {
    let mut counts = BTreeMap::<Point, i64>::new();
    for segment in segments {
        *counts.entry(segment.start).or_default() += 1;
        *counts.entry(segment.end).or_default() += 1;
    }
    counts.values().map(|count| (count - 2).max(0)).sum()
}

fn symmetry_penalty(rects: &[Rect], center: Point) -> i64 {
    rects
        .iter()
        .map(|rect| abs_diff_i64(rect.center().x, center.x))
        .sum::<i64>()
        .rem_euclid(10)
}

fn grid_penalty(value: i64) -> i64 {
    abs_diff_i64(value, 0).rem_euclid(10)
}

fn usize_to_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

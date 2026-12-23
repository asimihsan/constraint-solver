// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::{
    DiagramCandidate, DiagramCheckFailure, DiagramCheckFailureDetail, DiagramCheckFailureKind,
    DiagramLayoutFixture, LabelPlacement, NodePlacement, Point, PortSide, Rect, SelectedCandidate,
    failure,
};

#[path = "route_checks.rs"]
mod route_checks;

pub(in crate::diagram_layout) fn hard_failures(
    fixture: &DiagramLayoutFixture,
    selected: &[SelectedCandidate<'_>],
) -> Vec<DiagramCheckFailure> {
    let mut failures = Vec::new();
    check_page_bounds(fixture, selected, &mut failures);
    check_pinned_elements(selected, &mut failures);
    check_node_and_label_overlaps(selected, &mut failures);
    check_ports(selected, &mut failures);
    check_compounds(selected, &mut failures);
    check_swimlanes(selected, &mut failures);
    route_checks::check_routes(selected, &mut failures);
    failures
}

fn check_page_bounds(
    fixture: &DiagramLayoutFixture,
    selected: &[SelectedCandidate<'_>],
    failures: &mut Vec<DiagramCheckFailure>,
) {
    for selected_candidate in selected {
        let candidate = selected_candidate.candidate;
        for rect in candidate.rects() {
            if !fixture.page.contains_rect(rect) {
                failures.push(failure(
                    DiagramCheckFailureKind::PageBounds,
                    selected_candidate.item.id,
                    Some(candidate.id),
                    None,
                    DiagramCheckFailureDetail::PageRectangleOutsideBounds,
                ));
            }
        }
        for point in candidate.points() {
            if !fixture.page.contains_point(point) {
                failures.push(failure(
                    DiagramCheckFailureKind::PageBounds,
                    selected_candidate.item.id,
                    Some(candidate.id),
                    None,
                    DiagramCheckFailureDetail::PagePointOutsideBounds,
                ));
            }
        }
    }
}

fn check_pinned_elements(
    selected: &[SelectedCandidate<'_>],
    failures: &mut Vec<DiagramCheckFailure>,
) {
    for selected_candidate in selected {
        let Some(node) = selected_candidate.candidate.node else {
            continue;
        };
        if let Some(pinned) = node.pinned
            && node.rect != pinned
        {
            failures.push(failure(
                DiagramCheckFailureKind::PinnedElementMoved,
                selected_candidate.item.id,
                Some(selected_candidate.candidate.id),
                None,
                DiagramCheckFailureDetail::PinnedNodeMoved,
            ));
        }
    }
}

fn check_node_and_label_overlaps(
    selected: &[SelectedCandidate<'_>],
    failures: &mut Vec<DiagramCheckFailure>,
) {
    for (left_index, left) in selected.iter().enumerate() {
        for right in selected.iter().skip(left_index + 1) {
            if let (Some(left_node), Some(right_node)) = (left.candidate.node, right.candidate.node)
                && left_node.rect.overlaps(right_node.rect)
            {
                failures.push(failure(
                    DiagramCheckFailureKind::NodeOverlap,
                    left.item.id,
                    Some(left.candidate.id),
                    Some(right.item.id),
                    DiagramCheckFailureDetail::NodeRectanglesOverlap,
                ));
            }
            if labels_overlap(left, right) {
                failures.push(failure(
                    DiagramCheckFailureKind::LabelOverlap,
                    left.item.id,
                    Some(left.candidate.id),
                    Some(right.item.id),
                    DiagramCheckFailureDetail::LabelRectanglesOverlap,
                ));
            }
            check_label_node_overlap(left, right, failures);
            check_label_node_overlap(right, left, failures);
        }
    }
}

fn check_ports(selected: &[SelectedCandidate<'_>], failures: &mut Vec<DiagramCheckFailure>) {
    for selected_candidate in selected {
        let Some(port) = selected_candidate.candidate.port else {
            continue;
        };
        let Some(node) = find_node(selected, port.node) else {
            failures.push(failure(
                DiagramCheckFailureKind::InvalidPortSide,
                selected_candidate.item.id,
                Some(selected_candidate.candidate.id),
                Some(port.node),
                DiagramCheckFailureDetail::MissingPortNode,
            ));
            continue;
        };
        if !point_on_side(port.point, node.rect, port.side) {
            failures.push(failure(
                DiagramCheckFailureKind::InvalidPortSide,
                selected_candidate.item.id,
                Some(selected_candidate.candidate.id),
                Some(port.node),
                DiagramCheckFailureDetail::PortPointOffDeclaredSide,
            ));
        }
    }
}

fn check_compounds(selected: &[SelectedCandidate<'_>], failures: &mut Vec<DiagramCheckFailure>) {
    for selected_candidate in selected {
        let Some(compound) = selected_candidate.candidate.compound.as_ref() else {
            continue;
        };
        for child in &compound.children {
            let Some(node) = find_node(selected, child) else {
                failures.push(failure(
                    DiagramCheckFailureKind::CompoundContainment,
                    selected_candidate.item.id,
                    Some(selected_candidate.candidate.id),
                    Some(child),
                    DiagramCheckFailureDetail::MissingCompoundChild,
                ));
                continue;
            };
            if !compound.rect.contains_rect(node.rect) {
                failures.push(failure(
                    DiagramCheckFailureKind::CompoundContainment,
                    selected_candidate.item.id,
                    Some(selected_candidate.candidate.id),
                    Some(child),
                    DiagramCheckFailureDetail::CompoundChildOutside,
                ));
            }
        }
    }
}

fn check_swimlanes(selected: &[SelectedCandidate<'_>], failures: &mut Vec<DiagramCheckFailure>) {
    for selected_candidate in selected {
        let Some(swimlane) = selected_candidate.candidate.swimlane else {
            continue;
        };
        let Some(node) = find_node(selected, swimlane.member) else {
            failures.push(failure(
                DiagramCheckFailureKind::SwimlaneMembership,
                selected_candidate.item.id,
                Some(selected_candidate.candidate.id),
                Some(swimlane.member),
                DiagramCheckFailureDetail::MissingSwimlaneMember,
            ));
            continue;
        };
        if !swimlane.rect.contains_rect(node.rect) {
            failures.push(failure(
                DiagramCheckFailureKind::SwimlaneMembership,
                selected_candidate.item.id,
                Some(selected_candidate.candidate.id),
                Some(swimlane.member),
                DiagramCheckFailureDetail::SwimlaneMemberOutside {
                    lane: swimlane.lane.into(),
                },
            ));
        }
    }
}

impl DiagramCandidate {
    fn rects(&self) -> Vec<Rect> {
        let mut rects = Vec::new();
        if let Some(node) = self.node {
            rects.push(node.rect);
        }
        if let Some(label) = self.label {
            rects.push(label.rect);
        }
        if let Some(route) = self.route.as_ref()
            && let Some(label_rect) = route.label_rect
        {
            rects.push(label_rect);
        }
        if let Some(compound) = self.compound.as_ref() {
            rects.push(compound.rect);
        }
        if let Some(swimlane) = self.swimlane {
            rects.push(swimlane.rect);
        }
        rects
    }

    fn points(&self) -> Vec<Point> {
        let mut points = Vec::new();
        if let Some(port) = self.port {
            points.push(port.point);
        }
        if let Some(route) = self.route.as_ref() {
            for segment in &route.segments {
                points.push(segment.start);
                points.push(segment.end);
            }
        }
        points
    }

    fn labels(&self) -> Vec<LabelPlacement> {
        let mut labels = Vec::new();
        if let Some(label) = self.label {
            labels.push(label);
        }
        if let Some(route) = self.route.as_ref()
            && let Some(label_rect) = route.label_rect
        {
            labels.push(LabelPlacement {
                owner: route.edge,
                rect: label_rect,
            });
        }
        labels
    }
}

fn labels_overlap(left: &SelectedCandidate<'_>, right: &SelectedCandidate<'_>) -> bool {
    let right_labels = right.candidate.labels();
    left.candidate.labels().into_iter().any(|left_label| {
        right_labels
            .iter()
            .any(|right_label| left_label.rect.overlaps(right_label.rect))
    })
}

fn check_label_node_overlap(
    label_selection: &SelectedCandidate<'_>,
    node_selection: &SelectedCandidate<'_>,
    failures: &mut Vec<DiagramCheckFailure>,
) {
    let Some(node) = node_selection.candidate.node else {
        return;
    };
    if label_selection
        .candidate
        .labels()
        .iter()
        .any(|label| label.rect.overlaps(node.rect))
    {
        failures.push(failure(
            DiagramCheckFailureKind::LabelNodeOverlap,
            label_selection.item.id,
            Some(label_selection.candidate.id),
            Some(node_selection.item.id),
            DiagramCheckFailureDetail::LabelOverlapsNode,
        ));
    }
}

fn find_node(selected: &[SelectedCandidate<'_>], item: &str) -> Option<NodePlacement> {
    selected
        .iter()
        .find(|selection| selection.item.id == item)
        .and_then(|selection| selection.candidate.node)
}

const fn point_on_side(point: Point, rect: Rect, side: PortSide) -> bool {
    match side {
        PortSide::Top => point.y == rect.y && point.x >= rect.x && point.x <= rect.right(),
        PortSide::Right => point.x == rect.right() && point.y >= rect.y && point.y <= rect.bottom(),
        PortSide::Bottom => {
            point.y == rect.bottom() && point.x >= rect.x && point.x <= rect.right()
        }
        PortSide::Left => point.x == rect.x && point.y >= rect.y && point.y <= rect.bottom(),
    }
}

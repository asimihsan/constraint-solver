// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::super::{
    CompoundPlacement, DiagramCandidate, DiagramHardConflict, DiagramItem, LabelPlacement,
    NodePlacement, Point, PortPlacement, PortSide, Rect, RoutePlacement, Segment,
    SwimlanePlacement,
};

pub const fn item(id: &'static str, candidates: Vec<DiagramCandidate>) -> DiagramItem {
    DiagramItem { id, candidates }
}

pub fn node(id: &'static str, rect: Rect, cost: i64) -> DiagramCandidate {
    DiagramCandidate {
        id,
        node: Some(NodePlacement {
            rect,
            pinned: None,
            preserve_from: None,
        }),
        cost,
        ..DiagramCandidate::default()
    }
}

pub fn pinned_node(id: &'static str, rect: Rect, pinned: Rect, cost: i64) -> DiagramCandidate {
    DiagramCandidate {
        id,
        node: Some(NodePlacement {
            rect,
            pinned: Some(pinned),
            preserve_from: None,
        }),
        cost,
        ..DiagramCandidate::default()
    }
}

pub fn preserved_node(id: &'static str, rect: Rect, original: Rect, cost: i64) -> DiagramCandidate {
    DiagramCandidate {
        id,
        node: Some(NodePlacement {
            rect,
            pinned: None,
            preserve_from: Some(original),
        }),
        cost,
        ..DiagramCandidate::default()
    }
}

pub fn label(id: &'static str, owner: &'static str, rect: Rect, cost: i64) -> DiagramCandidate {
    DiagramCandidate {
        id,
        label: Some(LabelPlacement { owner, rect }),
        cost,
        ..DiagramCandidate::default()
    }
}

pub fn port(
    id: &'static str,
    node: &'static str,
    side: PortSide,
    point: Point,
    cost: i64,
) -> DiagramCandidate {
    port_with_preferred_side(id, node, side, point, None, cost)
}

pub fn preferred_port(
    id: &'static str,
    node: &'static str,
    side: PortSide,
    point: Point,
    preferred_side: PortSide,
    cost: i64,
) -> DiagramCandidate {
    port_with_preferred_side(id, node, side, point, Some(preferred_side), cost)
}

fn port_with_preferred_side(
    id: &'static str,
    node: &'static str,
    side: PortSide,
    point: Point,
    preferred_side: Option<PortSide>,
    cost: i64,
) -> DiagramCandidate {
    DiagramCandidate {
        id,
        port: Some(PortPlacement {
            node,
            side,
            point,
            preferred_side,
        }),
        cost,
        ..DiagramCandidate::default()
    }
}

pub fn route(
    id: &'static str,
    segments: Vec<Segment>,
    label_rect: Rect,
    cost: i64,
) -> DiagramCandidate {
    DiagramCandidate {
        id,
        route: Some(RoutePlacement {
            edge: "source-target",
            source_node: "source",
            target_node: "target",
            source_port: "source:out",
            target_port: "target:in",
            segments,
            label_rect: Some(label_rect),
            orthogonal_required: true,
            ideal_distance: 60,
        }),
        cost,
        ..DiagramCandidate::default()
    }
}

pub fn compound(id: &'static str, rect: Rect, children: Vec<&'static str>) -> DiagramCandidate {
    DiagramCandidate {
        id,
        compound: Some(CompoundPlacement { children, rect }),
        ..DiagramCandidate::default()
    }
}

pub fn swimlane(
    id: &'static str,
    member: &'static str,
    lane: &'static str,
    rect: Rect,
) -> DiagramCandidate {
    DiagramCandidate {
        id,
        swimlane: Some(SwimlanePlacement { member, lane, rect }),
        ..DiagramCandidate::default()
    }
}

pub const fn hard(
    left_item: &'static str,
    left_candidate: &'static str,
    right_item: &'static str,
    right_candidate: &'static str,
) -> DiagramHardConflict {
    DiagramHardConflict {
        left_item,
        left_candidate,
        right_item,
        right_candidate,
    }
}

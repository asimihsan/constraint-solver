// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_core::{CpSolveStatus, EntityId};

use super::geometry::{Point, Rect, Segment};

#[derive(Clone, Debug)]
pub struct DiagramLayoutFixture {
    pub id: &'static str,
    pub family: DiagramLayoutFamily,
    pub page: Rect,
    pub items: Vec<DiagramItem>,
    pub hard_conflicts: Vec<DiagramHardConflict>,
    pub expected_status: CpSolveStatus,
    pub expected_selection: Vec<(&'static str, &'static str)>,
    pub staged_rows: Vec<DiagramPublicRow>,
    pub baseline_hooks: Vec<DiagramBaselineHook>,
    pub downstream_handoff: DiagramDownstreamHandoff,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum DiagramLayoutFamily {
    BoxNonOverlap,
    SmallTree,
    SmallDag,
    SmallBipartite,
    LabelPlacement,
    PortSideAssignment,
    OrthogonalRoutingAroundObstacles,
    CompoundContainment,
    SwimlaneAssignment,
    PinnedIncrementalLayout,
    CurrentLayoutPreservation,
}

#[derive(Clone, Debug)]
pub struct DiagramItem {
    pub id: &'static str,
    pub candidates: Vec<DiagramCandidate>,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct DiagramHardConflict {
    pub left_item: &'static str,
    pub left_candidate: &'static str,
    pub right_item: &'static str,
    pub right_candidate: &'static str,
}

#[derive(Clone, Debug, Default)]
pub struct DiagramCandidate {
    pub id: &'static str,
    pub node: Option<NodePlacement>,
    pub label: Option<LabelPlacement>,
    pub port: Option<PortPlacement>,
    pub route: Option<RoutePlacement>,
    pub compound: Option<CompoundPlacement>,
    pub swimlane: Option<SwimlanePlacement>,
    pub cost: i64,
    pub convention_penalty: i64,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct NodePlacement {
    pub rect: Rect,
    pub pinned: Option<Rect>,
    pub preserve_from: Option<Rect>,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct LabelPlacement {
    pub owner: &'static str,
    pub rect: Rect,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct PortPlacement {
    pub node: &'static str,
    pub side: PortSide,
    pub point: Point,
    pub preferred_side: Option<PortSide>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoutePlacement {
    pub edge: &'static str,
    pub source_node: &'static str,
    pub target_node: &'static str,
    pub source_port: &'static str,
    pub target_port: &'static str,
    pub segments: Vec<Segment>,
    pub label_rect: Option<Rect>,
    pub orthogonal_required: bool,
    pub ideal_distance: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompoundPlacement {
    pub children: Vec<&'static str>,
    pub rect: Rect,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SwimlanePlacement {
    pub member: &'static str,
    pub lane: &'static str,
    pub rect: Rect,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum PortSide {
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct DiagramQualityMetrics {
    pub edge_crossings: i64,
    pub bends: i64,
    pub total_edge_length: i64,
    pub route_detour: i64,
    pub area: i64,
    pub wasted_space: i64,
    pub angular_resolution: i64,
    pub crossing_angle: i64,
    pub alignment: i64,
    pub orthogonality: i64,
    pub symmetry: i64,
    pub preferred_port_side_deviation: i64,
    pub domain_convention_deviation: i64,
    pub incremental_layout_stability: i64,
    pub encoded_score: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiagramCheckReport {
    pub metrics: DiagramQualityMetrics,
    pub failures: Vec<DiagramCheckFailure>,
}

impl DiagramCheckReport {
    pub const fn valid(&self) -> bool {
        self.failures.is_empty()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiagramCheckFailure {
    pub kind: DiagramCheckFailureKind,
    pub item: Option<EntityId>,
    pub candidate: Option<EntityId>,
    pub peer: Option<EntityId>,
    pub detail: DiagramCheckFailureDetail,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum DiagramCheckFailureKind {
    MissingSelection,
    UnknownCandidate,
    NodeOverlap,
    LabelOverlap,
    LabelNodeOverlap,
    EdgeEndpointMismatch,
    DisconnectedRoute,
    InvalidPortSide,
    CompoundContainment,
    SwimlaneMembership,
    RouteIntersectsNode,
    EdgeLabelAttachment,
    NonOrthogonalRoute,
    PageBounds,
    PinnedElementMoved,
    ObjectiveMismatch,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DiagramCheckFailureDetail {
    MissingSelection,
    UnknownCandidate,
    PageRectangleOutsideBounds,
    PagePointOutsideBounds,
    PinnedNodeMoved,
    NodeRectanglesOverlap,
    LabelRectanglesOverlap,
    LabelOverlapsNode,
    MissingPortNode,
    PortPointOffDeclaredSide,
    MissingCompoundChild,
    CompoundChildOutside,
    MissingSwimlaneMember,
    SwimlaneMemberOutside {
        lane: EntityId,
    },
    MissingRouteSourcePort,
    MissingRouteTargetPort,
    EmptyRouteSegments,
    RouteEndpointMismatch {
        endpoint: DiagramRouteEndpoint,
        segment_index: usize,
        expected_node: EntityId,
        actual_node: EntityId,
        expected_point: Point,
        actual_point: Point,
    },
    DisconnectedRouteSegment {
        previous_segment_index: usize,
        previous_end: Point,
        next_segment_index: usize,
        next_start: Point,
    },
    NonOrthogonalRouteSegment {
        segment_index: usize,
        segment: Segment,
    },
    RouteIntersectsNodeInterior {
        segment_index: usize,
        segment: Segment,
    },
    EdgeLabelCenterDetached,
    ObjectiveMismatch {
        actual: Box<DiagramQualityMetrics>,
        expected: Box<DiagramQualityMetrics>,
    },
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum DiagramRouteEndpoint {
    Source,
    Target,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct DiagramPublicRow {
    pub family: &'static str,
    pub corpus: &'static str,
    pub policy: DiagramDataPolicy,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum DiagramDataPolicy {
    StagedAllowed,
    ManualResearchOnly,
    RequiresLicenseReview,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct DiagramBaselineHook {
    pub engine: DiagramBaselineEngine,
    pub role: BaselineRole,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum DiagramBaselineEngine {
    Graphviz,
    Elk,
    Ogdf,
    WebCola,
    Adaptagrams,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum BaselineRole {
    ReportOnly,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct DiagramDownstreamHandoff {
    pub solver_owns_modeling_pressure: bool,
    pub solver_owns_checker_infrastructure: bool,
    pub solver_owns_lns_repair_evidence: bool,
    pub domain_owns_extraction: bool,
    pub domain_owns_candidate_generation: bool,
    pub domain_owns_patch_application: bool,
    pub domain_owns_rendered_quality_scoring: bool,
    pub future_export_min: usize,
    pub future_export_max: usize,
    pub proof_first: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiagramOracleReport {
    pub status: CpSolveStatus,
    pub metrics: Option<DiagramQualityMetrics>,
    pub feasible_count: u64,
    pub assignments_visited: u64,
}

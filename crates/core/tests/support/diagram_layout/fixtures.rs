// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![expect(
    unreachable_pub,
    reason = "shared integration-test support is imported by its parent module"
)]

use constraint_solver_core::CpSolveStatus;

use super::{
    DiagramHardConflict, DiagramItem, DiagramLayoutFamily, DiagramLayoutFixture, Point, PortSide,
    Rect, Segment,
};

#[path = "builders.rs"]
mod builders;
#[path = "metadata.rs"]
mod metadata;

use builders::{
    compound, hard, item, label, node, pinned_node, port, preferred_port, preserved_node, route,
    swimlane,
};
use metadata::{baseline_hooks, downstream_handoff, public_rows};

pub fn fixtures() -> Vec<DiagramLayoutFixture> {
    vec![
        box_non_overlap_optimization(),
        box_non_overlap_infeasible(),
        small_tree_layout(),
        small_dag_layout(),
        small_bipartite_layout(),
        label_placement(),
        port_side_assignment(),
        orthogonal_routing_around_obstacle(),
        compound_containment(),
        swimlane_assignment(),
        pinned_incremental_layout(),
        current_layout_preservation(),
    ]
}

pub fn box_non_overlap_infeasible() -> DiagramLayoutFixture {
    fixture(
        "box-non-overlap/infeasible-overlap",
        DiagramLayoutFamily::BoxNonOverlap,
        vec![
            item("node:a", vec![node("fixed", Rect::new(0, 0, 20, 20), 0)]),
            item(
                "node:b",
                vec![node("overlap", Rect::new(10, 10, 20, 20), 0)],
            ),
        ],
        vec![hard("node:a", "fixed", "node:b", "overlap")],
        CpSolveStatus::Infeasible,
        vec![],
    )
}

fn box_non_overlap_optimization() -> DiagramLayoutFixture {
    fixture(
        "box-non-overlap/two-node-placement",
        DiagramLayoutFamily::BoxNonOverlap,
        vec![
            item("node:a", vec![node("fixed", Rect::new(0, 0, 20, 20), 0)]),
            item(
                "node:b",
                vec![
                    node("overlap", Rect::new(10, 10, 20, 20), 0),
                    node("separated", Rect::new(24, 0, 20, 20), 3),
                ],
            ),
        ],
        vec![hard("node:a", "fixed", "node:b", "overlap")],
        CpSolveStatus::Optimal,
        vec![("node:a", "fixed"), ("node:b", "separated")],
    )
}

fn small_tree_layout() -> DiagramLayoutFixture {
    fixture(
        "small-tree/root-two-children",
        DiagramLayoutFamily::SmallTree,
        vec![
            item("root", vec![node("top", Rect::new(40, 0, 20, 20), 0)]),
            item(
                "child:left",
                vec![node("left", Rect::new(10, 40, 20, 20), 1)],
            ),
            item(
                "child:right",
                vec![node("right", Rect::new(70, 40, 20, 20), 1)],
            ),
        ],
        vec![],
        CpSolveStatus::Optimal,
        vec![
            ("root", "top"),
            ("child:left", "left"),
            ("child:right", "right"),
        ],
    )
}

fn small_dag_layout() -> DiagramLayoutFixture {
    fixture(
        "small-dag/source-mid-sink",
        DiagramLayoutFamily::SmallDag,
        vec![
            item("source", vec![node("west", Rect::new(0, 20, 20, 20), 0)]),
            item("mid", vec![node("center", Rect::new(40, 20, 20, 20), 2)]),
            item("sink", vec![node("east", Rect::new(80, 20, 20, 20), 0)]),
        ],
        vec![],
        CpSolveStatus::Optimal,
        vec![("source", "west"), ("mid", "center"), ("sink", "east")],
    )
}

fn small_bipartite_layout() -> DiagramLayoutFixture {
    fixture(
        "small-bipartite/two-by-two",
        DiagramLayoutFamily::SmallBipartite,
        vec![
            item("left:1", vec![node("upper", Rect::new(0, 0, 18, 18), 0)]),
            item("left:2", vec![node("lower", Rect::new(0, 50, 18, 18), 0)]),
            item("right:1", vec![node("upper", Rect::new(80, 0, 18, 18), 0)]),
            item("right:2", vec![node("lower", Rect::new(80, 50, 18, 18), 0)]),
        ],
        vec![],
        CpSolveStatus::Optimal,
        vec![
            ("left:1", "upper"),
            ("left:2", "lower"),
            ("right:1", "upper"),
            ("right:2", "lower"),
        ],
    )
}

fn label_placement() -> DiagramLayoutFixture {
    fixture(
        "label-placement/non-overlap",
        DiagramLayoutFamily::LabelPlacement,
        vec![
            item("node:a", vec![node("fixed", Rect::new(0, 0, 20, 20), 0)]),
            item(
                "label:a",
                vec![label("top", "node:a", Rect::new(0, 22, 30, 10), 0)],
            ),
            item(
                "label:b",
                vec![
                    label("overlap", "node:a", Rect::new(10, 22, 30, 10), 0),
                    label("bottom", "node:a", Rect::new(0, 36, 30, 10), 2),
                ],
            ),
        ],
        vec![hard("label:a", "top", "label:b", "overlap")],
        CpSolveStatus::Optimal,
        vec![
            ("node:a", "fixed"),
            ("label:a", "top"),
            ("label:b", "bottom"),
        ],
    )
}

fn port_side_assignment() -> DiagramLayoutFixture {
    fixture(
        "port-side-assignment/preferred-side",
        DiagramLayoutFamily::PortSideAssignment,
        vec![
            item("node:a", vec![node("fixed", Rect::new(10, 10, 20, 20), 0)]),
            item(
                "port:a",
                vec![
                    preferred_port(
                        "right",
                        "node:a",
                        PortSide::Right,
                        Point::new(30, 20),
                        PortSide::Right,
                        0,
                    ),
                    preferred_port(
                        "top",
                        "node:a",
                        PortSide::Top,
                        Point::new(20, 10),
                        PortSide::Right,
                        4,
                    ),
                    preferred_port(
                        "bottom",
                        "node:a",
                        PortSide::Bottom,
                        Point::new(20, 30),
                        PortSide::Right,
                        5,
                    ),
                    preferred_port(
                        "bad-point",
                        "node:a",
                        PortSide::Left,
                        Point::new(25, 25),
                        PortSide::Right,
                        9,
                    ),
                ],
            ),
        ],
        vec![],
        CpSolveStatus::Optimal,
        vec![("node:a", "fixed"), ("port:a", "right")],
    )
}

fn orthogonal_routing_around_obstacle() -> DiagramLayoutFixture {
    fixture(
        "orthogonal-routing/avoid-obstacle",
        DiagramLayoutFamily::OrthogonalRoutingAroundObstacles,
        vec![
            item("source", vec![node("west", Rect::new(0, 0, 20, 20), 0)]),
            item("target", vec![node("east", Rect::new(80, 0, 20, 20), 0)]),
            item(
                "obstacle",
                vec![node("middle", Rect::new(45, 0, 10, 20), 0)],
            ),
            item(
                "source:out",
                vec![port(
                    "right",
                    "source",
                    PortSide::Right,
                    Point::new(20, 10),
                    0,
                )],
            ),
            item(
                "target:in",
                vec![port(
                    "left",
                    "target",
                    PortSide::Left,
                    Point::new(80, 10),
                    0,
                )],
            ),
            item(
                "edge:source-target",
                vec![
                    route(
                        "direct",
                        vec![Segment::new(Point::new(20, 10), Point::new(80, 10))],
                        Rect::new(48, 5, 4, 10),
                        0,
                    ),
                    route(
                        "detour",
                        vec![
                            Segment::new(Point::new(20, 10), Point::new(20, 30)),
                            Segment::new(Point::new(20, 30), Point::new(80, 30)),
                            Segment::new(Point::new(80, 30), Point::new(80, 10)),
                        ],
                        Rect::new(48, 25, 4, 10),
                        5,
                    ),
                ],
            ),
        ],
        vec![hard("obstacle", "middle", "edge:source-target", "direct")],
        CpSolveStatus::Optimal,
        vec![
            ("source", "west"),
            ("target", "east"),
            ("obstacle", "middle"),
            ("source:out", "right"),
            ("target:in", "left"),
            ("edge:source-target", "detour"),
        ],
    )
}

fn compound_containment() -> DiagramLayoutFixture {
    fixture(
        "compound-node/contains-child",
        DiagramLayoutFamily::CompoundContainment,
        vec![
            item(
                "compound:group",
                vec![compound(
                    "container",
                    Rect::new(0, 0, 70, 50),
                    vec!["child"],
                )],
            ),
            item(
                "child",
                vec![
                    node("inside", Rect::new(10, 10, 20, 20), 0),
                    node("outside", Rect::new(80, 10, 20, 20), 1),
                ],
            ),
        ],
        vec![hard("compound:group", "container", "child", "outside")],
        CpSolveStatus::Optimal,
        vec![("compound:group", "container"), ("child", "inside")],
    )
}

fn swimlane_assignment() -> DiagramLayoutFixture {
    fixture(
        "swimlane/member-in-lane",
        DiagramLayoutFamily::SwimlaneAssignment,
        vec![
            item(
                "task",
                vec![
                    node("lane-a", Rect::new(10, 10, 20, 20), 0),
                    node("lane-b", Rect::new(70, 10, 20, 20), 1),
                ],
            ),
            item(
                "lane:a",
                vec![swimlane(
                    "contains-task",
                    "task",
                    "lane-a",
                    Rect::new(0, 0, 50, 50),
                )],
            ),
        ],
        vec![hard("task", "lane-b", "lane:a", "contains-task")],
        CpSolveStatus::Optimal,
        vec![("task", "lane-a"), ("lane:a", "contains-task")],
    )
}

fn pinned_incremental_layout() -> DiagramLayoutFixture {
    fixture(
        "incremental-layout/pinned-node",
        DiagramLayoutFamily::PinnedIncrementalLayout,
        vec![item(
            "pinned",
            vec![
                pinned_node(
                    "unchanged",
                    Rect::new(10, 10, 20, 20),
                    Rect::new(10, 10, 20, 20),
                    0,
                ),
                pinned_node(
                    "moved",
                    Rect::new(30, 10, 20, 20),
                    Rect::new(10, 10, 20, 20),
                    8,
                ),
            ],
        )],
        vec![],
        CpSolveStatus::Optimal,
        vec![("pinned", "unchanged")],
    )
}

fn current_layout_preservation() -> DiagramLayoutFixture {
    fixture(
        "current-layout-preservation/stability",
        DiagramLayoutFamily::CurrentLayoutPreservation,
        vec![item(
            "node:stable",
            vec![
                preserved_node(
                    "current",
                    Rect::new(20, 20, 20, 20),
                    Rect::new(20, 20, 20, 20),
                    0,
                ),
                preserved_node(
                    "shifted",
                    Rect::new(60, 20, 20, 20),
                    Rect::new(20, 20, 20, 20),
                    6,
                ),
            ],
        )],
        vec![],
        CpSolveStatus::Optimal,
        vec![("node:stable", "current")],
    )
}

fn fixture(
    id: &'static str,
    family: DiagramLayoutFamily,
    items: Vec<DiagramItem>,
    hard_conflicts: Vec<DiagramHardConflict>,
    expected_status: CpSolveStatus,
    expected_selection: Vec<(&'static str, &'static str)>,
) -> DiagramLayoutFixture {
    DiagramLayoutFixture {
        id,
        family,
        page: Rect::new(0, 0, 120, 80),
        items,
        hard_conflicts,
        expected_status,
        expected_selection,
        staged_rows: public_rows(),
        baseline_hooks: baseline_hooks(),
        downstream_handoff: downstream_handoff(),
    }
}

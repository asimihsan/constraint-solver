// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Complete optional-field shapes for the five protocol fixture variants.

use crate::protocol::{ProtocolError, StudyFixture};

#[derive(Debug, Eq, PartialEq)]
pub(super) struct OptionalShape<'fixture> {
    order: Option<u16>,
    colors: Option<u16>,
    edge_probability_percent: Option<u8>,
    lanes: Option<u8>,
    variables_per_lane: Option<u8>,
    width: Option<u8>,
    height: Option<u8>,
    gap: Option<u8>,
    stride: Option<u8>,
    separation: Option<&'fixture str>,
    start_fork: Option<&'fixture str>,
    start_seed_source: Option<&'fixture str>,
    instance_seed_source: Option<&'fixture str>,
    late_acceptance_history: Option<u16>,
    target_violations: Option<u16>,
}

impl<'fixture> From<&'fixture StudyFixture> for OptionalShape<'fixture> {
    fn from(fixture: &'fixture StudyFixture) -> Self {
        Self {
            order: fixture.order,
            colors: fixture.colors,
            edge_probability_percent: fixture.edge_probability_percent,
            lanes: fixture.lanes,
            variables_per_lane: fixture.variables_per_lane,
            width: fixture.width,
            height: fixture.height,
            gap: fixture.gap,
            stride: fixture.stride,
            separation: fixture.separation.as_deref(),
            start_fork: fixture.start_fork.as_deref(),
            start_seed_source: fixture.start_seed_source.as_deref(),
            instance_seed_source: fixture.instance_seed_source.as_deref(),
            late_acceptance_history: fixture.late_acceptance_history,
            target_violations: fixture.target_violations,
        }
    }
}

pub(super) fn expected_optional_shape(id: &str) -> Result<OptionalShape<'static>, ProtocolError> {
    let shape = match id {
        "q5" => OptionalShape {
            order: Some(5),
            colors: Some(5),
            target_violations: Some(0),
            ..OptionalShape::empty()
        },
        "sparse-er-24" => OptionalShape {
            order: Some(24),
            colors: Some(5),
            edge_probability_percent: Some(25),
            instance_seed_source: Some("sparse_graph_instance_seeds"),
            target_violations: Some(0),
            ..OptionalShape::empty()
        },
        "declared-nqueens-16" => OptionalShape {
            order: Some(16),
            start_fork: Some("initial-assignment"),
            start_seed_source: Some("nqueens_start_seeds"),
            target_violations: Some(0),
            ..OptionalShape::empty()
        },
        "clustered-rectangles" => OptionalShape {
            order: Some(12),
            lanes: Some(2),
            variables_per_lane: Some(6),
            width: Some(4),
            height: Some(4),
            gap: Some(2),
            stride: Some(6),
            separation: Some("vertical-disjoint"),
            target_violations: Some(0),
            ..OptionalShape::empty()
        },
        "two-week" => OptionalShape {
            start_fork: Some("initial-assignment"),
            start_seed_source: Some("scheduling_start_seeds"),
            late_acceptance_history: Some(50),
            ..OptionalShape::empty()
        },
        _ => {
            return Err(ProtocolError::Mismatch {
                field: "fixtures.ids",
            });
        }
    };
    Ok(shape)
}

impl OptionalShape<'static> {
    const fn empty() -> Self {
        Self {
            order: None,
            colors: None,
            edge_probability_percent: None,
            lanes: None,
            variables_per_lane: None,
            width: None,
            height: None,
            gap: None,
            stride: None,
            separation: None,
            start_fork: None,
            start_seed_source: None,
            instance_seed_source: None,
            late_acceptance_history: None,
            target_violations: None,
        }
    }
}

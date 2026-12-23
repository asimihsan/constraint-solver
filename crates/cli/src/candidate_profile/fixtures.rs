// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Small, cost-free candidate-selection fixtures used by the profile catalog.

use constraint_solver_core::{CandidateRef, ModelBuilder, ModelIr};

use super::ProfileError;

pub(super) fn sparse_model() -> Result<ModelIr, ProfileError> {
    let mut builder = ModelBuilder::new("profile-sparse-sat");
    add_items(&mut builder, 10, 3);
    for item in 0..9 {
        builder.add_forbidden_pair(candidate(item, 0), candidate(item + 1, 0));
    }
    finish(builder)
}

pub(super) fn dense_model() -> Result<ModelIr, ProfileError> {
    let mut builder = ModelBuilder::new("profile-dense-sat");
    add_items(&mut builder, 8, 3);
    for left in 0..8 {
        for right in (left + 1)..8 {
            for candidate_index in 0..2 {
                builder.add_forbidden_pair(
                    candidate(left, candidate_index),
                    candidate(right, candidate_index),
                );
            }
        }
    }
    finish(builder)
}

pub(super) fn singleton_cascade_model() -> Result<ModelIr, ProfileError> {
    let mut builder = ModelBuilder::new("profile-singleton-cascade-sat");
    builder.add_choice_item("item-00", ["candidate-00"]);
    builder.add_exact_one("item-00");
    for item in 1..10 {
        let item_id = format!("item-{item:02}");
        builder.add_choice_item(item_id.as_str(), ["candidate-00", "candidate-01"]);
        builder.add_exact_one(item_id.as_str());
        let predecessor_candidate = usize::from(item != 1);
        builder.add_forbidden_pair(
            candidate(item - 1, predecessor_candidate),
            candidate(item, 0),
        );
    }
    finish(builder)
}

pub(super) fn singleton_conflict_model() -> Result<ModelIr, ProfileError> {
    let mut builder = ModelBuilder::new("profile-singleton-conflict-unsat");
    for item in 0_usize..8_usize {
        let item_id = format!("item-{item:02}");
        builder.add_choice_item(item_id.as_str(), ["candidate-00"]);
        builder.add_exact_one(item_id.as_str());
    }
    for left in 0..8 {
        for right in (left + 1)..8 {
            builder.add_forbidden_pair(candidate(left, 0), candidate(right, 0));
        }
    }
    finish(builder)
}

pub(super) fn graph_coloring_model(
    name: &'static str,
    vertex_count: usize,
    color_count: usize,
    clique: bool,
) -> Result<ModelIr, ProfileError> {
    let mut builder = ModelBuilder::new(name);
    for vertex in 0..vertex_count {
        let item_id = format!("vertex-{vertex:02}");
        let colors = (0..color_count).map(|color| format!("color-{color:02}"));
        builder.add_choice_item(item_id.as_str(), colors);
        builder.add_exact_one(item_id.as_str());
    }
    let edges = if clique {
        (0..vertex_count)
            .flat_map(|left| ((left + 1)..vertex_count).map(move |right| (left, right)))
            .collect::<Vec<_>>()
    } else {
        (0..vertex_count)
            .map(|vertex| {
                let next = if vertex + 1 == vertex_count {
                    0
                } else {
                    vertex + 1
                };
                (vertex, next)
            })
            .collect::<Vec<_>>()
    };
    for (left, right) in edges {
        for color in 0..color_count {
            builder.add_forbidden_pair(
                CandidateRef::new(format!("vertex-{left:02}"), format!("color-{color:02}")),
                CandidateRef::new(format!("vertex-{right:02}"), format!("color-{color:02}")),
            );
        }
    }
    finish(builder)
}

pub(super) fn late_unsat_model() -> Result<ModelIr, ProfileError> {
    // A three-vertex, two-color clique is the smallest graph-coloring
    // contradiction that requires searching beyond the first branch.
    graph_coloring_model("profile-late-unsat", 3, 2, true)
}

pub(super) fn disconnected_pool_model() -> Result<ModelIr, ProfileError> {
    let mut builder = ModelBuilder::new("profile-disconnected-pool-sat");
    for item in ["left-a", "left-b", "right-a", "right-b"] {
        builder
            .add_choice_item(item, ["red", "blue"])
            .add_exact_one(item);
    }
    builder
        .add_forbidden_pair(
            CandidateRef::new("left-a", "red"),
            CandidateRef::new("left-b", "red"),
        )
        .add_forbidden_pair(
            CandidateRef::new("right-a", "red"),
            CandidateRef::new("right-b", "red"),
        );
    finish(builder)
}

fn add_items(builder: &mut ModelBuilder, count: usize, candidate_count: usize) {
    for item in 0..count {
        let item_id = format!("item-{item:02}");
        let candidates = (0..candidate_count).map(|index| format!("candidate-{index:02}"));
        builder.add_choice_item(item_id.as_str(), candidates);
        builder.add_exact_one(item_id.as_str());
    }
}

fn candidate(item: usize, candidate: usize) -> CandidateRef {
    CandidateRef::new(
        format!("item-{item:02}"),
        format!("candidate-{candidate:02}"),
    )
}

fn finish(builder: ModelBuilder) -> Result<ModelIr, ProfileError> {
    builder
        .finish()
        .map_err(|error| ProfileError::InvalidModel(format!("{error:?}")))
}

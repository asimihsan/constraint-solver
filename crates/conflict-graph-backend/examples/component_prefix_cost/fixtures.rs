// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Canonical component-merge comparison fixtures.

use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem, EntityId,
};

#[expect(
    clippy::redundant_pub_crate,
    reason = "the private fixture loader is shared only with its example"
)]
pub(super) fn load(name: &str) -> Result<CandidateSelectionProblem, String> {
    let problem = match name {
        "interleaved" => interleaved(name, false),
        "connected" => interleaved(name, true),
        "costly-successor" => costly_successor(name),
        "late-unsat" => late_unsat(name),
        path => {
            let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
            serde_json::from_slice(&bytes).map_err(|error| error.to_string())?
        }
    };
    Ok(problem)
}

fn item(id: impl Into<EntityId>, width: usize) -> CandidateSelectionItem {
    CandidateSelectionItem::new(
        id,
        (0..width)
            .map(|value| CandidateSelectionCandidate::new(format!("c{value}")))
            .collect(),
    )
}

fn edge(left: &str, left_value: usize, right: &str, right_value: usize) -> CandidateConflict {
    CandidateConflict::new(
        CandidateRef::new(left, format!("c{left_value}")),
        CandidateRef::new(right, format!("c{right_value}")),
    )
}

fn interleaved(name: &str, connected: bool) -> CandidateSelectionProblem {
    let ids = (0_usize..16)
        .map(|index| format!("i{index:02}"))
        .collect::<Vec<_>>();
    let mut problem =
        CandidateSelectionProblem::new(name).with_items(ids.iter().map(|id| item(id.as_str(), 3)));
    for index in 0..8 {
        problem = problem.with_conflict(edge(&ids[index], 1, &ids[index + 8], 2));
        if connected && index > 0 {
            problem = problem.with_conflict(edge(&ids[index - 1], 2, &ids[index], 2));
        }
    }
    problem
}

fn odd_cycle(mut problem: CandidateSelectionProblem, ids: &[String]) -> CandidateSelectionProblem {
    for (left, right) in ids.iter().zip(ids.iter().cycle().skip(1)) {
        problem = problem
            .with_conflict(edge(left, 0, right, 0))
            .with_conflict(edge(left, 1, right, 1));
    }
    problem
}

fn costly_successor(name: &str) -> CandidateSelectionProblem {
    let cycle = (0_usize..33)
        .map(|index| format!("z{index:02}"))
        .collect::<Vec<_>>();
    let mut problem = odd_cycle(
        CandidateSelectionProblem::new(name)
            .with_item(item("a", 2))
            .with_items((0_usize..6).map(|index| item(format!("b{index}"), 3)))
            .with_items(cycle.iter().map(|id| item(id.as_str(), 3))),
        &cycle,
    );
    for id in cycle {
        problem = problem
            .with_conflict(edge("a", 0, &id, 0))
            .with_conflict(edge("a", 0, &id, 1))
            .with_conflict(edge("a", 1, &id, 2));
    }
    problem
}

fn late_unsat(name: &str) -> CandidateSelectionProblem {
    let cycle = (0_usize..5)
        .map(|index| format!("z{index}"))
        .collect::<Vec<_>>();
    odd_cycle(
        CandidateSelectionProblem::new(name)
            .with_items((0_usize..10).map(|index| item(format!("a{index}"), 2)))
            .with_items(cycle.iter().map(|id| item(id.as_str(), 2))),
        &cycle,
    )
}

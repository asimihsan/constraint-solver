// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Anchored three-variable escape witness and `RelatedWalk` replay KAT.

#![allow(
    clippy::expect_used,
    reason = "KAT scaffolding fails loudly when its fixed witness is invalid"
)]

use std::num::NonZeroUsize;

use constraint_solver_example_lns_selector_study::fixtures::rectangles::{
    ClusteredRectangles, Position,
};
use constraint_solver_lns::{
    DestroySize, DeterministicRng, RelatedVariables as _, RelatedWalk, ReproducibleRng as _,
    RunSetupEvaluation, SelectFreed, VariableId, VariableSelectionWorkspace,
    with_selected_variables,
};

fn destroy_two() -> DestroySize {
    DestroySize::new(NonZeroUsize::new(2).expect("the KAT destroy size is nonzero"))
}

fn relationship_stream(
    problem: &ClusteredRectangles,
    variable: VariableId,
) -> Vec<(VariableId, u32)> {
    let mut related = Vec::new();
    problem.related(variable, &mut related);
    related
}

fn is_feasible(problem: &ClusteredRectangles, state: &[Position]) -> bool {
    problem.evaluate(state).conflicts().is_empty()
}

#[test]
fn freezing_unconflicted_variable_two_makes_escape_impossible() {
    let problem = ClusteredRectangles::anchored_three();
    let start = problem.start();
    let evaluation = problem.evaluate(&start);
    let scopes: Vec<Vec<VariableId>> = evaluation
        .conflicts()
        .conflicts()
        .iter()
        .map(|conflict| conflict.scope().to_vec())
        .collect();
    assert_eq!(
        scopes,
        vec![vec![VariableId(0), VariableId(1)]],
        "the anchored state violates exactly hard pair 0-1"
    );
    assert_eq!(
        evaluation.conflicts().incidence(VariableId(2)),
        0,
        "variable 2 is unconflicted in the anchored state"
    );
    assert_eq!(
        relationship_stream(&problem, VariableId(0)),
        vec![(VariableId(1), 2)],
        "variable 0 has one binary structural neighbour"
    );
    assert_eq!(
        relationship_stream(&problem, VariableId(1)),
        vec![(VariableId(0), 2), (VariableId(2), 2)],
        "variable 1 is the middle of the static path"
    );
    assert_eq!(
        relationship_stream(&problem, VariableId(2)),
        vec![(VariableId(1), 2)],
        "variable 2 is statically reachable despite being unconflicted"
    );

    let frozen_two = start[2];
    let mut feasible_while_frozen = Vec::new();
    for first in &problem.domains()[0] {
        for second in &problem.domains()[1] {
            let state = vec![*first, *second, frozen_two];
            if is_feasible(&problem, &state) {
                feasible_while_frozen.push(state);
            }
        }
    }
    assert!(
        feasible_while_frozen.is_empty(),
        "exhausting every menu assignment while variable 2 is frozen must find no repair"
    );

    let mut all_feasible = Vec::new();
    for first in &problem.domains()[0] {
        for second in &problem.domains()[1] {
            for third in &problem.domains()[2] {
                let state = vec![*first, *second, *third];
                if is_feasible(&problem, &state) {
                    all_feasible.push(state);
                }
            }
        }
    }
    assert_eq!(
        all_feasible,
        vec![vec![(0_i32, 0_i32), (6_i32, 0_i32), (12_i32, 0_i32)]],
        "the exhaustive full-menu oracle has one escape, requiring variables 1 then 2"
    );
}

#[test]
fn related_walk_replays_the_required_ordered_pair() {
    let problem = ClusteredRectangles::anchored_three();
    let current = RunSetupEvaluation::evaluate(&problem, problem.start())
        .into_parts()
        .0;
    let first_matching = (0..256_u64).find_map(|seed| {
        let mut rng = DeterministicRng::with_stream(seed, "selector-study/rectangle-escape-v1");
        let mut scratch = VariableSelectionWorkspace::new(<RelatedWalk as SelectFreed<
            ClusteredRectangles,
        >>::new_workspace(&RelatedWalk));
        let freed = with_selected_variables(
            &problem,
            &current,
            &RelatedWalk,
            destroy_two(),
            &mut scratch,
            &mut rng,
            |selection, _rng| selection.ids().collect::<Vec<_>>(),
        );
        (freed == [VariableId(1), VariableId(2)]).then(|| (seed, rng.evidence()))
    });

    let (first_seed, evidence) =
        first_matching.expect("the bounded enumeration must find the required ordered pair");
    assert_eq!(first_seed, 3, "the first matching replay seed is pinned");
    assert_eq!(
        evidence.seed, 3,
        "the replay evidence carries the pinned seed"
    );
    assert_eq!(
        evidence.stream_id.as_str(),
        "selector-study/rectangle-escape-v1",
        "the replay evidence carries the pinned stream"
    );
    assert_eq!(evidence.draws, 3, "the replay draw count is pinned");
}

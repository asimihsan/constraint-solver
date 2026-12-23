// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Fixed known-answer contracts for incidence-weighted selection.
//!
//! Generated invariants live in `incidence_weighted_properties`; these pins
//! retain one measured replay witness for the positive-floor study arm.

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_lns::{
    CspProblem, DestroySize, DeterministicRng, IncidenceWeighted, ReproducibleRng as _,
    RunSetupEvaluation, SelectFreed, VariableId, VariableSelectionWorkspace,
    with_selected_variables,
};

#[test]
fn floor_one_reaches_an_unconflicted_variable_with_exact_replay_evidence() {
    let mut problem = CspProblem::new();
    let variables = problem.variables(3, vec![0_u8, 1]);
    problem.constraint(
        vec![variables[0], variables[1]],
        |values| matches!(values, [left, right] if left != right),
    );
    let current = RunSetupEvaluation::evaluate(&problem, vec![0_u8, 0, 0])
        .into_parts()
        .0;
    let selector = IncidenceWeighted::with_floor(NonZeroU64::MIN);
    let mut rng = DeterministicRng::with_stream(0, "incidence-weighted-v1/incidence-weighted-kat");
    let mut scratch = VariableSelectionWorkspace::new(<IncidenceWeighted as SelectFreed<
        CspProblem<u8>,
    >>::new_workspace(&selector));
    let freed = with_selected_variables(
        &problem,
        &current,
        &selector,
        DestroySize::new(NonZeroUsize::MIN),
        &mut scratch,
        &mut rng,
        |selection, _rng| selection.ids().collect::<Vec<_>>(),
    );

    assert_eq!(freed, [VariableId(2)]);
    let evidence = rng.evidence();
    assert_eq!(
        evidence.algorithm.label(),
        "constraint-solver-pcg64dxsm-blake3-v2"
    );
    assert_eq!(evidence.seed, 0);
    assert_eq!(
        evidence.stream_id.as_str(),
        "incidence-weighted-v1/incidence-weighted-kat"
    );
    assert_eq!(evidence.draws, 1);
}

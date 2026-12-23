// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Known-answer integration check for the shared exact weighted sampler.
//!
//! This is a fixed integration contract, not a law: weighted arithmetic and
//! distribution laws remain tested in the `deterministic-rng` workspace.

use constraint_solver_lns::{
    DeterministicRng, ReproducibleRng as _, WeightedSampleExt as _, WeightedSamplingWorkspace,
};

#[test]
fn shared_weighted_sampler_is_available_and_replays() {
    let weights = [1_u128, 2, 3];
    let mut rng = DeterministicRng::with_stream(1, "weighted-sampling-v1:weighted-kat");
    let mut workspace = WeightedSamplingWorkspace::default();
    let selected = weights
        .sample_weighted_indices_without_replacement_with_workspace(2, &mut rng, &mut workspace)
        .expect("positive weights can satisfy the request");
    assert_eq!(selected, [1, 2]);
    assert_eq!(rng.draws(), 2);
}

// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Core facade for the shared deterministic RNG authority.

pub use deterministic_rng::{
    CombinationSampleExt, DeterministicRng, Pcg64DxsmInitParameters, ReplayEvidenceError,
    ReproducibleRng, Reservoir, ReservoirSampleExt, Rng, RngAlgorithm, RngEvidence, RngStreamId,
    RngStreamLabel, SampledCombinations, ShuffleRngExt, WeightedSampleExt, WeightedSamplingError,
    WeightedSamplingWorkspace, all_singles_then_sampled_combinations, decimal_serde,
    derive_pcg64dxsm_state,
};

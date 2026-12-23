// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared deterministic-RNG declarations within the frozen-surface authority.

use constraint_solver_lns::{
    DeterministicRng, ReplayEvidenceError, ReproducibleRng, RngEvidence, RngStreamLabel,
};
use deterministic_rng::{
    Pcg64DxsmInitParameters, RngAlgorithm, RngStreamId, derive_pcg64dxsm_state,
};

/// The shared deterministic RNG contract is part of the consumer-facing
/// surface even though the LNS kernel only stores its concrete stream type.
/// Every trait method and replay type is named here so an upstream API drift
/// fails this conformance file at the boundary where it matters.
fn frozen_reproducible_rng_trait<R: ReproducibleRng>(rng: &mut R) {
    let _: RngAlgorithm = rng.algorithm();
    let _: u64 = rng.seed();
    let _: &RngStreamId = rng.stream_id();
    let _: u128 = rng.draws();
    let _: R = rng.fork(RngStreamLabel::new("surface-child"));
    rng.advance(0);
    let _: RngEvidence = rng.evidence();
    let _: bool = rng.next_bool();
    let _: Option<usize> = rng.choose_index(1);
    let _: Option<u64> = rng.choose_u64_below(1);
    let _: Option<u128> = rng.choose_u128_below(1);
    let _: u32 = rng.next_u32();
    let _: u64 = rng.next_u64();
    let mut bytes = [0_u8; 1];
    rng.fill_bytes(&mut bytes);
}

/// The concrete shared RNG and every public derivation/replay type remain
/// constructible through the exact feature set consumed by this workspace.
pub(crate) fn frozen_reproducible_rng_surface() {
    let stream_id = RngStreamId::new("surface");
    let parameters: Pcg64DxsmInitParameters = derive_pcg64dxsm_state(0, &stream_id);
    let _: u128 = parameters.state_seed;
    let _: u128 = parameters.stream_selector;

    let mut rng = DeterministicRng::with_stream(0, RngStreamLabel::new("surface"));
    frozen_reproducible_rng_trait(&mut rng);
    let evidence = rng.evidence();
    let _: Result<DeterministicRng, ReplayEvidenceError> =
        DeterministicRng::from_stream_id(0, evidence.stream_id.clone());
    let _: Result<DeterministicRng, ReplayEvidenceError> =
        DeterministicRng::from_evidence(&evidence);
}

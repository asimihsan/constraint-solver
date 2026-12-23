// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! A direct consumer and the solver facade share one deterministic RNG type.

#[test]
fn directly_imported_rng_crosses_the_solver_public_facade() {
    let mut direct = deterministic_rng_final::DeterministicRng::new(17);
    let expected = deterministic_rng_final::Rng::next_u64(&mut direct);
    #[expect(
        clippy::redundant_type_annotations,
        reason = "the annotation proves the direct caller and solver expose one RNG type"
    )]
    let mut through_solver: constraint_solver_core::DeterministicRng =
        deterministic_rng_final::DeterministicRng::new(17);
    assert_eq!(
        constraint_solver_core::Rng::next_u64(&mut through_solver),
        expected,
        "the solver facade must share the direct consumer's RNG type and stream"
    );
}

// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::expect_used,
    reason = "Integration tests should fail loudly when the frozen kernel breaks."
)]

//! Known-answer tests freezing the `I64F64` `ln` kernel's output bits.
//!
//! Every vector below is hard-coded on purpose: these tests exist to detect
//! drift in the versioned `dirichlet-ts/v1` output contract, for example from a
//! `fixed` dependency update, a term-count change, or a well-meant "precision
//! improvement" to the atanh series.
//!
//! **If any vector below moves, you are breaking `dirichlet-ts/v1`. Stop.** The
//! scheme label must be bumped and every downstream golden re-pinned — do not
//! re-record these numbers to make a red test green. That is the whole point of
//! the file.
//!
//! These live here, beside the kernel, rather than only in
//! `constraint-solver-core`'s sampler known-answer tests, because an editor of
//! this crate will naturally run `cargo test -p constraint-solver-fixed-point`
//! and must get a red build from that command alone — not a green one that
//! defers the real check to a crate they were not thinking about.
//!
//! The expected values were derived from an independent arbitrary-precision
//! reimplementation of the range reduction and atanh series, not copied from
//! this crate's output, and cross-checked against `f64::ln` to within the
//! series' documented accuracy.

use constraint_solver_fixed_point::{Fx, LN2_RAW_F64, ONE_RAW};

/// `(raw_input, expected_raw_ln)` — frozen. See the module docs before touching.
///
/// The inputs are mantissa-range values that exercise the atanh series itself,
/// not just the `k * LN2` reconstruction that exact powers of two reduce to.
const LN_VECTORS: &[(i128, i128)] = &[
    (3 * ONE_RAW, 20_265_819_725_292_939_628),   // ln(3)
    (5 * ONE_RAW, 29_688_889_273_197_213_350),   // ln(5)
    (7 * ONE_RAW, 35_895_706_510_057_370_936),   // ln(7)
    (10 * ONE_RAW, 42_475_197_918_399_869_010),  // ln(10)
    (100 * ONE_RAW, 84_950_395_836_799_738_026), // ln(100)
    (ONE_RAW + (ONE_RAW >> 1_u32), 7_479_511_080_090_283_968), // ln(1.5)
    (2 * ONE_RAW - 1, 12_786_308_645_202_655_646), // ln(2 - 1ulp)
];

#[test]
fn ln_output_bits_are_frozen() {
    for &(input, expected) in LN_VECTORS {
        let actual = Fx::from_bits(input)
            .ln()
            .expect("vector inputs are positive");
        assert_eq!(
            actual.to_bits(),
            expected,
            "ln({input}) drifted: this breaks dirichlet-ts/v1 -- bump the scheme label, \
             do not re-record the vector"
        );
    }
}

/// The exact-reconstruction cases: powers of two reduce to `k * LN2` with the
/// series contributing nothing, so these must land on the constant exactly.
#[test]
fn ln_of_powers_of_two_reconstructs_ln2_exactly() {
    assert_eq!(Fx::one().ln().expect("1 > 0").to_bits(), 0);
    assert_eq!(
        Fx::from_small_int(2).ln().expect("2 > 0").to_bits(),
        LN2_RAW_F64
    );
    assert_eq!(Fx::half().ln().expect("0.5 > 0").to_bits(), -LN2_RAW_F64);
    assert_eq!(
        Fx::from_bits(ONE_RAW >> 20_u32)
            .ln()
            .expect("positive")
            .to_bits(),
        -20_i128 * LN2_RAW_F64
    );
}

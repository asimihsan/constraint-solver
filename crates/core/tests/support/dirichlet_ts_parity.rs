// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared native/browser fixture for the `dirichlet-ts/v1` sampler
//! known-answer parity contract.
//!
//! The sampler is deterministic integer/fixed-point arithmetic, so the exact
//! draw bits, RNG-word consumption, rejection counts, and normal-cache
//! transitions must be bit-identical on native and browser-wasm targets. This
//! fixture runs a frozen sampler script and renders it as canonical JSON bytes
//! (i128 raw samples as decimal strings, JavaScript-safe); the native test
//! insta-snapshots the rendering and the browser test `include_str!`s the same
//! `.snap` and recomputes it live, so equality is a byte-level cross-target
//! proof.

#![allow(
    clippy::expect_used,
    clippy::min_ident_chars,
    dead_code,
    unreachable_pub,
    reason = "shared integration-test support fails loudly on malformed fixtures \
              and uses short sampler-notation names; included by both the native \
              and wasm parity binaries, so some items are unused per target"
)]

use constraint_solver_core::{
    DeterministicRng, DirichletClassParam, DirichletSampler, NormalCacheState, sample_and_select,
};

/// Raw Q64.64 encoding of a positive integer gamma shape `alpha >= 1`.
const fn alpha_raw(alpha: i128) -> i128 {
    alpha << 64_u32
}

/// Seeded stream identical across targets (mirrors the sampler KAT test).
fn rng(stream: &str) -> DeterministicRng {
    DeterministicRng::with_stream(0x1515_1515_1515_1515, stream)
}

const fn cache_label(state: NormalCacheState) -> &'static str {
    match state {
        NormalCacheState::Empty => "empty",
        NormalCacheState::Primed => "primed",
    }
}

/// Canonical JSON bytes of the frozen sampler script: six `Gamma(3)` draws
/// (raw sample bits + normal-cache transition), the terminal counters, and a
/// two-arm selection outcome. Key order and formatting are fixed here so the
/// bytes are identical on every target.
#[must_use]
pub fn canonical_sampler_kat_json() -> Vec<u8> {
    let mut sampler = DirichletSampler::new();
    let mut stream = rng("dirichlet-ts/known-answer/gamma");
    let mut draws = Vec::new();
    for _ in 0_u32..6_u32 {
        let draw = sampler
            .gamma_raw(&mut stream, alpha_raw(3))
            .expect("gamma(3) draws within the rejection cap");
        draws.push((draw.sample_raw, draw.cache_state));
    }
    let words = sampler.words_consumed();
    let polar = sampler.polar_rejections();
    let gamma = sampler.gamma_rejections();
    let primed = sampler.cache_primed();

    // Two-arm selection known-answer: arm A concentrated on the high-utility
    // class, arm B on the low, so A must win under a fixed seed.
    let mut selection_stream = rng("dirichlet-ts/known-answer/selection");
    let utilities = [120_i64, 50, 10, -8, -20, -10, -30, 0, 0];
    let class_params = |concentrated_class: usize| -> Vec<DirichletClassParam> {
        (0_usize..9_usize)
            .map(|class| DirichletClassParam {
                alpha_raw: alpha_raw(if class == concentrated_class { 20 } else { 1 }),
                utility: utilities[class],
            })
            .collect()
    };
    let arms = vec![class_params(0), class_params(6)];
    let selected = sample_and_select(&mut sampler, &mut selection_stream, &arms)
        .expect("two-arm selection stays within the rejection cap")
        .selected;

    let mut out = String::with_capacity(1024);
    out.push_str("{\"scheme\":\"dirichlet-ts/v1\",\"gamma_alpha3\":[");
    for (index, (sample_raw, cache_state)) in draws.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str("{\"sample_raw\":\"");
        out.push_str(&sample_raw.to_string());
        out.push_str("\",\"cache\":\"");
        out.push_str(cache_label(*cache_state));
        out.push_str("\"}");
    }
    out.push_str("],\"counters\":{\"words_consumed\":\"");
    out.push_str(&words.to_string());
    out.push_str("\",\"polar_rejections\":\"");
    out.push_str(&polar.to_string());
    out.push_str("\",\"gamma_rejections\":\"");
    out.push_str(&gamma.to_string());
    out.push_str("\",\"cache_primed\":");
    out.push_str(if primed { "true" } else { "false" });
    out.push_str("},\"selection\":{\"selected_arm\":\"");
    out.push_str(&selected.to_string());
    out.push_str("\"}}");
    out.into_bytes()
}

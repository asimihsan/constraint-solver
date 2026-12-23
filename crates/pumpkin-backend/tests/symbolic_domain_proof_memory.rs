// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Measured peak-heap evidence for the large symbolic streaming fixture.

#![cfg(not(target_arch = "wasm32"))]
#![expect(clippy::expect_used, reason = "isolated measured-memory fixture")]

use constraint_solver_core::ExhaustiveSymbolicProofChecker;
use constraint_solver_pumpkin_backend::PumpkinSymbolicDomainProofBackend;

#[path = "support/symbolic_streaming.rs"]
mod symbolic_streaming;

use symbolic_streaming::{ProjectFirst, large_request};

#[global_allocator]
static ALLOCATOR: dhat::Alloc = dhat::Alloc;

const MAX_STREAMING_PROOF_HEAP_BYTES: usize = 64 * 1024 * 1024;

#[test]
fn large_streaming_proof_stays_below_measured_peak_heap_ceiling() {
    let request = large_request(false);
    let checker = ExhaustiveSymbolicProofChecker::new(ProjectFirst);
    let profiler = dhat::Profiler::builder().testing().build();

    let (checked, retention) = checker
        .check_stream_with_stats(&PumpkinSymbolicDomainProofBackend, &request, None, u64::MAX)
        .expect("large measured streaming proof");
    let heap = dhat::HeapStats::get();

    assert_eq!(checked.accounting().legal_assignment_count, 4_u64.pow(6));
    assert_eq!(retention.max_assignments_retained, 2);
    assert_eq!(retention.max_projection_fingerprints, 4);
    assert!(
        heap.max_bytes <= MAX_STREAMING_PROOF_HEAP_BYTES,
        "measured peak heap {} exceeds {}",
        heap.max_bytes,
        MAX_STREAMING_PROOF_HEAP_BYTES
    );
    drop(profiler);
}

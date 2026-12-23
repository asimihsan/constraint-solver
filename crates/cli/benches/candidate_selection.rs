// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Statistical timing for the deterministic candidate-selection profile catalog.

#![allow(
    clippy::panic,
    missing_docs,
    reason = "The benchmark must stop if a fixed catalog fixture cannot prepare; Criterion macros also generate public entry points."
)]

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};

use constraint_solver_cli::candidate_profile::{
    CandidateProfileBackend, CandidateProfileCase, CandidateProfileWorkload,
};

fn candidate_selection(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("candidate-selection");
    for case in CandidateProfileCase::ALL {
        for backend in [
            CandidateProfileBackend::Small,
            CandidateProfileBackend::Pumpkin,
            CandidateProfileBackend::ConflictGraph,
        ] {
            let workload = match CandidateProfileWorkload::prepare(case, backend) {
                Ok(workload) => workload,
                Err(error) => panic!("candidate benchmark workload must prepare: {error}"),
            };
            group.bench_function(BenchmarkId::new(case.name(), backend.name()), |bencher| {
                bencher.iter(|| {
                    let result = workload.run(std::num::NonZeroU64::MIN);
                    assert!(result.is_ok(), "candidate benchmark failed: {result:?}");
                    std::hint::black_box(result)
                });
            });
        }
    }
    group.finish();
}

criterion_group!(benches, candidate_selection);
criterion_main!(benches);

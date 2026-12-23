// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-only actual dense-owner operations. Baseline has no such target.

#[path = "../measurement/candidate_fixtures.rs"]
mod candidate_fixtures;
#[path = "../measurement/candidate_support.rs"]
mod candidate_support;

use constraint_solver_core::{DenseComponents, DenseJoin, DensePartition};
use criterion::{BatchSize, Criterion};
use serde::Serialize;
#[derive(Serialize)]
enum FixtureRefusal {
    Partition {
        expected_vertices: u64,
        expected_components: u64,
        actual: DensePartition,
    },
}
use std::hint::black_box;
use candidate_fixtures::Case;
use candidate_support::require;

fn joined(case: Case) -> DenseComponents {
    let mut owner = require(
        DenseComponents::try_new(u64::from(case.items())),
        "dense/new",
    );
    case.links(|left, right| require(owner.join(DenseJoin::new(left, right)), "dense/join"));
    owner
}

fn traverse(partition: &DensePartition) {
    let mut components = 0_u64;
    let mut members = 0_u64;
    for component in partition.components() {
        components += 1;
        for member in component {
            black_box(member);
            members += 1;
        }
    }
    black_box((components, members));
}

fn main() {
    let mut criterion = Criterion::default().configure_from_args();
    let mut joins = Vec::new();
    Case::Chain.links(|left, right| joins.push(DenseJoin::new(left, right)));
    criterion.bench_function("dense/new-plus-drop/isolates-4096", |bencher| {
        bencher.iter(|| {
            let owner = require(DenseComponents::try_new(4096), "dense/new-plus-drop");
            black_box(&owner);
            drop(owner);
        });
    });
    criterion.bench_function("dense/join-chain/chain-4096", |bencher| {
        bencher.iter_batched_ref(
            || require(DenseComponents::try_new(4096), "dense/join/setup"),
            |owner| {
                for join in &joins {
                    require(owner.join(*join), "dense/join-chain");
                }
                black_box(owner);
            },
            BatchSize::PerIteration,
        );
    });
    for case in [Case::Isolates, Case::Chain] {
        let owner = joined(case);
        let partition = owner.partition();
        let expected = if case == Case::Chain { 1 } else { 4096 };
        if partition.vertex_count() != 4096 || partition.component_count() != expected {
            candidate_support::abort(
                &FixtureRefusal::Partition {
                    expected_vertices: 4096,
                    expected_components: expected,
                    actual: partition,
                },
                "dense/fixture",
            );
        }
        criterion.bench_function(&format!("dense/partition/{}", case.name()), |bencher| {
            bencher.iter(|| drop(black_box(owner.partition())));
        });
        criterion.bench_function(
            &format!("partition/components-iterate/{}", case.name()),
            |bencher| {
                bencher.iter(|| traverse(&partition));
            },
        );
    }
    criterion.final_summary();
}

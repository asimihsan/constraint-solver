// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Matched actual index/Shape/convenience calls; no copied connectivity work.

#[path = "../measurement/candidate_fixtures.rs"]
mod candidate_fixtures;
#[path = "../measurement/candidate_support.rs"]
mod candidate_support;

use constraint_solver_core::{
    candidate_selection::backend_index::CandidateSelectionIndex,
    check_candidate_selection_assignment,
};
use criterion::{BatchSize, Criterion};
use std::hint::black_box;
use candidate_fixtures::{Case, Fixture};
use candidate_support::require;

fn main() {
    let mut criterion = Criterion::default().configure_from_args();
    let isolates = Fixture::new(Case::Isolates, false);
    let chain = Fixture::new(Case::Chain, false);
    let active = Fixture::new(Case::Objective, true);
    let inactive = Fixture::new(Case::Objective, false);
    for fixture in [&isolates, &chain, &active, &inactive] {
        require(fixture.check(), "fixture-check");
    }
    construction(&mut criterion, &isolates);
    shapes(&mut criterion, &isolates, &chain);
    scoring(&mut criterion, &active);
    dense_scoring(&mut criterion, &active, "active");
    dense_scoring(&mut criterion, &inactive, "inactive");
    criterion.final_summary();
}

fn construction(criterion: &mut Criterion, fixture: &Fixture) {
    criterion.bench_function("index/new-plus-drop/isolates-4096", |bencher| {
        bencher.iter(|| {
            let index = require(
                CandidateSelectionIndex::new(&fixture.problem),
                "index/new-plus-drop",
            );
            black_box(&index);
            drop(index);
        });
    });
    criterion.bench_function("index/new-constructor-only/isolates-4096", |bencher| {
        bencher.iter_batched(
            || &fixture.problem,
            |problem| {
                require(
                    CandidateSelectionIndex::new(problem),
                    "index/new-constructor-only",
                )
            },
            BatchSize::PerIteration,
        );
    });
    criterion.bench_function("problem/validate/isolates-4096", |bencher| {
        bencher.iter(|| {
            require(fixture.problem.validate(), "problem/validate");
        });
    });
}

fn shapes(criterion: &mut Criterion, isolates: &Fixture, chain: &Fixture) {
    criterion.bench_function("index/shape-first/isolates-4096", |bencher| {
        bencher.iter_batched_ref(
            || {
                require(
                    CandidateSelectionIndex::new(&isolates.problem),
                    "shape-first/setup",
                )
            },
            |index| drop(black_box(index.problem_shape())),
            BatchSize::PerIteration,
        );
    });
    for fixture in [isolates, chain] {
        let index = require(
            CandidateSelectionIndex::new(&fixture.problem),
            "shape-repeat/setup",
        );
        criterion.bench_function(
            &format!("index/shape-repeat/{}", fixture.case.name()),
            |bencher| {
                bencher.iter(|| drop(black_box(index.problem_shape())));
            },
        );
    }
}

fn scoring(criterion: &mut Criterion, fixture: &Fixture) {
    criterion.bench_function("problem/score-assignment/objective-2-active", |bencher| {
        bencher.iter(|| {
            drop(black_box(require(
                fixture.problem.score_assignment(&fixture.assignment),
                "problem/score-assignment",
            )));
        });
    });
    criterion.bench_function("checker/check-assignment/objective-2-active", |bencher| {
        bencher.iter(|| {
            drop(black_box(check_candidate_selection_assignment(
                &fixture.problem,
                &fixture.assignment,
                "fixture",
            )));
        });
    });
    let index = require(
        CandidateSelectionIndex::new(&fixture.problem),
        "index/score/setup",
    );
    criterion.bench_function("index/score-assignment/objective-2-active", |bencher| {
        bencher.iter(|| {
            drop(black_box(require(
                index.score_assignment(&fixture.assignment),
                "index/score-assignment",
            )));
        });
    });
}

fn dense_scoring(criterion: &mut Criterion, fixture: &Fixture, selection: &str) {
    let index = require(
        CandidateSelectionIndex::new(&fixture.problem),
        "dense-score/setup",
    );
    let keys = require(fixture.keys(&index), "dense-score/keys");
    let mut membership = [0; 4];
    let mut generation = 0;
    let mut tuples = Vec::with_capacity(1);
    criterion.bench_function(
        &format!("index/dense-score/objective-2-{selection}"),
        |bencher| {
            bencher.iter(|| {
                let score = require(
                    index.dense_objective_score(
                        &keys,
                        &mut membership,
                        &mut generation,
                        &mut tuples,
                    ),
                    "index/dense-score",
                );
                black_box((
                    score.score(),
                    score.selected(),
                    score.active_tuple_indices(),
                ));
            });
        },
    );
}

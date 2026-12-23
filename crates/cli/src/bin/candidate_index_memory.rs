// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Actual index memory lifecycles. Each invocation is one fresh observation row.

#[path = "../../measurement/candidate_fixtures.rs"]
mod candidate_fixtures;
#[path = "../../measurement/candidate_support.rs"]
mod candidate_support;

#[cfg(not(target_arch = "wasm32"))]
#[global_allocator]
static ALLOCATOR: dhat::Alloc = dhat::Alloc;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::{
        candidate_fixtures::Fixture,
        candidate_support::{
            memory::{Absence, Config, Failure, Observer, Phase, count},
            require,
        },
    };
    use constraint_solver_core::{
        candidate_selection::backend_index::{CandidateKey, CandidateSelectionIndex},
        check_candidate_selection_assignment,
    };
    use std::hint::black_box;

    use serde::Serialize;
    #[derive(Clone, Copy, Debug, Serialize)]
    enum Facts {
        Control {
            completed_queries: u32,
        },
        Validated {
            completed_queries: u32,
        },
        Shape {
            completed_queries: u32,
            items: u64,
            candidates: u64,
            components: u64,
            members: u64,
        },
        Score {
            completed_queries: u32,
            hard: i64,
            cost: i64,
        },
        Checker {
            completed_queries: u32,
            valid: bool,
            failures: u64,
        },
        DenseScore {
            completed_queries: u32,
            score: i128,
            selected: u64,
            active_tuples: u64,
        },
    }

    const ROWS: [&str; 8] = [
        "index/shape/isolates-4096",
        "index/shape/chain-4096",
        "problem/validate/objective-2-active",
        "problem/score/objective-2-active",
        "checker/check/objective-2-active",
        "index/score/objective-2-active",
        "index/dense-score/objective-2-active",
        "index/dense-score/objective-2-inactive",
    ];

    struct Scratch {
        membership: [u32; 4],
        generation: u32,
        tuples: Vec<usize>,
        key_storage: [Option<CandidateKey>; 2],
    }
    #[expect(
        clippy::redundant_pub_crate,
        reason = "Private terminal entrypoint is shared only with the executable root"
    )]
    pub(super) fn main() {
        let config = require(
            Config::parse(std::env::args().skip(1).collect(), &ROWS),
            "index-memory/arguments",
        );
        let fixture = Fixture::new(config.case(), config.active());
        let mut scratch = Scratch {
            membership: [0; 4],
            generation: 0,
            tuples: Vec::with_capacity(1),
            key_storage: [None; 2],
        };
        let mut observer = match Observer::start(&config) {
            Ok(observer) => observer,
            Err(cause) => cause.abort(&config),
        };
        let result = workload(&config, &fixture, &mut scratch, &mut observer);
        if !match observer.finish(&config, result) {
            Ok(completed) => completed,
            Err(cause) => cause.abort(&config),
        } {
            super::candidate_support::exit_rejected();
        }
    }

    fn workload(
        config: &Config,
        fixture: &Fixture,
        scratch: &mut Scratch,
        observer: &mut Observer,
    ) -> Result<Facts, Failure> {
        if config.control {
            black_box(&scratch.key_storage);
            return control(config, observer);
        }
        if config.row.starts_with("problem/") || config.row.starts_with("checker/") {
            observer.not_applicable(Phase::OwnerLive, Absence::InternalOwnerDroppedOnReturn)?;
            return convenience(config, fixture, observer);
        }
        let index = CandidateSelectionIndex::new(&fixture.problem)?;
        observer.sample(Phase::OwnerLive)?;
        let facts;
        if config.row.starts_with("index/shape/") {
            facts = shape_queries(config, &index, observer)?;
        } else if config.row.starts_with("index/dense-score/") {
            facts = dense_score_queries(config, fixture, &index, scratch, observer)?;
            observer.sample(Phase::BorrowReleased)?;
        } else {
            let mut last = None;
            observer.sample(Phase::QueryBaseline)?;
            for _ in 0..config.queries {
                drop(last.take());
                last = Some(index.score_assignment(&fixture.assignment)?);
            }
            black_box(&last);
            let actual = last.as_ref().ok_or(Failure::Protocol {
                phase: Phase::ResultLive,
                expected_capacity: 1,
                actual_count: 0,
            })?;
            facts = Facts::Score {
                completed_queries: config.queries,
                hard: actual.values()[0],
                cost: actual.values()[1],
            };
            observer.sample(Phase::ResultLive)?;
            drop(last);
            observer.sample(Phase::ResultDropped)?;
        }
        drop(index);
        observer.sample(Phase::OwnerDropped)?;
        Ok(facts)
    }

    fn dense_score_queries(
        config: &Config,
        fixture: &Fixture,
        index: &CandidateSelectionIndex,
        scratch: &mut Scratch,
        observer: &mut Observer,
    ) -> Result<Facts, Failure> {
        let Scratch {
            membership,
            generation,
            tuples,
            key_storage,
        } = scratch;
        // Keys are issued by THIS measured owner, after owner-live. The
        // public accessors return Copy keys into this fixed stack array.
        let keys = fixture.keys(index)?;
        *key_storage = keys.map(Some);
        observer.sample(Phase::KeyPreparation)?;
        observer.sample(Phase::QueryBaseline)?;
        for _ in 1..config.queries {
            let result = index.dense_objective_score(&keys, membership, generation, tuples)?;
            black_box((
                result.score(),
                result.selected(),
                result.active_tuple_indices(),
            ));
        }
        let result = index.dense_objective_score(&keys, membership, generation, tuples)?;
        black_box((
            result.score(),
            result.selected(),
            result.active_tuple_indices(),
        ));
        let facts = Facts::DenseScore {
            completed_queries: config.queries,
            score: result.score(),
            selected: count(result.selected().len(), "selected-keys")?,
            active_tuples: count(result.active_tuple_indices().len(), "active-tuples")?,
        };
        observer.sample(Phase::ResultLive)?;
        Ok(facts)
    }

    fn shape_queries(
        config: &Config,
        index: &CandidateSelectionIndex,
        observer: &mut Observer,
    ) -> Result<Facts, Failure> {
        let mut last = None;
        observer.sample(Phase::QueryBaseline)?;
        for _ in 0..config.queries {
            drop(last.take());
            last = Some(index.problem_shape());
        }
        black_box(&last);
        let actual = last.as_ref().ok_or(Failure::Protocol {
            phase: Phase::ResultLive,
            expected_capacity: 1,
            actual_count: 0,
        })?;
        let facts = Facts::Shape {
            completed_queries: config.queries,
            items: count(actual.item_count, "shape-items")?,
            candidates: count(actual.candidate_count, "shape-candidates")?,
            components: count(actual.cross_item_component_sizes.len(), "shape-components")?,
            members: actual.cross_item_component_sizes.iter().try_fold(
                0_u64,
                |total, component_size| {
                    let member_count = count(*component_size, "shape-component-size")?;
                    total
                        .checked_add(member_count)
                        .ok_or_else(|| Failure::Metric {
                            metric: "shape-members",
                            observed: u128::from(total) + u128::from(member_count),
                            maximum: u64::MAX,
                        })
                },
            )?,
        };
        observer.sample(Phase::ResultLive)?;
        drop(last);
        observer.sample(Phase::ResultDropped)?;
        Ok(facts)
    }

    fn convenience(
        config: &Config,
        fixture: &Fixture,
        observer: &mut Observer,
    ) -> Result<Facts, Failure> {
        observer.sample(Phase::QueryBaseline)?;
        let facts;
        if config.row.starts_with("problem/validate/") {
            for _ in 0..config.queries {
                fixture.problem.validate()?;
            }
            facts = Facts::Validated {
                completed_queries: config.queries,
            };
            observer.sample(Phase::CompletedCalls)?;
            observer.not_applicable(Phase::ResultLive, Absence::UnitReturn)?;
        } else if config.row.starts_with("checker/") {
            let mut last = None;
            for _ in 0..config.queries {
                drop(last.take());
                last = Some(check_candidate_selection_assignment(
                    &fixture.problem,
                    &fixture.assignment,
                    "fixture",
                ));
            }
            black_box(&last);
            let actual = last.as_ref().ok_or(Failure::Protocol {
                phase: Phase::ResultLive,
                expected_capacity: 1,
                actual_count: 0,
            })?;
            facts = Facts::Checker {
                completed_queries: config.queries,
                valid: actual.valid,
                failures: count(actual.failures.len(), "checker-failures")?,
            };
            observer.sample(Phase::ResultLive)?;
            drop(last);
            observer.sample(Phase::ResultDropped)?;
        } else {
            let mut last = None;
            for _ in 0..config.queries {
                drop(last.take());
                last = Some(fixture.problem.score_assignment(&fixture.assignment)?);
            }
            black_box(&last);
            let actual = last.as_ref().ok_or(Failure::Protocol {
                phase: Phase::ResultLive,
                expected_capacity: 1,
                actual_count: 0,
            })?;
            facts = Facts::Score {
                completed_queries: config.queries,
                hard: actual.values()[0],
                cost: actual.values()[1],
            };
            observer.sample(Phase::ResultLive)?;
            drop(last);
            observer.sample(Phase::ResultDropped)?;
        }
        observer.not_applicable(Phase::OwnerDropped, Absence::InternalOwnerDroppedOnReturn)?;
        Ok(facts)
    }

    fn control(config: &Config, observer: &mut Observer) -> Result<Facts, Failure> {
        observer.not_applicable(Phase::OwnerLive, Absence::OwnerAbsentInControl)?;
        if config.row.starts_with("index/dense-score/") {
            observer.not_applicable(Phase::KeyPreparation, Absence::OwnerAbsentInControl)?;
        }
        observer.sample(Phase::QueryBaseline)?;
        for _ in 0..config.queries {
            black_box(());
        }
        if config.row.starts_with("problem/validate/") {
            observer.sample(Phase::CompletedCalls)?;
        }
        observer.not_applicable(Phase::ResultLive, Absence::OwnerAbsentInControl)?;
        if !config.row.starts_with("problem/validate/") {
            let phase = if config.row.starts_with("index/dense-score/") {
                Phase::BorrowReleased
            } else {
                Phase::ResultDropped
            };
            observer.not_applicable(phase, Absence::OwnerAbsentInControl)?;
        }
        observer.not_applicable(Phase::OwnerDropped, Absence::OwnerAbsentInControl)?;
        Ok(Facts::Control {
            completed_queries: config.queries,
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    native::main();
}
#[cfg(target_arch = "wasm32")]
fn main() {
    candidate_support::abort(
        &("UnsupportedPlatform", "wasm32", "native-memory-observer"),
        "index-memory",
    );
}

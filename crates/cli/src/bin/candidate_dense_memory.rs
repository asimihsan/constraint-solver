// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-only actual dense-owner/partition observations.

#[path = "../../measurement/candidate_fixtures.rs"]
mod candidate_fixtures;
#[path = "../../measurement/candidate_support.rs"]
mod candidate_support;

#[cfg(not(target_arch = "wasm32"))]
#[global_allocator]
static ALLOCATOR: dhat::Alloc = dhat::Alloc;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::candidate_support::{
        memory::{Absence, Config, Failure, Observer, Phase},
        require,
    };
    use constraint_solver_core::{DenseComponentError, DenseComponents, DenseJoin};
    use serde::Serialize;
    use std::hint::black_box;

    #[derive(Debug, Serialize)]
    enum Facts {
        Control {
            completed_queries: u32,
        },
        Partition {
            completed_queries: u32,
            vertices: u64,
            components: u64,
        },
    }
    #[derive(Debug, Serialize)]
    enum DenseFailure {
        Shared(Box<Failure>),
        Dense(Box<DenseComponentError>),
        UnsupportedSide {
            expected: &'static str,
            actual: Box<Config>,
        },
    }
    impl From<Failure> for DenseFailure {
        fn from(cause: Failure) -> Self {
            Self::Shared(Box::new(cause))
        }
    }
    impl From<DenseComponentError> for DenseFailure {
        fn from(cause: DenseComponentError) -> Self {
            Self::Dense(Box::new(cause))
        }
    }

    #[expect(
        clippy::redundant_pub_crate,
        reason = "Private terminal entrypoint is shared only with the executable root"
    )]
    pub(super) fn main() {
        let rows = [
            "dense/partition/isolates-4096",
            "dense/partition/chain-4096",
        ];
        let config = require(
            Config::parse(std::env::args().skip(1).collect(), &rows),
            "dense-memory/arguments",
        );
        if config.side != "candidate" {
            super::candidate_support::abort(
                &DenseFailure::UnsupportedSide {
                    expected: "candidate",
                    actual: Box::new(config),
                },
                "dense-memory/baseline-forbidden",
            );
        }
        let mut joins = Vec::new();
        config
            .case()
            .links(|left, right| joins.push(DenseJoin::new(left, right)));
        let mut observer = match Observer::start(&config) {
            Ok(observer) => observer,
            Err(cause) => cause.abort(&config),
        };
        let result = workload(&config, &joins, &mut observer);
        if !match observer.finish(&config, result) {
            Ok(completed) => completed,
            Err(cause) => cause.abort(&config),
        } {
            super::candidate_support::exit_rejected();
        }
    }

    fn workload(
        config: &Config,
        joins: &[DenseJoin],
        observer: &mut Observer,
    ) -> Result<Facts, DenseFailure> {
        if config.control {
            observer.not_applicable(Phase::OwnerConstructed, Absence::OwnerAbsentInControl)?;
            observer.not_applicable(Phase::OwnerLive, Absence::OwnerAbsentInControl)?;
            observer.sample(Phase::QueryBaseline)?;
            for _ in 0..config.queries {
                black_box(());
            }
            observer.not_applicable(Phase::ResultLive, Absence::OwnerAbsentInControl)?;
            observer.not_applicable(Phase::ResultDropped, Absence::OwnerAbsentInControl)?;
            observer.not_applicable(Phase::OwnerDropped, Absence::OwnerAbsentInControl)?;
            return Ok(Facts::Control {
                completed_queries: config.queries,
            });
        }
        let mut owner = DenseComponents::try_new(u64::from(config.case().items()))?;
        observer.sample(Phase::OwnerConstructed)?;
        for join in joins {
            owner.join(*join)?;
        }
        observer.sample(Phase::OwnerLive)?;
        observer.sample(Phase::QueryBaseline)?;
        let mut last = None;
        for _ in 0..config.queries {
            drop(last.take());
            last = Some(owner.partition());
        }
        black_box(&last);
        let actual = last.as_ref().ok_or(Failure::Protocol {
            phase: Phase::ResultLive,
            expected_capacity: 1,
            actual_count: 0,
        })?;
        let facts = Facts::Partition {
            completed_queries: config.queries,
            vertices: actual.vertex_count(),
            components: actual.component_count(),
        };
        observer.sample(Phase::ResultLive)?;
        drop(last);
        observer.sample(Phase::ResultDropped)?;
        drop(owner);
        observer.sample(Phase::OwnerDropped)?;
        Ok(facts)
    }
    #[cfg(test)]
    mod tests {
        #[test]
        fn candidate_dense_fixture_links_produce_complete_canonical_membership() {
            use super::super::candidate_fixtures::Case;
            use constraint_solver_core::{DenseComponents, DenseJoin};
            for case in [Case::Isolates, Case::Chain] {
                let admitted = DenseComponents::try_new(u64::from(case.items()));
                assert!(admitted.is_ok(), "actual owner count admits");
                if let Ok(mut owner) = admitted {
                    case.links(|left, right| {
                        assert!(
                            owner.join(DenseJoin::new(left, right)).is_ok(),
                            "actual fixture links admit"
                        );
                    });
                    let partition = owner.partition();
                    assert_eq!(
                        partition
                            .components()
                            .flatten()
                            .copied()
                            .collect::<Vec<_>>(),
                        (0..case.items()).collect::<Vec<_>>(),
                        "complete exact canonical coverage"
                    );
                    let expected: Vec<u64> = if case == Case::Chain {
                        vec![4096]
                    } else {
                        vec![1; 4096]
                    };
                    assert_eq!(
                        partition.component_sizes().collect::<Vec<_>>(),
                        expected,
                        "known fixture partition sizes"
                    );
                }
            }
        }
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
        "dense-memory",
    );
}

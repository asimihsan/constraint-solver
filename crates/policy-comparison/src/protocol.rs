// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Operator-policy comparison protocol schema and validation.
//!
//! The protocol is checked in as `benchmarks/ucb-comparison-v1.toml` and pins
//! the policies, seeds, context manifests, and fixture matrix.

use serde::Deserialize;
use thiserror::Error;

use crate::graphs::ATTACHMENT_STEP_PER_MILLE;
use crate::policy_choice::PolicyChoice;

/// Exact schema identifier the protocol document must carry.
pub const PROTOCOL_SCHEMA: &str = "constraint-solver-operator-policy-comparison/v1";
/// Exact protocol version this crate implements.
pub const PROTOCOL_VERSION: u16 = 1;
/// Exact context manifests the v1 protocol must reference, in order.
pub const REQUIRED_CONTEXT_MANIFESTS: [&str; 2] =
    ["benchmarks/smoke.toml", "benchmarks/lns-smoke.toml"];

/// Parsed operator-policy comparison protocol document.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComparisonProtocol {
    /// Must equal [`PROTOCOL_SCHEMA`].
    pub protocol_schema: String,
    /// Must equal [`PROTOCOL_VERSION`].
    pub protocol_version: u16,
    /// Policy labels compared, in canonical order.
    pub policies: Vec<String>,
    /// Run seeds; one run per fixture-policy-seed tuple.
    pub seeds: Vec<u64>,
    /// Existing benchmark manifests that anchor this protocol's context.
    ///
    /// These run through the ordinary `bench` command as correctness gates;
    /// the policy matrix itself runs over [`Self::fixtures`].
    pub context_manifests: Vec<String>,
    /// Per-mille runtime threshold versus the same-seed segmented baseline
    /// above which a run is reported as a runtime regression (2000 = 2x).
    pub runtime_regression_per_mille: u64,
    /// Fixture matrix the policy comparison runs over.
    pub fixtures: Vec<ComparisonFixture>,
}

/// One synthetic fixture row in the comparison matrix.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComparisonFixture {
    /// Stable fixture identifier.
    pub id: String,
    /// Generator family label (see [`GeneratorKind`]).
    pub generator: String,
    /// Instance-generation seed (fixed per fixture; run seeds vary).
    pub instance_seed: u64,
    /// Instance size parameter (rectangles, cities, cars, nodes, requests,
    /// agents, orders, or processes).
    pub size: usize,
    /// Identical deterministic iteration budget for every policy and seed.
    pub iterations: u64,
    /// Preferential-attachment exponent in per-mille; required by (and only
    /// valid for) the `scale-free-grid-layout` generator.
    #[serde(default)]
    pub attachment_per_mille: Option<u64>,
}

/// Known generator families from Tiers A-D.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GeneratorKind {
    /// Random-rectangle node-overlap removal (Dwyer-2005 style).
    NodeOverlapRemoval,
    /// Random Euclidean TSP with a random-key tour encoding.
    RandomEuclideanTsp,
    /// Car sequencing with option-capacity constraints.
    CarSequencing,
    /// Tier-B compact grid layout over Rome-statistics graphs.
    RomeLikeGridLayout,
    /// Tier-B compact grid layout over preferential-attachment graphs.
    ScaleFreeGridLayout,
    /// Tier-C single-vehicle pickup-and-delivery with time windows.
    Pdptw,
    /// Tier-C multi-agent path finding on a seeded obstacle gridworld.
    MapfGridworld,
    /// Tier-D sparse-structure steel-mill slab design.
    SteelMillSlab,
    /// Tier-D dense-structure machine reassignment.
    MachineReassignment,
}

impl GeneratorKind {
    /// Every generator family, in tier order.
    pub const ALL: [Self; 9] = [
        Self::NodeOverlapRemoval,
        Self::RandomEuclideanTsp,
        Self::CarSequencing,
        Self::RomeLikeGridLayout,
        Self::ScaleFreeGridLayout,
        Self::Pdptw,
        Self::MapfGridworld,
        Self::SteelMillSlab,
        Self::MachineReassignment,
    ];

    /// Stable protocol label for this generator family.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::NodeOverlapRemoval => "node-overlap-removal",
            Self::RandomEuclideanTsp => "random-euclidean-tsp",
            Self::CarSequencing => "car-sequencing",
            Self::RomeLikeGridLayout => "rome-like-grid-layout",
            Self::ScaleFreeGridLayout => "scale-free-grid-layout",
            Self::Pdptw => "pdptw",
            Self::MapfGridworld => "mapf-gridworld",
            Self::SteelMillSlab => "steel-mill-slab",
            Self::MachineReassignment => "machine-reassignment",
        }
    }

    /// Resolves a protocol label back to its generator family.
    #[must_use]
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.label() == label)
    }
}

/// Typed protocol validation failures.
#[derive(Debug, Error, Eq, PartialEq)]
pub enum ProtocolError {
    /// The document declared a different schema.
    #[error("protocol_schema must be {expected:?}, got {actual:?}")]
    Schema {
        /// Required schema identifier.
        expected: &'static str,
        /// Declared schema identifier.
        actual: String,
    },
    /// The document declared a different version.
    #[error("protocol_version must be {expected}, got {actual}")]
    Version {
        /// Required version.
        expected: u16,
        /// Declared version.
        actual: u16,
    },
    /// The policy list must exactly match the four canonical labels in order.
    #[error("policies must be exactly {expected:?}, got {actual:?}")]
    Policies {
        /// Required policy labels.
        expected: Vec<String>,
        /// Declared policy labels.
        actual: Vec<String>,
    },
    /// The protocol declared no run seeds.
    #[error("seeds must not be empty")]
    EmptySeeds,
    /// A seed appears more than once.
    #[error("duplicate seed {seed}")]
    DuplicateSeed {
        /// Repeated seed value.
        seed: u64,
    },
    /// The context manifest list must match the pinned v1 manifests exactly.
    #[error("context_manifests must be exactly {expected:?}, got {actual:?}")]
    ContextManifests {
        /// Required manifest paths.
        expected: Vec<String>,
        /// Declared manifest paths.
        actual: Vec<String>,
    },
    /// The runtime regression threshold must be at least parity (1000).
    #[error("runtime_regression_per_mille must be at least 1000, got {actual}")]
    RegressionThreshold {
        /// Declared per-mille threshold.
        actual: u64,
    },
    /// The protocol declared no fixtures.
    #[error("fixtures must not be empty")]
    EmptyFixtures,
    /// A fixture identifier appears more than once.
    #[error("duplicate fixture id {id}")]
    DuplicateFixture {
        /// Repeated fixture identifier.
        id: String,
    },
    /// A fixture referenced an unknown generator family.
    #[error("fixture {id} references unknown generator {generator:?}")]
    UnknownGenerator {
        /// Offending fixture identifier.
        id: String,
        /// Unknown generator label.
        generator: String,
    },
    /// A fixture declared a zero iteration budget.
    #[error("fixture {id} must declare a positive iteration budget")]
    ZeroIterations {
        /// Offending fixture identifier.
        id: String,
    },
    /// A fixture declared a degenerate instance size.
    #[error("fixture {id} must declare size >= 2")]
    TinySize {
        /// Offending fixture identifier.
        id: String,
    },
    /// A scale-free fixture omitted its attachment exponent.
    #[error("fixture {id} requires attachment_per_mille for scale-free-grid-layout")]
    MissingAttachment {
        /// Offending fixture identifier.
        id: String,
    },
    /// A scale-free fixture declared an unsupported attachment exponent.
    #[error("fixture {id} attachment_per_mille {actual} must be a positive multiple of {step}")]
    InvalidAttachment {
        /// Offending fixture identifier.
        id: String,
        /// Declared exponent in per-mille.
        actual: u64,
        /// Supported exponent granularity in per-mille.
        step: u64,
    },
    /// A non-scale-free fixture declared an attachment exponent.
    #[error("fixture {id} must not declare attachment_per_mille for generator {generator:?}")]
    UnexpectedAttachment {
        /// Offending fixture identifier.
        id: String,
        /// Generator label that takes no attachment exponent.
        generator: String,
    },
}

impl ComparisonProtocol {
    /// Validates the document against the v1 protocol contract.
    pub fn validate(&self) -> Result<(), ProtocolError> {
        if self.protocol_schema != PROTOCOL_SCHEMA {
            return Err(ProtocolError::Schema {
                expected: PROTOCOL_SCHEMA,
                actual: self.protocol_schema.clone(),
            });
        }
        if self.protocol_version != PROTOCOL_VERSION {
            return Err(ProtocolError::Version {
                expected: PROTOCOL_VERSION,
                actual: self.protocol_version,
            });
        }
        let expected_policies: Vec<String> = PolicyChoice::ALL
            .into_iter()
            .map(|policy| policy.label().to_owned())
            .collect();
        if self.policies != expected_policies {
            return Err(ProtocolError::Policies {
                expected: expected_policies,
                actual: self.policies.clone(),
            });
        }
        if self.seeds.is_empty() {
            return Err(ProtocolError::EmptySeeds);
        }
        let mut seen_seeds = std::collections::BTreeSet::new();
        for seed in &self.seeds {
            if !seen_seeds.insert(*seed) {
                return Err(ProtocolError::DuplicateSeed { seed: *seed });
            }
        }
        let expected_manifests: Vec<String> = REQUIRED_CONTEXT_MANIFESTS
            .into_iter()
            .map(str::to_owned)
            .collect();
        if self.context_manifests != expected_manifests {
            return Err(ProtocolError::ContextManifests {
                expected: expected_manifests,
                actual: self.context_manifests.clone(),
            });
        }
        if self.runtime_regression_per_mille < 1000 {
            return Err(ProtocolError::RegressionThreshold {
                actual: self.runtime_regression_per_mille,
            });
        }
        if self.fixtures.is_empty() {
            return Err(ProtocolError::EmptyFixtures);
        }
        let mut seen_fixtures = std::collections::BTreeSet::new();
        for fixture in &self.fixtures {
            if !seen_fixtures.insert(fixture.id.clone()) {
                return Err(ProtocolError::DuplicateFixture {
                    id: fixture.id.clone(),
                });
            }
            let Some(generator) = GeneratorKind::from_label(&fixture.generator) else {
                return Err(ProtocolError::UnknownGenerator {
                    id: fixture.id.clone(),
                    generator: fixture.generator.clone(),
                });
            };
            match (generator, fixture.attachment_per_mille) {
                (GeneratorKind::ScaleFreeGridLayout, None) => {
                    return Err(ProtocolError::MissingAttachment {
                        id: fixture.id.clone(),
                    });
                }
                (GeneratorKind::ScaleFreeGridLayout, Some(attachment)) => {
                    let step_aligned = attachment
                        .checked_rem(ATTACHMENT_STEP_PER_MILLE)
                        .is_some_and(|remainder| remainder == 0);
                    if attachment == 0 || !step_aligned {
                        return Err(ProtocolError::InvalidAttachment {
                            id: fixture.id.clone(),
                            actual: attachment,
                            step: ATTACHMENT_STEP_PER_MILLE,
                        });
                    }
                }
                (_other, Some(_attachment)) => {
                    return Err(ProtocolError::UnexpectedAttachment {
                        id: fixture.id.clone(),
                        generator: fixture.generator.clone(),
                    });
                }
                (_other, None) => {}
            }
            if fixture.iterations == 0 {
                return Err(ProtocolError::ZeroIterations {
                    id: fixture.id.clone(),
                });
            }
            if fixture.size < 2 {
                return Err(ProtocolError::TinySize {
                    id: fixture.id.clone(),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_protocol() -> ComparisonProtocol {
        ComparisonProtocol {
            protocol_schema: PROTOCOL_SCHEMA.to_owned(),
            protocol_version: PROTOCOL_VERSION,
            policies: PolicyChoice::ALL
                .into_iter()
                .map(|policy| policy.label().to_owned())
                .collect(),
            seeds: vec![7, 17],
            context_manifests: REQUIRED_CONTEXT_MANIFESTS
                .into_iter()
                .map(str::to_owned)
                .collect(),
            runtime_regression_per_mille: 2000,
            fixtures: vec![ComparisonFixture {
                id: "tier-a:node-overlap:n8".to_owned(),
                generator: "node-overlap-removal".to_owned(),
                instance_seed: 9001,
                size: 8,
                iterations: 5,
                attachment_per_mille: None,
            }],
        }
    }

    #[test]
    fn valid_protocol_passes() {
        assert_eq!(valid_protocol().validate(), Ok(()));
    }

    #[test]
    fn policy_choice_all_is_a_complete_lockstep_set() {
        // Every PolicyChoice must appear in ALL with a unique label that
        // round-trips through from_label, so a newly added policy variant that
        // is forgotten in ALL (label()/policy() are compiler-checked, ALL is a
        // hand-written array) is caught here rather than silently dropped from
        // every campaign.
        let labels: Vec<&str> = PolicyChoice::ALL
            .iter()
            .map(|policy| policy.label())
            .collect();
        let mut unique = labels.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), labels.len(), "policy labels must be unique");
        assert_eq!(
            PolicyChoice::ALL.len(),
            5,
            "the five campaign policies are round-robin, static-weighted, \
             segmented-roulette, ucb, and dirichlet-ts"
        );
        for policy in PolicyChoice::ALL {
            assert_eq!(PolicyChoice::from_label(policy.label()), Some(policy));
        }
        assert_eq!(
            PolicyChoice::from_label("dirichlet-ts"),
            Some(PolicyChoice::DirichletTs)
        );
        assert_eq!(PolicyChoice::from_label("nonexistent"), None);
    }

    #[test]
    fn checked_in_protocol_document_parses_and_validates() {
        let document = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../benchmarks/ucb-comparison-v1.toml"
        ));
        let Ok(protocol) = toml::from_str::<ComparisonProtocol>(document) else {
            panic!("benchmarks/ucb-comparison-v1.toml must parse as the v1 protocol");
        };
        assert_eq!(protocol.validate(), Ok(()));
        assert_eq!(protocol.seeds, vec![7, 17, 31, 47, 73]);
        assert_eq!(protocol.fixtures.len(), 3);
    }

    #[test]
    fn checked_in_tier_bcd_protocol_document_parses_and_validates() {
        let document = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../benchmarks/tier-bcd-comparison-v1.toml"
        ));
        let Ok(protocol) = toml::from_str::<ComparisonProtocol>(document) else {
            panic!("benchmarks/tier-bcd-comparison-v1.toml must parse as the v1 protocol");
        };
        assert_eq!(protocol.validate(), Ok(()));
        assert_eq!(protocol.fixtures.len(), 7, "tier B-D fixture matrix");
    }

    #[test]
    fn policy_list_must_match_the_canonical_labels_in_order() {
        let mut protocol = valid_protocol();
        protocol.policies.swap(0, 3);
        let Err(error) = protocol.validate() else {
            panic!("reordered policies must fail validation");
        };
        assert!(matches!(error, ProtocolError::Policies { .. }));
    }

    #[test]
    fn context_manifests_are_pinned_exactly() {
        let mut protocol = valid_protocol();
        protocol.context_manifests.pop();
        let Err(error) = protocol.validate() else {
            panic!("missing context manifest must fail validation");
        };
        assert!(matches!(error, ProtocolError::ContextManifests { .. }));
    }

    #[test]
    fn scale_free_fixtures_pin_their_attachment_exponent() {
        let mut protocol = valid_protocol();
        if let Some(fixture) = protocol.fixtures.first_mut() {
            fixture.generator = GeneratorKind::ScaleFreeGridLayout.label().to_owned();
        }
        let Err(missing) = protocol.validate() else {
            panic!("scale-free fixture without an exponent must fail validation");
        };
        assert!(matches!(missing, ProtocolError::MissingAttachment { .. }));
        if let Some(fixture) = protocol.fixtures.first_mut() {
            fixture.attachment_per_mille = Some(750);
        }
        let Err(unaligned) = protocol.validate() else {
            panic!("off-step exponent must fail validation");
        };
        assert!(matches!(unaligned, ProtocolError::InvalidAttachment { .. }));
        if let Some(fixture) = protocol.fixtures.first_mut() {
            fixture.attachment_per_mille = Some(1_500);
        }
        assert_eq!(protocol.validate(), Ok(()));
    }

    #[test]
    fn non_scale_free_fixtures_reject_a_stray_attachment_exponent() {
        let mut protocol = valid_protocol();
        if let Some(fixture) = protocol.fixtures.first_mut() {
            fixture.attachment_per_mille = Some(1_000);
        }
        let Err(error) = protocol.validate() else {
            panic!("attachment on a non-scale-free generator must fail validation");
        };
        assert!(matches!(error, ProtocolError::UnexpectedAttachment { .. }));
    }

    #[test]
    fn every_generator_label_round_trips() {
        for kind in GeneratorKind::ALL {
            assert_eq!(GeneratorKind::from_label(kind.label()), Some(kind));
        }
        assert_eq!(GeneratorKind::from_label("mystery"), None);
    }

    #[test]
    fn unknown_generator_is_rejected() {
        let mut protocol = valid_protocol();
        if let Some(fixture) = protocol.fixtures.first_mut() {
            fixture.generator = "mystery".to_owned();
        }
        let Err(error) = protocol.validate() else {
            panic!("unknown generator must fail validation");
        };
        assert!(matches!(error, ProtocolError::UnknownGenerator { .. }));
    }
}

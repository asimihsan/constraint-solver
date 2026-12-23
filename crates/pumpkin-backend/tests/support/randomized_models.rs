// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic generated fixtures for Pumpkin differential tests.

#![allow(
    dead_code,
    clippy::panic,
    clippy::field_scoped_visibility_modifiers,
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "integration-test fixtures expose POD metadata and panic on invalid generated fixtures"
)]

use serde::Serialize;

use constraint_solver_core::{
    CandidateCost, CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem, CpModel, CpObjectiveTerm, CpVariable, EntityId, FeatureKey,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ExpectedSupportTier {
    UnsupportedAdapterLimit,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct GeneratedCaseMetadata {
    pub(crate) seed: u64,
    pub(crate) generator_family: &'static str,
    pub(crate) model_hash: String,
    pub(crate) expected_support: ExpectedSupportTier,
}

impl GeneratedCaseMetadata {
    pub(crate) fn label(&self) -> String {
        format!(
            "{} seed={} hash={} support={:?}",
            self.generator_family, self.seed, self.model_hash, self.expected_support
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct GeneratedCpCase {
    pub(crate) metadata: GeneratedCaseMetadata,
    pub(crate) model: CpModel,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct GeneratedCandidateCase {
    pub(crate) metadata: GeneratedCaseMetadata,
    pub(crate) problem: CandidateSelectionProblem,
}

pub(crate) fn dense_objective_unsupported_case(seed: u64) -> GeneratedCpCase {
    let public_value = i64::from(i32::MAX) + generated_offset(seed);
    let model = CpModel::new(format!("generated-pumpkin-dense-objective-{seed}"))
        .with_variable(CpVariable::new(
            cp_variable(seed, 0),
            vec![public_value, public_value + 10],
        ))
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: EntityId::from(cp_variable(seed, 0)),
            target: public_value,
            weight: 1,
            feature: FeatureKey::from(format!("dense-objective:{seed}")),
        });
    cp_case(
        seed,
        "generated-pumpkin-dense-objective",
        ExpectedSupportTier::UnsupportedAdapterLimit,
        model,
    )
}

pub(crate) fn candidate_objective_overflow_case(seed: u64) -> GeneratedCandidateCase {
    let problem = CandidateSelectionProblem::new(format!("generated-candidate-overflow-{seed}"))
        .with_item(item(candidate_item(seed, 0), ["baseline", "overflow"]))
        .with_cost(CandidateCost::new(
            candidate(seed, 0, "overflow"),
            format!("candidate-overflow:{seed}"),
            1,
            i64::from(i32::MAX) + 1,
            "generated pumpkin i32 overflow candidate cost",
        ));
    candidate_case(
        seed,
        "generated-candidate-overflow",
        ExpectedSupportTier::UnsupportedAdapterLimit,
        problem,
    )
}

pub(crate) fn stable_hash(value: &impl Serialize) -> String {
    let Ok(encoded) = serde_json::to_vec(value) else {
        panic!("generated fixture should serialize for hashing");
    };
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in encoded {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn cp_case(
    seed: u64,
    generator_family: &'static str,
    expected_support: ExpectedSupportTier,
    model: CpModel,
) -> GeneratedCpCase {
    if let Err(error) = model.validate() {
        panic!("generated CP model should validate: {error}");
    }
    GeneratedCpCase {
        metadata: GeneratedCaseMetadata {
            seed,
            generator_family,
            model_hash: stable_hash(&model),
            expected_support,
        },
        model,
    }
}

fn candidate_case(
    seed: u64,
    generator_family: &'static str,
    expected_support: ExpectedSupportTier,
    problem: CandidateSelectionProblem,
) -> GeneratedCandidateCase {
    if let Err(error) = problem.validate() {
        panic!("generated candidate-selection problem should validate: {error}");
    }
    GeneratedCandidateCase {
        metadata: GeneratedCaseMetadata {
            seed,
            generator_family,
            model_hash: stable_hash(&problem),
            expected_support,
        },
        problem,
    }
}

fn item(id: String, candidates: impl IntoIterator<Item = &'static str>) -> CandidateSelectionItem {
    CandidateSelectionItem::new(
        id,
        candidates
            .into_iter()
            .map(CandidateSelectionCandidate::new)
            .collect(),
    )
}

fn cp_variable(seed: u64, index: usize) -> String {
    format!("v:{seed}:{index}")
}

fn candidate_item(seed: u64, index: usize) -> String {
    format!("item:{seed}:{index}")
}

fn candidate(seed: u64, item: usize, candidate: &str) -> CandidateRef {
    CandidateRef::new(candidate_item(seed, item), candidate)
}

fn generated_offset(seed: u64) -> i64 {
    let Some(raw_offset) = seed.checked_rem(97) else {
        panic!("bounded seed divisor should be non-zero");
    };
    let Ok(seed_offset) = usize::try_from(raw_offset) else {
        panic!("bounded seed offset should fit in usize");
    };
    10 + tiny_i64(seed_offset)
}

fn tiny_i64(value: usize) -> i64 {
    let Ok(converted) = i64::try_from(value) else {
        panic!("tiny generated value should fit in i64");
    };
    converted
}

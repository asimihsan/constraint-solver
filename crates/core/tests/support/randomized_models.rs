// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic generated model fixtures for randomized regression tests.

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
    CandidateRef, CpSolveStatus, DeterministicRng, ModelBuilder, ModelIr, ReproducibleRng as _,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ExpectedSupportTier {
    FiniteDomainCp,
    CandidateSelection,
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
pub(crate) struct GeneratedModelCase {
    pub(crate) metadata: GeneratedCaseMetadata,
    pub(crate) model: ModelIr,
    pub(crate) expected_status: CpSolveStatus,
    pub(crate) assignment_limit: u64,
}

pub(crate) fn generated_cp_cases() -> Vec<GeneratedModelCase> {
    [11_u64, 19, 23]
        .into_iter()
        .map(generated_bool_cp_case)
        .chain([101_u64, 113, 127].into_iter().map(generated_int_cp_case))
        .collect()
}

pub(crate) fn generated_candidate_cases() -> Vec<GeneratedModelCase> {
    [211_u64, 223, 227]
        .into_iter()
        .map(generated_candidate_cost_case)
        .chain(std::iter::once(307_u64).map(generated_candidate_infeasible_case))
        .collect()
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

fn generated_bool_cp_case(seed: u64) -> GeneratedModelCase {
    let mut rng = DeterministicRng::with_stream(seed, "generated-bool-cp");
    let mut builder = ModelBuilder::new(format!("random-cp-bool-{seed}"));
    for variable_index in 0..3 {
        builder.add_bool_variable(cp_variable(seed, variable_index));
    }
    let fixed_value = bool_value(rng.next_bool());
    builder
        .add_equals_constant(cp_variable(seed, 0), fixed_value)
        .add_not_equal(cp_variable(seed, 1), cp_variable(seed, 2));
    for variable_index in 0..3 {
        let target = bool_value(rng.next_bool());
        let weight = 1 + tiny_weight(choose_index(&mut rng, 2));
        builder.add_minimize_abs(
            cp_variable(seed, variable_index),
            target,
            weight,
            format!("bool-target:{seed}:{variable_index}"),
            format!("generated bool target {seed}:{variable_index}"),
        );
    }
    case_from_builder(
        seed,
        "random-cp-bool",
        ExpectedSupportTier::FiniteDomainCp,
        builder,
        CpSolveStatus::Optimal,
        8,
    )
}

fn generated_int_cp_case(seed: u64) -> GeneratedModelCase {
    let mut rng = DeterministicRng::with_stream(seed, "generated-int-cp");
    let mut builder = ModelBuilder::new(format!("random-cp-int-{seed}"));
    for variable_index in 0..3 {
        builder.add_enumerated_integer(cp_variable(seed, variable_index), vec![0, 1, 2]);
    }
    let fixed_variable = choose_index(&mut rng, 3);
    let fixed_value = choose_i64(&mut rng, &[0, 1, 2]);
    builder
        .add_all_different((0..3).map(|variable_index| cp_variable(seed, variable_index)))
        .add_equals_constant(cp_variable(seed, fixed_variable), fixed_value);
    for variable_index in 0..3 {
        let target = choose_i64(&mut rng, &[0, 1, 2]);
        let weight = 1 + tiny_weight(choose_index(&mut rng, 3));
        builder.add_minimize_abs(
            cp_variable(seed, variable_index),
            target,
            weight,
            format!("int-target:{seed}:{variable_index}"),
            format!("generated int target {seed}:{variable_index}"),
        );
    }
    case_from_builder(
        seed,
        "random-cp-int",
        ExpectedSupportTier::FiniteDomainCp,
        builder,
        CpSolveStatus::Optimal,
        27,
    )
}

fn generated_candidate_cost_case(seed: u64) -> GeneratedModelCase {
    let mut rng = DeterministicRng::with_stream(seed, "generated-candidate-cost");
    let mut builder = ModelBuilder::new(format!("random-candidate-{seed}"));
    for item_index in 0..3 {
        builder
            .add_choice_item(candidate_item(seed, item_index), ["a", "b", "c"])
            .add_exact_one(candidate_item(seed, item_index));
    }
    builder
        .add_forbidden_pair(
            candidate(seed, 0, ["a", "b", "c"][choose_index(&mut rng, 3)]),
            candidate(seed, 1, ["a", "b", "c"][choose_index(&mut rng, 3)]),
        )
        .add_forbidden_pair(
            candidate(seed, 1, ["a", "b", "c"][choose_index(&mut rng, 3)]),
            candidate(seed, 2, ["a", "b", "c"][choose_index(&mut rng, 3)]),
        );
    for item_index in 0..3 {
        for candidate_id in ["a", "b", "c"] {
            let value = tiny_weight(choose_index(&mut rng, 9));
            builder.add_candidate_cost(
                candidate(seed, item_index, candidate_id),
                format!("candidate-cost:{seed}:{item_index}:{candidate_id}"),
                1,
                value,
                format!("generated candidate cost {seed}:{item_index}:{candidate_id}"),
            );
        }
    }
    case_from_builder(
        seed,
        "random-candidate-cost",
        ExpectedSupportTier::CandidateSelection,
        builder,
        CpSolveStatus::Optimal,
        27,
    )
}

fn generated_candidate_infeasible_case(seed: u64) -> GeneratedModelCase {
    let mut builder = ModelBuilder::new(format!("random-candidate-infeasible-{seed}"));
    builder
        .add_choice_item(candidate_item(seed, 0), ["only"])
        .add_exact_one(candidate_item(seed, 0))
        .add_choice_item(candidate_item(seed, 1), ["only"])
        .add_exact_one(candidate_item(seed, 1))
        .add_forbidden_pair(candidate(seed, 0, "only"), candidate(seed, 1, "only"));
    case_from_builder(
        seed,
        "random-candidate-infeasible",
        ExpectedSupportTier::CandidateSelection,
        builder,
        CpSolveStatus::Infeasible,
        1,
    )
}

fn case_from_builder(
    seed: u64,
    generator_family: &'static str,
    expected_support: ExpectedSupportTier,
    builder: ModelBuilder,
    expected_status: CpSolveStatus,
    assignment_limit: u64,
) -> GeneratedModelCase {
    let Ok(model) = builder.finish() else {
        panic!("generated model should validate");
    };
    GeneratedModelCase {
        metadata: GeneratedCaseMetadata {
            seed,
            generator_family,
            model_hash: stable_hash(&model),
            expected_support,
        },
        model,
        expected_status,
        assignment_limit,
    }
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

const fn bool_value(value: bool) -> i64 {
    if value { 1 } else { 0 }
}

fn tiny_weight(value: usize) -> i64 {
    let Ok(weight) = i64::try_from(value) else {
        panic!("tiny generated value should fit in i64");
    };
    weight
}

fn choose_i64(rng: &mut impl constraint_solver_core::ReproducibleRng, values: &[i64]) -> i64 {
    values[choose_index(rng, values.len())]
}

fn choose_index(
    rng: &mut impl constraint_solver_core::ReproducibleRng,
    upper_exclusive: usize,
) -> usize {
    let Some(index) = rng.choose_index(upper_exclusive) else {
        panic!("random upper bound should be non-zero and fit in usize");
    };
    index
}

// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated laws for malformed authoritative domains and selections.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding normalizes generated values before construction"
)]

use std::cell::Cell;
use std::num::NonZeroUsize;
use std::panic::{AssertUnwindSafe, catch_unwind};

use bolero::generator::gen_arbitrary;
use constraint_solver_lns::{
    DestroySize, DeterministicRng, RandomK, RunSetupEvaluation, VariableId,
    VariableSelectionWorkspace, with_selected_variables,
};
use proptest::prelude::{ProptestConfig, any, proptest};

#[path = "support/variable_selection_domain.rs"]
mod fixture;
use fixture::{CountingProblem, CountingState, ScriptedSelector};

/// Large domains take the indexed validator path and reject duplicate
/// declarations before selection or repair consumption.
fn law_indexed_domain_rejects_duplicates(duplicate_tag: u8, seed: u64) {
    let mut legal: Vec<VariableId> = (0_u32..40).map(VariableId).collect();
    let duplicate = usize::from(duplicate_tag.rem_euclid(39));
    legal[39] = legal[duplicate];
    let problem = CountingProblem::new();
    let current = RunSetupEvaluation::evaluate(&problem, CountingState::new(legal, 40))
        .into_parts()
        .0;
    let consumed = Cell::new(false);
    let mut rng = DeterministicRng::new(seed);
    let mut workspace = VariableSelectionWorkspace::new(());
    let failure = catch_unwind(AssertUnwindSafe(|| {
        with_selected_variables(
            &problem,
            &current,
            &RandomK,
            DestroySize::new(NonZeroUsize::MIN),
            &mut workspace,
            &mut rng,
            |_selection, _rng| consumed.set(true),
        );
    }));
    assert!(
        failure.is_err(),
        "indexed duplicate domain must be rejected"
    );
    assert!(
        !consumed.get(),
        "domain validation must precede consumption"
    );
}

/// Sparse domains remain valid even when their dense vocabulary bound is much
/// larger than the legal subset. Validation space follows legal variables.
fn law_sparse_domain_with_huge_bound_is_consumed(bound_tag: u16, seed: u64) {
    let legal: Vec<VariableId> = (0_u32..33).map(VariableId).collect();
    let bound = usize::MAX.saturating_sub(usize::from(bound_tag));
    let problem = CountingProblem::new();
    let current = RunSetupEvaluation::evaluate(&problem, CountingState::new(legal, bound))
        .into_parts()
        .0;
    let consumed = Cell::new(false);
    let mut rng = DeterministicRng::new(seed);
    let mut workspace = VariableSelectionWorkspace::new(());
    with_selected_variables(
        &problem,
        &current,
        &RandomK,
        DestroySize::new(NonZeroUsize::MIN),
        &mut workspace,
        &mut rng,
        |selection, _rng| {
            assert_eq!(selection.len(), 1, "RandomK must select one legal id");
            consumed.set(true);
        },
    );
    assert!(
        consumed.get(),
        "a valid sparse domain must reach consumption"
    );
}

/// Scan, indexed, and sorted validation reject the same independently-invalid
/// selections around both the size and density strategy boundaries.
fn law_validation_strategies_reject_invalid_selection(
    length_tag: u8,
    density_tag: u8,
    duplicate: bool,
    seed: u64,
) {
    const BOUNDARY_LENGTHS: [usize; 3] = [32, 33, 34];
    let legal_len = BOUNDARY_LENGTHS[usize::from(length_tag).rem_euclid(3)];
    let density = usize::from(density_tag.rem_euclid(5)).saturating_add(1);
    let bound = legal_len.saturating_mul(density).saturating_add(1);
    let legal: Vec<VariableId> = (0..legal_len)
        .map(|slot| VariableId(u32::try_from(slot).expect("generated slot fits u32")))
        .collect();
    let selected = if duplicate {
        vec![VariableId(0), VariableId(0)]
    } else {
        let forged = VariableId(u32::try_from(bound.saturating_sub(1)).expect("bound fits u32"));
        assert!(
            forged.slot_within(bound).is_some() && !legal.contains(&forged),
            "oracle must construct an in-range member outside the legal set"
        );
        vec![forged]
    };
    let problem = CountingProblem::new();
    let current = RunSetupEvaluation::evaluate(&problem, CountingState::new(legal, bound))
        .into_parts()
        .0;
    let consumed = Cell::new(false);
    let mut rng = DeterministicRng::new(seed);
    let mut workspace = VariableSelectionWorkspace::new(());
    let failure = catch_unwind(AssertUnwindSafe(|| {
        with_selected_variables(
            &problem,
            &current,
            &ScriptedSelector::new(selected),
            DestroySize::new(NonZeroUsize::new(2).expect("generated destroy is nonzero")),
            &mut workspace,
            &mut rng,
            |_selection, _rng| consumed.set(true),
        );
    }));
    assert!(
        failure.is_err(),
        "every validation strategy must reject the invalid selection"
    );
    assert!(
        !consumed.get(),
        "invalid selection validation must precede consumption"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn indexed_domain_rejects_duplicates(duplicate in any::<u8>(), seed in any::<u64>()) {
        law_indexed_domain_rejects_duplicates(duplicate, seed);
    }

    #[test]
    fn sparse_domain_with_huge_bound_is_consumed(bound in any::<u16>(), seed in any::<u64>()) {
        law_sparse_domain_with_huge_bound_is_consumed(bound, seed);
    }

    #[test]
    fn validation_strategies_reject_invalid_selection(
        length in any::<u8>(), density in any::<u8>(), duplicate in any::<bool>(),
        seed in any::<u64>()
    ) {
        law_validation_strategies_reject_invalid_selection(length, density, duplicate, seed);
    }
}

#[test]
fn domain_validation_laws_are_also_driven_by_bolero() {
    bolero::check!()
        .with_generator(gen_arbitrary::<(u8, u8, u16, bool, u64)>())
        .for_each(|(duplicate, density, bound, duplicate_selection, seed)| {
            law_indexed_domain_rejects_duplicates(*duplicate, *seed);
            law_sparse_domain_with_huge_bound_is_consumed(*bound, *seed);
            law_validation_strategies_reject_invalid_selection(
                *duplicate,
                *density,
                *duplicate_selection,
                *seed,
            );
        });
}

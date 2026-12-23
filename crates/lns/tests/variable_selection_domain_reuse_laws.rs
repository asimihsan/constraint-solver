// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated laws for authoritative-domain reuse by provided selectors.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding normalizes generated values before construction"
)]

use std::cell::Cell;
use std::num::NonZeroUsize;
use std::panic::{AssertUnwindSafe, catch_unwind};

use bolero::generator::gen_arbitrary;
use constraint_solver_lns::{
    DestroySize, DeterministicRng, RandomK, ReproducibleRng as _, RunSetupEvaluation,
    VariableSelectionWorkspace, with_selected_variables,
};
use proptest::prelude::{ProptestConfig, any, proptest};

#[path = "support/variable_selection_domain.rs"]
mod fixture;
use fixture::{CountingProblem, CountingState, ScriptedSelector, domain_history};

fn law_warmed_workspace_replays_and_clears_output(length_tag: u8, destroy_tag: u8, seed: u64) {
    let length = usize::from(length_tag.rem_euclid(64)).saturating_add(1);
    let legal = (0..length)
        .map(|slot| constraint_solver_lns::VariableId(u32::try_from(slot).expect("fits u32")))
        .collect();
    let problem = CountingProblem::new();
    let current = RunSetupEvaluation::evaluate(&problem, CountingState::new(legal, length))
        .into_parts()
        .0;
    let destroy = DestroySize::new(
        NonZeroUsize::new(
            usize::from(destroy_tag)
                .rem_euclid(length)
                .saturating_add(1),
        )
        .expect("normalized destroy is nonzero"),
    );
    let run = |workspace: &mut VariableSelectionWorkspace<()>| {
        let mut rng = DeterministicRng::new(seed);
        let ids = with_selected_variables(
            &problem,
            &current,
            &RandomK,
            destroy,
            workspace,
            &mut rng,
            |selection, _rng| selection.ids().collect::<Vec<_>>(),
        );
        (ids, rng.evidence())
    };
    let mut warmed = VariableSelectionWorkspace::new(());
    let mut warm_rng = DeterministicRng::new(seed.wrapping_add(1));
    with_selected_variables(
        &problem,
        &current,
        &RandomK,
        DestroySize::new(NonZeroUsize::new(length).expect("domain is nonempty")),
        &mut warmed,
        &mut warm_rng,
        |_selection, _rng| {},
    );
    assert_eq!(
        run(&mut warmed),
        run(&mut VariableSelectionWorkspace::new(())),
        "warmed workspace must replay like fresh workspace"
    );

    let mut clear_rng = DeterministicRng::new(seed);
    with_selected_variables(
        &problem,
        &current,
        &ScriptedSelector::new(vec![constraint_solver_lns::VariableId(0)]),
        destroy,
        &mut warmed,
        &mut clear_rng,
        |_selection, _rng| {},
    );
    let empty = with_selected_variables(
        &problem,
        &current,
        &ScriptedSelector::new(Vec::new()),
        destroy,
        &mut warmed,
        &mut clear_rng,
        |selection, _rng| selection.is_empty(),
    );
    assert!(empty, "stale selected output must be cleared");
}

/// Capacity and semantic state survive different domain shapes independently:
/// large-to-small and small-to-large histories replay like fresh workspace,
/// and an identifier legal only in the prior state is rejected before use.
fn law_domain_history_is_semantically_fresh(mode_tag: u8, seed: u64) {
    let (small, large, stale) = domain_history(mode_tag);
    let problem = CountingProblem::new();
    let destroy = DestroySize::new(NonZeroUsize::new(4).expect("destroy is nonzero"));
    let run = |state: &CountingState, workspace: &mut VariableSelectionWorkspace<()>| {
        let current = RunSetupEvaluation::evaluate(&problem, state.clone())
            .into_parts()
            .0;
        let mut rng = DeterministicRng::new(seed);
        let ids = with_selected_variables(
            &problem,
            &current,
            &RandomK,
            destroy,
            workspace,
            &mut rng,
            |selection, _rng| selection.ids().collect::<Vec<_>>(),
        );
        (ids, rng.evidence())
    };

    let mut warmed = VariableSelectionWorkspace::new(());
    run(&large, &mut warmed);
    assert_eq!(
        run(&small, &mut warmed),
        run(&small, &mut VariableSelectionWorkspace::new(())),
        "large-to-small history must replay like fresh workspace"
    );
    assert_eq!(
        run(&large, &mut warmed),
        run(&large, &mut VariableSelectionWorkspace::new(())),
        "small-to-large history must replay like fresh workspace"
    );

    let current = RunSetupEvaluation::evaluate(&problem, small).into_parts().0;
    let consumed = Cell::new(false);
    let mut rng = DeterministicRng::new(seed);
    let failure = catch_unwind(AssertUnwindSafe(|| {
        with_selected_variables(
            &problem,
            &current,
            &ScriptedSelector::new(vec![stale]),
            DestroySize::new(NonZeroUsize::MIN),
            &mut warmed,
            &mut rng,
            |_selection, _rng| consumed.set(true),
        );
    }));
    assert!(
        failure.is_err(),
        "a formerly legal identifier must be rejected"
    );
    assert!(
        !consumed.get(),
        "stale-domain validation must precede repair"
    );
}

/// The shared operation enumerates the exact state domain once; `RandomK`
/// consumes that authority rather than asking the problem to rebuild it.
fn law_random_k_reuses_one_domain_enumeration(length_tag: u8, destroy_tag: u8, seed: u64) {
    let length = usize::from(length_tag.rem_euclid(64)).saturating_add(1);
    let legal = (0..length)
        .map(|slot| constraint_solver_lns::VariableId(u32::try_from(slot).expect("fits u32")))
        .collect();
    let problem = CountingProblem::new();
    let current = RunSetupEvaluation::evaluate(&problem, CountingState::new(legal, length))
        .into_parts()
        .0;
    let destroy = DestroySize::new(
        NonZeroUsize::new(usize::from(destroy_tag.rem_euclid(64)).saturating_add(1))
            .expect("normalized destroy is nonzero"),
    );
    let mut rng = DeterministicRng::new(seed);
    let mut workspace = VariableSelectionWorkspace::new(());
    with_selected_variables(
        &problem,
        &current,
        &RandomK,
        destroy,
        &mut workspace,
        &mut rng,
        |_selection, _rng| {},
    );
    assert_eq!(
        problem.enumeration_count(),
        1,
        "one state-bound selection must enumerate its legal domain once"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn random_k_reuses_one_domain_enumeration(
        length in any::<u8>(), destroy in any::<u8>(), seed in any::<u64>()
    ) {
        law_random_k_reuses_one_domain_enumeration(length, destroy, seed);
    }

    #[test]
    fn warmed_workspace_replays_and_clears_output(
        length in any::<u8>(), destroy in any::<u8>(), seed in any::<u64>()
    ) {
        law_warmed_workspace_replays_and_clears_output(length, destroy, seed);
    }

    #[test]
    fn domain_history_is_semantically_fresh(mode in any::<u8>(), seed in any::<u64>()) {
        law_domain_history_is_semantically_fresh(mode, seed);
    }
}

#[test]
fn domain_reuse_laws_are_also_driven_by_bolero() {
    bolero::check!()
        .with_generator(gen_arbitrary::<(u8, u8, u16, bool, u64)>())
        .for_each(|(length, destroy, _bound, _duplicate, seed)| {
            law_random_k_reuses_one_domain_enumeration(*length, *destroy, *seed);
            law_warmed_workspace_replays_and_clears_output(*length, *destroy, *seed);
            law_domain_history_is_semantically_fresh(*length, *seed);
        });
}

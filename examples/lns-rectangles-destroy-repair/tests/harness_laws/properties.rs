// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Universal repair laws, searched by Proptest.

use std::num::NonZeroUsize;

use proptest::prelude::{ProptestConfig, Strategy, any, prop_assert, prop_assert_eq, proptest};

use constraint_solver_example_lns_rectangles_destroy_repair::{
    RelocateTowardPartners, RelocateWithFallback,
};
use constraint_solver_example_lns_rectangles_hill_climbing::{
    RectangleArrangement, RectangleMoveAction, Size, conflicting_pairs, random_placement,
};
use constraint_solver_lns::{
    DestroySize, DeterministicRng, NoopRecorder, Problem as _, RandomK, Repair as _, RepairResult,
    ReproducibleRng as _, RunSetupEvaluation,
};

const GRID: Size = Size {
    width: 12,
    height: 10,
};

/// An instance with 1..=5 rectangles (sides 1..=4), chain connectivity.
fn arbitrary_instance() -> impl Strategy<Value = RectangleArrangement> {
    (
        proptest::collection::vec((1_u32..=4, 1_u32..=4), 1..=5),
        0_u32..=1,
    )
        .prop_map(|(dims, min_gap)| {
            let sizes: Vec<Size> = dims
                .iter()
                .map(|&(width, height)| Size { width, height })
                .collect();
            let connections = (1..sizes.len()).map(|i| (i - 1, i)).collect();
            RectangleArrangement::new(sizes, connections, GRID, min_gap, (1, 1))
        })
}

fn requested(
    problem: &RectangleArrangement,
    destroy: DestroySize,
) -> constraint_solver_lns::OrderedValues<usize> {
    let slots = (0..destroy.get().min(problem.sizes().len())).collect();
    let action = RectangleMoveAction::try_new(destroy, slots)
        .expect("contiguous requested slots are unique");
    problem.requested_scope(&action)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// The fallback repair never passes: every draw produces a decided
    /// candidate, from any start and for every destroy size.
    #[test]
    fn fallback_repair_never_passes(
        problem in arbitrary_instance(),
        rectangles in 1_usize..=6,
        seed in any::<u64>(),
    ) {
        let mut rng = DeterministicRng::new(seed).fork("never-pass-law");
        let placement = random_placement(&problem, &mut rng);
        let current = RunSetupEvaluation::evaluate(&problem, placement).into_parts().0;
        let size = DestroySize::new(
            NonZeroUsize::new(rectangles).expect("range starts at one"),
        );
        let repair = RelocateWithFallback::new(RandomK);
        let mut workspace = repair.new_workspace();
        let request = requested(&problem, size);
        let proposal = repair.repair(
            constraint_solver_lns::RepairContext {
                problem: &problem,
                current: &current,
                destroy: size,
                requested: &request,
                rng: &mut rng,
            },
            &mut workspace,
        );
        prop_assert!(
            matches!(proposal, RepairResult::Candidate { .. }),
            "the fallback ladder must always bottom out in a candidate",
        );
    }

    /// The fallback repair keeps the monotone-feasibility law: greedy
    /// placement and whole-move revert each place conflict-free or
    /// change nothing.
    #[test]
    fn fallback_repair_never_worsens_feasibility(
        problem in arbitrary_instance(),
        rectangles in 1_usize..=6,
        seed in any::<u64>(),
    ) {
        let mut rng = DeterministicRng::new(seed).fork("fallback-monotone-law");
        let placement = random_placement(&problem, &mut rng);
        let before = conflicting_pairs(&problem, &placement);
        let current = RunSetupEvaluation::evaluate(&problem, placement.clone()).into_parts().0;
        let size = DestroySize::new(
            NonZeroUsize::new(rectangles).expect("range starts at one"),
        );
        let repair = RelocateWithFallback::new(RandomK);
        let mut workspace = repair.new_workspace();
        let request = requested(&problem, size);
        if let RepairResult::Candidate { materialized, .. } = repair.repair(
            constraint_solver_lns::RepairContext {
                problem: &problem,
                current: &current,
                destroy: size,
                requested: &request,
                rng: &mut rng,
            },
            &mut workspace,
        )
        {
            let next = materialized.state;
            prop_assert_eq!(next.len(), placement.len());
            prop_assert!(
                conflicting_pairs(&problem, &next) <= before,
                "no fallback rung may worsen feasibility",
            );
        }
    }

    /// The relabeling theorem, universally quantified: on ANY instance
    /// and seed, the two arms end at the same best score, iteration
    /// count, and RNG stream position; the construction argument is
    /// instance-independent, so the law is too.
    #[test]
    fn contrast_arms_tie_on_any_instance(
        problem in arbitrary_instance(),
        seed in any::<u64>(),
    ) {
        use std::num::NonZeroU64;
        let destroy = DestroySize::new(NonZeroUsize::new(2).expect("non-zero"));
        let budget = NonZeroU64::new(120).expect("non-zero");
        let naive = super::solve(
            problem.clone(),
            destroy,
            &DeterministicRng::new(seed),
            budget,
            NoopRecorder,
        );
        let fallback = super::solve_with(
            super::RelocateWithFallback::new(RandomK),
            problem,
            destroy,
            &DeterministicRng::new(seed),
            budget,
            NoopRecorder,
        );
        prop_assert_eq!(naive.best.score(), fallback.best.score());
        prop_assert_eq!(naive.iterations, fallback.iterations);
        prop_assert_eq!(&naive.rng, &fallback.rng);
    }

    /// The monotone-feasibility law: a successful repair never worsens
    /// the conflict count, from ANY starting placement (conflicting
    /// ones included) and for every destroy size, oversized included.
    #[test]
    fn repair_never_worsens_feasibility(
        problem in arbitrary_instance(),
        rectangles in 1_usize..=6,
        seed in any::<u64>(),
    ) {
        let mut rng = DeterministicRng::new(seed).fork("monotone-law");
        let placement = random_placement(&problem, &mut rng);
        let before = conflicting_pairs(&problem, &placement);
        let current = RunSetupEvaluation::evaluate(&problem, placement.clone()).into_parts().0;
        let size = DestroySize::new(
            NonZeroUsize::new(rectangles).expect("range starts at one"),
        );

        let repair = RelocateTowardPartners::new(RandomK);
        let mut workspace = repair.new_workspace();
        let request = requested(&problem, size);
        if let RepairResult::Candidate { materialized, .. } = repair.repair(
            constraint_solver_lns::RepairContext {
                problem: &problem,
                current: &current,
                destroy: size,
                requested: &request,
                rng: &mut rng,
            },
            &mut workspace,
        )
        {
            let next = materialized.state;
            prop_assert_eq!(next.len(), placement.len());
            let after = conflicting_pairs(&problem, &next);
            prop_assert!(
                after <= before,
                "repair must never worsen feasibility: {} -> {}",
                before,
                after,
            );
            for (pos, rect_size) in next.iter().zip(problem.sizes()) {
                prop_assert!(
                    pos.x + rect_size.width <= GRID.width
                        && pos.y + rect_size.height <= GRID.height,
                    "every re-placed rectangle must stay in bounds",
                );
            }
        }
    }
}

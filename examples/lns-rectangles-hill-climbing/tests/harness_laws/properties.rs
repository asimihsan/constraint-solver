// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Universal operator and oracle laws, searched by proptest.

use proptest::prelude::{ProptestConfig, Strategy, any, prop_assert, prop_assert_eq, proptest};

use constraint_solver_example_lns_rectangles_hill_climbing::{
    MoveOneRectangle, Position, RectangleArrangement, RectangleRunConfiguration, Size,
    aspect_deviation, climb, conflicting_pairs, connection_distance, random_placement,
};
use constraint_solver_lns::{
    DeterministicRng, LifecycleEvent, RecordingRecorder, ReproducibleRng as _, RunSetupEvaluation,
    TransactionOutcome,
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

fn in_bounds(pos: Position, size: Size) -> bool {
    pos.x + size.width <= GRID.width && pos.y + size.height <= GRID.height
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// The operator law: MoveOneRectangle changes exactly one rectangle,
    /// to a different in-bounds position, and always proposes on a grid
    /// with room to move.
    #[test]
    fn move_one_rectangle_changes_exactly_one_position(
        problem in arbitrary_instance(),
        seed in any::<u64>(),
    ) {
        let mut rng = DeterministicRng::new(seed).fork("operator-law");
        let placement = random_placement(&problem, &mut rng);
        let current = RunSetupEvaluation::evaluate(&problem, placement.clone())
            .into_parts()
            .0;
        let (next, _evidence) = MoveOneRectangle::generate(&problem, &current, &mut rng, 0)
            .expect("every rectangle has room to move on this grid");

        prop_assert_eq!(next.len(), placement.len());
        let changed: Vec<usize> = placement
            .iter()
            .zip(next.iter())
            .enumerate()
            .filter(|(_index, (before, after))| before != after)
            .map(|(index, _positions)| index)
            .collect();
        prop_assert_eq!(changed.len(), 1, "exactly one rectangle must move");
        let index = changed[0];
        prop_assert!(in_bounds(next[index], problem.sizes()[index]));
    }

    /// Translation invariance: sliding the whole layout leaves every
    /// score component unchanged, so no oracle depends on absolute
    /// coordinates.
    #[test]
    fn translation_preserves_the_whole_score(
        problem in arbitrary_instance(),
        seed in any::<u64>(),
        dx in 1_u32..=3,
        dy in 1_u32..=3,
    ) {
        let mut rng = DeterministicRng::new(seed).fork("translation-law");
        let placement = random_placement(&problem, &mut rng);
        // Clamp the requested translation to the layout's actual slack
        // so every generated case is exercised. (The earlier post-hoc
        // validity filter silently skipped the majority of cases,
        // concentrated exactly where boundary bugs would live; a
        // review finding.)
        let slack_x = placement
            .iter()
            .zip(problem.sizes())
            .map(|(pos, size)| GRID.width - (pos.x + size.width))
            .min()
            .unwrap_or(0);
        let slack_y = placement
            .iter()
            .zip(problem.sizes())
            .map(|(pos, size)| GRID.height - (pos.y + size.height))
            .min()
            .unwrap_or(0);
        let (shift_x, shift_y) = (dx.min(slack_x), dy.min(slack_y));
        let translated: Vec<Position> = placement
            .iter()
            .map(|pos| Position {
                x: pos.x + shift_x,
                y: pos.y + shift_y,
            })
            .collect();
        for (pos, size) in translated.iter().zip(problem.sizes()) {
            prop_assert!(in_bounds(*pos, *size), "clamped translation stays in bounds");
        }
        prop_assert_eq!(
            conflicting_pairs(&problem, &placement),
            conflicting_pairs(&problem, &translated)
        );
        prop_assert_eq!(
            connection_distance(&problem, &placement),
            connection_distance(&problem, &translated)
        );
        prop_assert_eq!(
            aspect_deviation(&problem, &placement),
            aspect_deviation(&problem, &translated)
        );
    }

    /// The oracle's range law: conflicts are bounded by all pairs, and
    /// the bound is attained by piling every rectangle onto the origin.
    #[test]
    fn conflicting_pairs_is_bounded_and_attained(problem in arbitrary_instance()) {
        let count = problem.sizes().len();
        let all_pairs: u32 = (0..u32::try_from(count).expect("small")).sum();
        let piled = vec![Position { x: 0, y: 0 }; count];
        prop_assert_eq!(conflicting_pairs(&problem, &piled), all_pairs);
    }

    /// Best-so-far quality never worsens along a run (the engine law,
    /// exercised through a quality-bearing problem for the first time).
    #[test]
    fn best_quality_never_worsens(seed in any::<u64>()) {
        use constraint_solver_lns::DeterministicRng as Rng;
        use std::num::NonZeroU64;
        let problem = super::small_instance();
        let report = climb(
            problem,
            &Rng::new(seed),
            NonZeroU64::new(200).expect("non-zero"),
            RecordingRecorder::<RectangleRunConfiguration, RectangleArrangement>::default(),
        );
        // Bind the law to the whole trajectory, not just the final
        // current == best identity: the per-event best sequence is
        // monotone non-increasing and the report's best is its last
        // value (a review finding hardened this from a final-state
        // check that greedy acceptance satisfies trivially).
        let mut previous_best = None;
        for event in report.recorder().events() {
            let LifecycleEvent::Transaction(transaction) = event else {
                continue;
            };
            let TransactionOutcome::Decided(decision) = &transaction.outcome else {
                continue;
            };
            if let Some(previous) = previous_best {
                prop_assert!(decision.best_score <= previous, "best must never worsen");
            }
            prop_assert!(decision.best_score <= decision.candidate_score);
            previous_best = Some(decision.best_score);
        }
        if let Some(last_best) = previous_best {
            prop_assert_eq!(report.best.score(), last_best);
        }
        prop_assert!(report.best.score() <= report.current.score());
    }
}

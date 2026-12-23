// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn completed_vector(allowance: [u64; 9], used: [u64; 9]) -> Vector {
    Vector::try_from_components(PhaseWorkComponents {
        selection: PhaseWork::decode_completed(
            SelectionUnits(allowance[0]),
            SelectionUnits(used[0]),
        ),
        realization: PhaseWork::decode_completed(
            RealizationUnits(allowance[1]),
            RealizationUnits(used[1]),
        ),
        repair_construction: PhaseWork::decode_completed(
            RepairUnits(allowance[2]),
            RepairUnits(used[2]),
        ),
        backend: PhaseWork::decode_completed(
            BackendSearch {
                candidates: allowance[3],
                restarts: allowance[4],
            },
            BackendSearch {
                candidates: used[3],
                restarts: used[4],
            },
        ),
        materialization: PhaseWork::decode_completed(
            MaterializationWork {
                writes: allowance[5],
                changed_values: allowance[6],
            },
            MaterializationWork {
                writes: used[5],
                changed_values: used[6],
            },
        ),
        evaluation: PhaseWork::decode_completed(
            EvaluationUnits(allowance[7]),
            EvaluationUnits(used[7]),
        ),
        validation: PhaseWork::decode_completed(
            ValidationUnits(allowance[8]),
            ValidationUnits(used[8]),
        ),
    })
    .expect("completed phases form a structurally complete vector")
}

fn remaining_values(
    remaining: &constraint_solver_lns::work::PhaseWorkRemaining<TestWorkSpec>,
) -> [u128; 9] {
    [
        remaining.selection().0.into(),
        remaining.realization().0.into(),
        remaining.repair_construction().0.into(),
        remaining.backend().candidates.into(),
        remaining.backend().restarts.into(),
        remaining.materialization().writes.into(),
        remaining.materialization().changed_values.into(),
        remaining.evaluation().0.into(),
        remaining.validation().0.into(),
    ]
}

proptest! {
    #[test]
    fn two_receipts_conserve_nine_independent_components(
        allowance in proptest::array::uniform9(1_u64..10_001),
        draw_one in proptest::array::uniform9(0_u64..10_001),
        draw_two in proptest::array::uniform9(0_u64..10_001),
    ) {
        let used_one = std::array::from_fn(|index| draw_one[index].min(allowance[index] - 1));
        let after_one = std::array::from_fn(|i| allowance[i] - used_one[i]);
        let used_two = std::array::from_fn(|index| draw_two[index].min(after_one[index] - 1));
        let expected = std::array::from_fn(|i| u128::from(after_one[i] - used_two[i]));
        let initial = budget(allowance);
        let mut replay = CheckedPhaseWorkReplay::new(&initial);
        replay.apply(&completed_vector(allowance, used_one)).expect("first bounded receipt");
        replay.apply(&completed_vector(after_one, used_two)).expect("second bounded receipt");
        prop_assert_eq!(remaining_values(replay.remaining()), expected);
    }
}

#[test]
fn structured_components_cannot_be_swapped_or_dropped() {
    let allowance = [11, 12, 13, 14, 15, 16, 17, 18, 19];
    let used = [1, 2, 3, 4, 5, 6, 7, 8, 9];
    let initial = budget(allowance);
    let mut replay = CheckedPhaseWorkReplay::new(&initial);
    replay
        .apply(&completed_vector(allowance, used))
        .expect("distinct components replay");
    assert_eq!(
        remaining_values(replay.remaining()),
        [10, 10, 10, 10, 10, 10, 10, 10, 10]
    );
}

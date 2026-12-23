// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Canonical structured selection-work composition laws.

use constraint_solver_example_lns_employee_scheduling::{
    ScheduleSelectionArbitrationUsed, ScheduleSelectionCompositionCause, ScheduleUsed,
    SelectionPhase,
};
use constraint_solver_lns::work::{SelectionCompositionError, SelectionSpec as _};
use proptest::prelude::*;

#[test]
fn schedule_composition_preserves_each_named_component() {
    let arbitration = ScheduleSelectionArbitrationUsed { units: 17 };
    let member = ScheduleUsed {
        starts: 1,
        units: 11,
    };

    assert_eq!(
        SelectionPhase::compose(arbitration, member),
        Ok(ScheduleUsed {
            starts: 1,
            units: 28,
        })
    );
}

#[test]
fn schedule_composition_retains_start_overflow_operands() {
    let arbitration = ScheduleSelectionArbitrationUsed { units: u64::MAX };
    let member = ScheduleUsed {
        starts: 1,
        units: 9,
    };

    assert_eq!(
        SelectionPhase::compose(arbitration, member),
        Err(SelectionCompositionError {
            arbitration,
            member,
            cause: ScheduleSelectionCompositionCause::UnitsOverflow,
        })
    );
}

#[test]
fn schedule_composition_retains_unit_overflow_operands() {
    let arbitration = ScheduleSelectionArbitrationUsed { units: 1 };
    let member = ScheduleUsed {
        starts: 1,
        units: u64::MAX,
    };

    assert_eq!(
        SelectionPhase::compose(arbitration, member),
        Err(SelectionCompositionError {
            arbitration,
            member,
            cause: ScheduleSelectionCompositionCause::UnitsOverflow,
        })
    );
}

#[test]
fn schedule_singleton_arbitration_preserves_the_member_start() {
    let arbitration = ScheduleSelectionArbitrationUsed { units: 0 };
    let member = ScheduleUsed {
        starts: 1,
        units: 7,
    };

    assert_eq!(
        SelectionPhase::compose(arbitration, member),
        Ok(ScheduleUsed {
            starts: 1,
            units: 7,
        })
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn schedule_composition_checks_units_and_keeps_only_member_start(
        arbitration_units in any::<u64>(),
        member_starts in any::<u64>(),
        member_units in any::<u64>(),
    ) {
        let arbitration = ScheduleSelectionArbitrationUsed { units: arbitration_units };
        let member = ScheduleUsed { starts: member_starts, units: member_units };
        let actual = SelectionPhase::compose(arbitration, member);

        if let Some(units) = arbitration_units.checked_add(member_units) {
            prop_assert_eq!(actual, Ok(ScheduleUsed { starts: member_starts, units }));
        } else {
            prop_assert_eq!(
                actual,
                Err(SelectionCompositionError {
                    arbitration,
                    member,
                    cause: ScheduleSelectionCompositionCause::UnitsOverflow,
                })
            );
        }
    }
}

/// Mutation control for the structured boundary: the member's start is not
/// an arbitration component and therefore cannot be doubled or dropped.
#[test]
fn schedule_kat_rejects_start_double_count_mutant() {
    let arbitration = ScheduleSelectionArbitrationUsed { units: 2 };
    let member = ScheduleUsed {
        starts: 1,
        units: 3,
    };

    assert_ne!(
        SelectionPhase::compose(arbitration, member),
        Ok(ScheduleUsed {
            starts: 2,
            units: 5,
        }),
        "doubled-start mutant"
    );
}

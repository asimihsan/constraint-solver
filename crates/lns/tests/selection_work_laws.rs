// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Free-standing selection-composition laws and mutation controls.
//!
//! The fixed cases in `selection_work_composition.rs` are conformance KATs.
//! These laws quantify over the counted boundary and pin the three tempting
//! implementation mistakes: dropping arbitration, counting the member twice,
//! and saturating instead of rejecting overflow.

use constraint_solver_lns::work::{
    CountedSelection, CountedSelectionArbitration, CountedSelectionCompositionCause, CountedWork,
    SelectionSpec as _,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn counted_composition_matches_checked_add(arbitration in any::<u64>(), member in any::<u64>()) {
        let result = CountedSelection::compose(
            CountedSelectionArbitration(arbitration),
            CountedWork(member),
        );

        if let Some(total) = arbitration.checked_add(member) {
            prop_assert_eq!(result, Ok(CountedWork(total)));
        } else {
            prop_assert_eq!(
                result,
                Err(constraint_solver_lns::work::SelectionCompositionError {
                    arbitration: CountedSelectionArbitration(arbitration),
                    member: CountedWork(member),
                    cause: CountedSelectionCompositionCause,
                })
            );
        }
    }
}

/// Mutation control: a portfolio arbitrator's work is observable and cannot
/// be silently dropped or replaced by the member's value.
#[test]
fn counted_kats_reject_dropped_and_doubled_work_mutants() {
    let arbitration = CountedSelectionArbitration(7);
    let member = CountedWork(11);
    let actual = CountedSelection::compose(arbitration, member);

    assert_ne!(
        actual,
        Ok(CountedWork(member.0)),
        "dropped-arbitration mutant"
    );
    assert_ne!(
        actual,
        Ok(CountedWork(arbitration.0 + member.0 + member.0)),
        "doubled-member mutant"
    );
}

/// Mutation control: overflowing work is a terminal, operand-rich error;
/// saturating to `u64::MAX` would erase the fact that composition was invalid.
#[test]
fn counted_kats_reject_saturated_overflow_mutant() {
    let arbitration = CountedSelectionArbitration(u64::MAX);
    let member = CountedWork(1);

    let actual = CountedSelection::compose(arbitration, member);
    assert!(actual.is_err(), "saturating-overflow mutant");
    assert_ne!(actual, Ok(CountedWork(u64::MAX)));
}

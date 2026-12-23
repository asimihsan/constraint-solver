// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Conformance KATs for composing portfolio arbitration and member-selection work.
//!
//! The declared CSP is the canonical upstream program for this contract: its
//! selection work is the same counted phase used by the direct graph-colouring
//! example, so the law proves the public generic boundary rather than a
//! portfolio-specific fixture.

use constraint_solver_lns::declared::DeclaredWorkSpec;
use constraint_solver_lns::work::{
    CountedSelection, CountedSelectionArbitration, CountedSelectionCompositionCause, CountedWork,
    SelectionCompositionError, SelectionSpec as _, WorkSpec,
};

#[test]
fn counted_selection_composes_in_phase_order() {
    let composed = CountedSelection::compose(CountedSelectionArbitration(7), CountedWork(11))
        .expect("the two work values fit in the counted domain");

    assert_eq!(composed, CountedWork(18));
}

#[test]
fn counted_selection_retains_exact_overflow_operands() {
    let arbitration = CountedSelectionArbitration(u64::MAX);
    let member = CountedWork(1);

    let error = CountedSelection::compose(arbitration, member)
        .expect_err("composition must reject overflow instead of saturating");

    assert_eq!(
        error,
        SelectionCompositionError {
            arbitration,
            member,
            cause: CountedSelectionCompositionCause,
        }
    );
}

#[test]
fn counted_selection_error_exposes_its_typed_cause_source() {
    let error = CountedSelection::compose(CountedSelectionArbitration(u64::MAX), CountedWork(1))
        .expect_err("composition must reject overflow");

    let source = std::error::Error::source(&error).expect("typed cause is an error source");
    assert!(
        source
            .downcast_ref::<CountedSelectionCompositionCause>()
            .is_some()
    );
}

#[test]
fn declared_csp_uses_the_counted_selection_contract() {
    type Selection = <DeclaredWorkSpec as WorkSpec>::Selection;

    let result = Selection::compose(CountedSelectionArbitration(2), CountedWork(3));

    assert_eq!(result, Ok(CountedWork(5)));
}

#[test]
fn counted_singleton_arbitration_is_the_member_identity() {
    assert_eq!(
        CountedSelection::compose(CountedSelectionArbitration(0), CountedWork(9)),
        Ok(CountedWork(9))
    );
}

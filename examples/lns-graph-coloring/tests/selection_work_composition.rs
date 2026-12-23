// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Public-DX conformance KATs for graph colouring's actual `Problem` work.

use constraint_solver_example_lns_graph_coloring::GraphColouring;
use constraint_solver_lns::Problem;
use constraint_solver_lns::work::{
    CountedSelectionArbitration, CountedSelectionCompositionCause, CountedWork,
    SelectionCompositionError, SelectionSpec as _, WorkSpec,
};

type Selection = <<GraphColouring as Problem>::Work as WorkSpec>::Selection;

#[test]
fn graph_colouring_selection_composes_arbitration_and_member_work() {
    assert_eq!(
        Selection::compose(CountedSelectionArbitration(7), CountedWork(11)),
        Ok(CountedWork(18))
    );
}

#[test]
fn graph_colouring_selection_retains_overflow_operands() {
    let arbitration = CountedSelectionArbitration(u64::MAX);
    let member = CountedWork(1);

    assert_eq!(
        Selection::compose(arbitration, member),
        Err(SelectionCompositionError {
            arbitration,
            member,
            cause: CountedSelectionCompositionCause,
        })
    );
}

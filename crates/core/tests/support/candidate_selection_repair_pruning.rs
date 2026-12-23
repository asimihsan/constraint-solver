// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Scoped candidate-selection repair pruning contract tests.

#![allow(
    clippy::missing_assert_message,
    dead_code,
    unreachable_pub,
    reason = "Contract tests group assertions by named acceptance-criterion helpers."
)]

use constraint_solver_core::{
    CandidateConflict, CandidateSelectionProblem, CandidateSelectionRepairAssemblyError, EntityId,
    NeighborhoodScope, RepairEvidence,
};

use super::candidate_repair_assembly::*;

#[test]
fn frozen_context_pruning_records_all_blockers() {
    let problem = CandidateSelectionProblem::new("multi-blocker-pruning")
        .with_item(item(ROUTE, [ROUTE_DIRECT, ROUTE_DETOUR]))
        .with_item(item(CONTEXT, [CONTEXT_STABLE]))
        .with_item(item(LABEL, [LABEL_NORTH]))
        .with_conflict(CandidateConflict::new(
            reference(ROUTE, ROUTE_DETOUR),
            reference(CONTEXT, CONTEXT_STABLE),
        ))
        .with_conflict(CandidateConflict::new(
            reference(ROUTE, ROUTE_DETOUR),
            reference(LABEL, LABEL_NORTH),
        ));
    let scope = NeighborhoodScope::new("multi-blocker", vec![EntityId::from(ROUTE)])
        .with_frozen_entities(vec![EntityId::from(CONTEXT), EntityId::from(LABEL)]);
    let validated = assemble(problem, reference_assignment(), scope)
        .validate()
        .expect("multi-blocker repair should validate");
    let pruning = validated.frozen_conflict_pruning();

    assert_eq!(
        pruning.frozen_blocker_count_for(&reference(ROUTE, ROUTE_DETOUR)),
        2
    );
    assert!(
        pruning
            .frozen_blockers_for(&reference(ROUTE, ROUTE_DETOUR))
            .any(|blocker| blocker == &reference(CONTEXT, CONTEXT_STABLE))
    );
    assert!(
        pruning
            .frozen_blockers_for(&reference(ROUTE, ROUTE_DETOUR))
            .any(|blocker| blocker == &reference(LABEL, LABEL_NORTH))
    );

    let assembly = validated.assemble(current_score_fixture());
    assert!(assembly.subproblem.evidence.contains(
        &RepairEvidence::CandidateSelectionFrozenConflictPrunedCandidateCount { count: 1 }
    ));
    assert!(
        assembly.subproblem.evidence.contains(
            &RepairEvidence::CandidateSelectionFrozenConflictPrunedPairCount { count: 2 }
        )
    );
    assert!(assembly.report.evidence.contains(
        &RepairEvidence::CandidateSelectionFrozenConflictPruned {
            pruned: reference(ROUTE, ROUTE_DETOUR),
            frozen: reference(LABEL, LABEL_NORTH),
        }
    ));
}

#[test]
fn frozen_context_pruning_that_empties_free_item_fails_closed() {
    let problem = CandidateSelectionProblem::new("empty-after-pruning")
        .with_item(item(ROUTE, [ROUTE_DETOUR]))
        .with_item(item(CONTEXT, [CONTEXT_STABLE]))
        .with_conflict(CandidateConflict::new(
            reference(ROUTE, ROUTE_DETOUR),
            reference(CONTEXT, CONTEXT_STABLE),
        ));
    let scope = NeighborhoodScope::new("empty-after-pruning", vec![EntityId::from(ROUTE)])
        .with_frozen_entities(vec![EntityId::from(CONTEXT)]);

    assert_eq!(
        assemble(problem, reference_assignment(), scope)
            .validate()
            .expect_err("free item emptied by frozen context should fail"),
        CandidateSelectionRepairAssemblyError::EmptyFreeCandidateSet {
            item: EntityId::from(ROUTE),
        }
    );
}

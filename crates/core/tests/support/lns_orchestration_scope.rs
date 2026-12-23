// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Scope/orchestration contract tests kept separate from backend fixtures.

use super::*;

struct WiderRequestedNeighborhoodSelector {
    emitted: bool,
}

impl NeighborhoodSelector<ToyLnsProblem> for WiderRequestedNeighborhoodSelector {
    fn select(
        &mut self,
        _problem: &ToyLnsProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        if self.emitted {
            return None;
        }
        self.emitted = true;
        Some(Neighborhood::new(
            "wider-requested-neighborhood",
            vec![
                EntityId::from(FOCUS),
                EntityId::from("entity:requested-only"),
            ],
        ))
    }
}

#[test]
fn lns_applies_assignment_and_accepts_domain_improvement() {
    let mut problem = ToyLnsProblem::new(2);
    let mut selector = SingleNeighborhoodSelector { emitted: false };
    let backend = ScriptedRepair::Assignment {
        focus: 0,
        estimate: normalized_score(99, 99).score,
    };
    let report = run_lns(
        &mut problem,
        &mut selector,
        &RepairBackendBatchAdapter::new(&backend),
        LnsOptions::synthetic(11, 1),
    )
    .expect("LNS run should succeed");
    assert_eq!(problem.focus, 0);
    assert_eq!(problem.frozen, 7);
    assert_eq!(report.fixture, "toy-lns");
    assert_eq!(report.seed, 11);
    assert_eq!(report.outcome, SearchOutcome::BestKnown);
    assert_eq!(report.accepted_count, 1);
    assert_eq!(report.rejected_count, 0);
    assert_eq!(report.seed_score.score.values()[0], 2);
    assert_eq!(report.returned_score.score.values()[0], 0);
    assert_eq!(report.iterations.len(), 1);
    let iteration = &report.iterations[0];
    assert_eq!(iteration.backend, "scripted");
    assert!(iteration.backend_capabilities.finite_domain_variables);
    assert_repaired_iteration_scope(iteration);
    assert_scripted_diagnostic(&iteration.backend_evidence);
    assert_eq!(
        iteration.repair_score_estimate,
        Some(normalized_score(99, 99).score)
    );
    assert_eq!(
        iteration
            .post_apply_score
            .as_ref()
            .map(|score| score.score.values()[0]),
        Some(0)
    );
    assert_eq!(
        iteration.score_delta.as_ref().map(|delta| delta.values[0]),
        Some(-2)
    );
    assert!(iteration.accepted);
    assert_eq!(
        iteration.neighborhood.frozen_entities,
        vec![EntityId::from(FROZEN)]
    );
}

#[test]
fn lns_filters_repair_assignments_to_free_entities() {
    let mut problem = ToyLnsProblem::new(2);
    let mut selector = SingleNeighborhoodSelector { emitted: false };
    let backend = ScriptedRepair::AssignmentWithFrozen {
        focus: 0,
        frozen: 99,
        estimate: normalized_score(0, 0).score,
    };
    let report = run_lns(
        &mut problem,
        &mut selector,
        &RepairBackendBatchAdapter::new(&backend),
        LnsOptions::synthetic(11, 1),
    )
    .expect("LNS run should succeed");
    assert_eq!(problem.focus, 0);
    assert_eq!(problem.frozen, 7);
    assert_eq!(report.accepted_count, 1);
    let evidence = &report.iterations[0].backend_evidence;
    assert_scripted_diagnostic(evidence);
    assert!(
        evidence.contains(&RepairEvidence::LnsFilteredOutOfNeighborhoodAssignments { count: 1 }),
        "LNS evidence should report assignments filtered outside the repair neighborhood"
    );
}

#[test]
fn orchestration_keeps_requested_scope_distinct_from_realized_built_scope() {
    let mut problem = ToyLnsProblem::new(2).with_narrow_scope();
    let mut selector = WiderRequestedNeighborhoodSelector { emitted: false };
    let backend = ScriptedRepair::Assignment {
        focus: 0,
        estimate: normalized_score(0, 0).score,
    };
    let report = run_lns(
        &mut problem,
        &mut selector,
        &RepairBackendBatchAdapter::new(&backend),
        LnsOptions::synthetic(11, 1),
    )
    .expect("LNS run should succeed");
    let iteration = &report.iterations[0];
    let realized = iteration
        .repair_status
        .scope()
        .expect("constructed repair should retain realized scope");
    assert_eq!(realized.free_entities(), &[EntityId::from(FOCUS)]);
    let feedback = NeighborhoodFeedback::from_iteration(
        iteration,
        NeighborhoodOutcomeKind::AcceptedImprovement,
        1,
    );
    let credit = OperatorCreditAssignment::from_feedback(&feedback);
    assert_eq!(credit.requested_scope_entity_count, Some(2));
}

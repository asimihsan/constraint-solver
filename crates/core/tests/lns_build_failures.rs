// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS repair-build failure contract tests.

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use std::{cell::Cell, rc::Rc};

use constraint_solver_core::{
    EntityId, LnsOptions, LnsProblem, LnsRepairBuildFailure, LnsRepairBuildFailureKind,
    LnsRepairStatus, Neighborhood, NeighborhoodSelector, RepairEvidence, StopReason,
    repair::{
        RepairBackend, RepairBackendBatchAdapter, RepairCapabilities, RepairResult,
        RepairSubproblem,
    },
    run_lns,
};
use evidence_sink::Diagnostic;
use serde_json::json;

#[path = "support/candidate_repair_assembly.rs"]
pub mod candidate_repair_assembly;

use candidate_repair_assembly::{ScopedCandidateDomain, diagram_scope};
use constraint_solver_core::CandidateSelectionRepairAssemblyError;

const FOCUS: &str = "entity:focus";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct BuildFailingProblem {
    applied: bool,
}

impl LnsProblem for BuildFailingProblem {
    type RepairUndo = ();
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "build-failing-lns"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        normalized_score(1, 0)
    }

    fn build_repair_subproblem(
        &self,
        _neighborhood: &Neighborhood,
    ) -> Result<RepairSubproblem, LnsRepairBuildFailure> {
        Err(
            CandidateSelectionRepairAssemblyError::MissingFrozenCandidate {
                item: EntityId::from("entity:frozen"),
                candidate: EntityId::from("candidate:missing"),
            }
            .into_lns_build_failure(),
        )
    }

    fn apply_repair_assignment(
        &mut self,
        _context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        self.applied = true;
    }

    fn undo_repair_assignment(&mut self, _undo: Self::RepairUndo) {}
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct FixedNeighborhood {
    neighborhood: Option<Neighborhood>,
    emitted: bool,
}

impl FixedNeighborhood {
    const fn new(neighborhood: Neighborhood) -> Self {
        Self {
            neighborhood: Some(neighborhood),
            emitted: false,
        }
    }
}

impl<P> NeighborhoodSelector<P> for FixedNeighborhood {
    fn select(&mut self, _problem: &P, _iteration: u64, _seed: u64) -> Option<Neighborhood> {
        if self.emitted {
            return None;
        }
        self.emitted = true;
        self.neighborhood.take()
    }
}

struct CountingBackend {
    repair_calls: Rc<Cell<u32>>,
}

impl CountingBackend {
    const fn new(repair_calls: Rc<Cell<u32>>) -> Self {
        Self { repair_calls }
    }
}

impl RepairBackend for CountingBackend {
    fn backend_slot(&self) -> constraint_solver_model::BackendSlot {
        constraint_solver_model::BackendSlot::new(25)
    }
    fn backend_name(&self) -> &'static str {
        "counting"
    }

    fn capabilities(&self) -> RepairCapabilities {
        RepairCapabilities {
            finite_domain_variables: true,
            deterministic_limits: true,
            ..RepairCapabilities::default()
        }
    }

    fn repair(&self, _subproblem: &RepairSubproblem) -> RepairResult {
        self.repair_calls.set(self.repair_calls.get() + 1);
        RepairResult::Timeout
    }
}

struct InfeasibleBackend {
    repair_calls: Rc<Cell<u32>>,
}

impl InfeasibleBackend {
    const fn new(repair_calls: Rc<Cell<u32>>) -> Self {
        Self { repair_calls }
    }
}

impl RepairBackend for InfeasibleBackend {
    fn backend_slot(&self) -> constraint_solver_model::BackendSlot {
        constraint_solver_model::BackendSlot::new(26)
    }
    fn backend_name(&self) -> &'static str {
        "infeasible"
    }

    fn capabilities(&self) -> RepairCapabilities {
        RepairCapabilities {
            candidate_selection_variables: true,
            hard_constraints: true,
            deterministic_limits: true,
            evidence: true,
            ..RepairCapabilities::default()
        }
    }

    fn repair(&self, _subproblem: &RepairSubproblem) -> RepairResult {
        self.repair_calls.set(self.repair_calls.get() + 1);
        RepairResult::Infeasible { core: Vec::new() }
    }
}

#[test]
fn lns_records_build_failure_without_calling_repair_backend() {
    let mut problem = BuildFailingProblem::default();
    let mut selector = FixedNeighborhood::new(Neighborhood::new(
        "build-failing-neighborhood",
        vec![EntityId::from(FOCUS)],
    ));
    let repair_calls = Rc::new(Cell::new(0));
    let backend = CountingBackend::new(Rc::clone(&repair_calls));

    let report = run_lns(
        &mut problem,
        &mut selector,
        &RepairBackendBatchAdapter::new(&backend),
        LnsOptions::synthetic(17, 1),
    )
    .expect("LNS run should succeed");

    let expected_cause = CandidateSelectionRepairAssemblyError::MissingFrozenCandidate {
        item: EntityId::from("entity:frozen"),
        candidate: EntityId::from("candidate:missing"),
    };
    let expected_failure = expected_cause.clone().into_lns_build_failure();

    assert_eq!(repair_calls.get(), 0);
    assert!(!problem.applied);
    assert_eq!(report.stop_reason, StopReason::NoAcceptedMove);
    assert_eq!(report.accepted_count, 0);
    assert_eq!(report.rejected_count, 0);
    assert_eq!(report.iterations.len(), 1);
    assert_eq!(
        report.iterations[0].repair_status,
        LnsRepairStatus::BuildFailed {
            failure: expected_failure.into_evidence()
        }
    );
    assert!(report.iterations[0].repair_status.scope().is_none());
    assert_eq!(
        report.iterations[0].backend_evidence,
        Vec::<constraint_solver_core::RepairEvidence>::new()
    );

    let wire = serde_json::to_value(&report).expect("report serializes");
    let decoded: constraint_solver_core::LnsReport =
        serde_json::from_value(wire).expect("report deserializes");
    assert_eq!(report, decoded, "whole report preserves the typed failure");
    let LnsRepairStatus::BuildFailed {
        failure: decoded_failure,
    } = &decoded.iterations[0].repair_status
    else {
        panic!("expected build failure after report decode");
    };
    let expected_diagnostic = serde_json::to_value(Diagnostic::of((), &expected_cause))
        .expect("direct diagnostic serializes");
    assert_eq!(
        serde_json::to_value(decoded_failure).expect("decoded failure serializes"),
        expected_diagnostic,
        "report serde must retain the complete multi-operand diagnostic"
    );
}

#[test]
fn build_failure_transport_is_exact_and_rejects_unknown_or_malformed_classes() {
    let cause = CandidateSelectionRepairAssemblyError::MissingFrozenCandidate {
        item: EntityId::from("entity:frozen"),
        candidate: EntityId::from("candidate:missing"),
    };
    let failure = cause.clone().into_lns_build_failure();
    let expected =
        serde_json::to_value(Diagnostic::of((), &cause)).expect("direct diagnostic serializes");
    assert_eq!(
        serde_json::to_value(&failure).expect("sealed failure serializes"),
        expected,
        "transport must equal complete Diagnostic::of serialization"
    );
    assert_eq!(
        failure.kind(),
        LnsRepairBuildFailureKind::InvalidReferenceAssignment
    );
    assert_eq!(
        serde_json::from_value::<constraint_solver_core::LnsRepairBuildFailureEvidence>(
            expected.clone()
        )
        .expect("valid diagnostic decodes"),
        failure.into_evidence()
    );

    let mut retired_class = expected.clone();
    let retired_name = ["invalid-inc", "umbent"].concat();
    retired_class["class"] = json!(format!(
        "constraint-solver.lns-repair-build-failure.{retired_name}"
    ));
    assert!(
        serde_json::from_value::<constraint_solver_core::LnsRepairBuildFailureEvidence>(
            retired_class
        )
        .is_err(),
        "the retired routing class must not be accepted"
    );

    let mut unknown_class = expected.clone();
    unknown_class["class"] = json!("constraint-solver.lns-repair-build-failure.unknown");
    assert!(
        serde_json::from_value::<constraint_solver_core::LnsRepairBuildFailureEvidence>(
            unknown_class
        )
        .is_err(),
        "unknown class must not route to a plausible category"
    );

    let mut malformed = expected;
    malformed
        .as_object_mut()
        .expect("diagnostic object")
        .remove("evidence");
    assert!(
        serde_json::from_value::<constraint_solver_core::LnsRepairBuildFailureEvidence>(malformed)
            .is_err(),
        "missing evidence must fail at the transport boundary"
    );
}

#[test]
fn lns_preserves_subproblem_evidence_for_backend_failure_statuses() {
    let mut problem = ScopedCandidateDomain::new();
    let mut selector = FixedNeighborhood::new(diagram_scope());
    let repair_calls = Rc::new(Cell::new(0));
    let backend = InfeasibleBackend::new(Rc::clone(&repair_calls));

    let report = run_lns(
        &mut problem,
        &mut selector,
        &RepairBackendBatchAdapter::new(&backend),
        LnsOptions::synthetic(17, 1),
    )
    .expect("LNS run should succeed");

    assert_eq!(repair_calls.get(), 1);
    assert_eq!(report.iterations.len(), 1);
    assert!(matches!(
        report.iterations[0].repair_status,
        LnsRepairStatus::Built {
            outcome: constraint_solver_core::LnsBuiltRepairStatus::Infeasible { .. },
            ..
        }
    ));
    assert!(report.iterations[0].backend_evidence.contains(
        &RepairEvidence::CandidateSelectionRepairSourceModel {
            name: "diagram-placement-route-full".to_owned(),
        }
    ));
    assert!(
        report.iterations[0]
            .backend_evidence
            .contains(&RepairEvidence::ScopedCandidateSelectionItemCount { count: 2 })
    );
    assert!(
        report.iterations[0]
            .backend_evidence
            .contains(&RepairEvidence::FrozenCandidateSelectionAssignmentCount { count: 1 })
    );
    assert!(report.iterations[0].backend_evidence.contains(
        &RepairEvidence::CandidateSelectionFrozenConflictPrunedCandidateCount { count: 1 }
    ));
    assert_eq!(
        report.iterations[0]
            .repair_status
            .scope()
            .expect("built repair should retain its scope")
            .frozen_entities()
            .len(),
        1
    );
    assert!(report.iterations[0].backend_evidence.iter().any(
        |evidence| matches!(evidence, RepairEvidence::SourceLabel { label } if label.as_str() == "route-options:domain-generated-manhattan")
    ));
}

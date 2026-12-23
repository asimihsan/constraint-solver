// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Canonical production-path pre-LNS fixture shared by native and browser WASM.

#![expect(
    clippy::expect_used,
    unreachable_pub,
    reason = "shared cross-target fixture fails loudly and exposes sibling-test helpers"
)]

use constraint_solver_core::*;
use serde::Serialize;

use crate::lns_memory_support::FOCUS;
use crate::lns_multi_repair_support::{BatchBackend, MultiRepairProblem, NamedSelector};

#[derive(Serialize)]
struct CanonicalFixture {
    stream: LnsDecisionStream,
    selections: Vec<PreLnsSelectionRecord>,
    resources: PreLnsResourceLimitsV1,
    final_focus: i64,
}

struct SeedHeuristic {
    id: LnsOperatorId,
}

impl PreLnsHeuristic<MultiRepairProblem> for SeedHeuristic {
    fn operator_id(&self) -> &LnsOperatorId {
        &self.id
    }

    fn max_drafts_per_visit(&self) -> u64 {
        3
    }

    fn propose(
        &mut self,
        _problem: &MultiRepairProblem,
        _scope: &PreLnsAssignmentScope,
        context: &mut OperatorWorkContext,
    ) -> Result<Vec<OperatorCandidateDraft>, PreLnsHeuristicError> {
        context.reserve_draft_attempts(3)?;
        let _draw: u64 = context.rng().next_u64();
        Ok([8_i64, 4, 6]
            .into_iter()
            .map(|value| {
                let mut assignment = CpAssignment::default();
                assignment.insert(EntityId::from(FOCUS), value);
                OperatorCandidateDraft {
                    assignment: RepairAssignment::FiniteDomain(assignment),
                    source_label: SourceLabel::from("pre-lns:parity"),
                    domain_evidence: Vec::new(),
                }
            })
            .collect())
    }
}

#[derive(Default)]
struct NoopObserver;

impl LnsLifecycleObserver for NoopObserver {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}
}

/// Returns exact production fixture bytes on the current target.
pub fn canonical_bytes() -> Vec<u8> {
    serde_json::to_vec(&fixture()).expect("canonical pre-LNS fixture serializes")
}

/// Confirms the fixture traversed both canonical pre-LNS record families.
pub fn production_path_is_present() -> bool {
    let fixture = fixture();
    fixture.stream.operator_visits().count() == 1
        && fixture
            .stream
            .events
            .iter()
            .any(|event| matches!(event, LnsDecisionEvent::PreLnsSelectionTransition(_)))
        && fixture.final_focus == 4
}

fn fixture() -> CanonicalFixture {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(Vec::new());
    let mut registries = OperatorLifecycleRegistries::new(
        PreLnsRegistry::new(vec![Box::new(SeedHeuristic {
            id: LnsOperatorId::from("seed:parity"),
        })])
        .expect("valid pre-LNS registry"),
        ProposalRefinerRegistry::new(Vec::new()).expect("empty refinement registry"),
    );
    let mut options = LnsOptions::synthetic(71, 0);
    options.pre_lns_operators = PreLnsOperatorScheduleConfig {
        entries: vec![PreLnsOperatorScheduleEntry::enabled(
            LnsOperatorId::from("seed:parity"),
            3,
            3,
        )],
        max_retained_snapshot_bytes: 0x0010_0000,
    };
    let report = run_lns_with_decision_evidence_and_operators(
        &mut problem,
        &mut selector,
        &BatchBackend::new(Vec::new()),
        options,
        LnsDecisionEvidenceContext::new("run:pre-lns-parity", "config:pre-lns-parity")
            .expect("valid context"),
        &mut registries,
        &mut NoopObserver,
    )
    .expect("production pre-LNS run");
    CanonicalFixture {
        stream: report.decision_stream.expect("canonical stream"),
        selections: report.pre_lns_selections,
        resources: report.pre_lns_resources.expect("resource evidence"),
        final_focus: problem.focus,
    }
}

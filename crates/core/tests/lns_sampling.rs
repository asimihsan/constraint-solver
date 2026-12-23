// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS neighborhood sampling and repair-budget allocation tests.

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use std::{cell::RefCell, num::NonZeroUsize, rc::Rc};

use constraint_solver_core::{
    CompactLogObservabilitySink, CpAssignment, CpSolveBudget, EntityId, LnsObservabilityOptions,
    LnsObservabilityRecords, LnsOptions, LnsProblem, Neighborhood, NeighborhoodCandidate,
    NeighborhoodSampler, ObservabilityFieldKey, ObservabilityProjection as _,
    ObservabilitySink as _, RepairAssignment, RepairBatch, RepairBatchBackend, RepairCapabilities,
    RepairEvidence, RepairMode, RepairPoolOptions, RepairResult, RepairSubproblem, RunMetadata,
    RunTier, SamplingNeighborhoodSelector, run_lns,
};

const FOCUS: &str = "entity:focus";

#[derive(Clone, Debug, Eq, PartialEq)]
struct SamplingToy {
    focus: i64,
}

impl SamplingToy {
    const fn new(focus: i64) -> Self {
        Self { focus }
    }
}

impl LnsProblem for SamplingToy {
    type RepairUndo = i64;
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "sampling-toy"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        normalized_score(self.focus.abs(), 0)
    }

    fn apply_repair_assignment(
        &mut self,
        context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        let assignment = context.assignment;
        let undo = self.focus;
        let RepairAssignment::FiniteDomain(repair_assignment) = assignment else {
            return undo;
        };
        if let Some(value) = repair_assignment.get(FOCUS) {
            self.focus = value;
        }
        undo
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        self.focus = undo;
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ScriptedSampler {
    id: &'static str,
    candidates: Vec<NeighborhoodCandidate>,
    feedback_count: Rc<RefCell<usize>>,
}

impl ScriptedSampler {
    const fn new(
        id: &'static str,
        candidates: Vec<NeighborhoodCandidate>,
        feedback_count: Rc<RefCell<usize>>,
    ) -> Self {
        Self {
            id,
            candidates,
            feedback_count,
        }
    }
}

impl NeighborhoodSampler<SamplingToy> for ScriptedSampler {
    fn sampler_id(&self) -> &str {
        self.id
    }

    fn sample(
        &mut self,
        _problem: &SamplingToy,
        _iteration: u64,
        _seed: u64,
    ) -> Vec<NeighborhoodCandidate> {
        self.candidates.clone()
    }

    fn feedback(&mut self, _feedback: &constraint_solver_core::NeighborhoodFeedback) {
        *self.feedback_count.borrow_mut() += 1;
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct BackendCall {
    subproblem: String,
    requested_candidate_count: usize,
    budget: CpSolveBudget,
    mode: RepairMode,
}

#[derive(Clone, Debug, Default)]
struct RecordingBackend {
    calls: Rc<RefCell<Vec<BackendCall>>>,
}

impl RepairBatchBackend for RecordingBackend {
    fn batch_backend_name(&self) -> &'static str {
        "sampling-backend"
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        RepairCapabilities {
            finite_domain_variables: true,
            hard_constraints: true,
            weighted_objective: true,
            evidence: true,
            deterministic_limits: true,
            ..RepairCapabilities::default()
        }
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        self.calls.borrow_mut().push(BackendCall {
            subproblem: subproblem.name.clone(),
            requested_candidate_count: subproblem.repair_pool.max_candidate_count(),
            budget: subproblem.budget,
            mode: subproblem.mode,
        });
        RepairBatch::from_repair_result(
            self.batch_backend_name(),
            subproblem,
            repaired_focus(subproblem, if subproblem.name == "good" { 0 } else { 9 }),
        )
    }
}

fn repaired_focus(subproblem: &RepairSubproblem, focus: i64) -> RepairResult {
    let mut assignment = CpAssignment::default();
    assignment.insert(EntityId::from(FOCUS), focus);
    RepairResult::Repaired {
        evidence: vec![RepairEvidence::backend_diagnostic(format!(
            "sampling-backend:{}",
            subproblem.name
        ))],
        assignment: RepairAssignment::FiniteDomain(assignment),
        score_estimate: Some(normalized_score(focus.abs(), 0).score),
    }
}

#[test]
fn sampling_ranker_selects_one_neighborhood_and_only_repairs_selected_scope() {
    let route_feedback = Rc::new(RefCell::new(0));
    let placement_feedback = Rc::new(RefCell::new(0));
    let route_candidate = NeighborhoodCandidate::new(
        "sample:route-only",
        "route-only",
        Neighborhood::new("bad", vec![EntityId::from(FOCUS)])
            .with_reason("route-only current-grid repair"),
    )
    .with_repair_pool(RepairPoolOptions::one());
    let placement_candidate = NeighborhoodCandidate::new(
        "sample:placement-reroute",
        "placement-then-reroute",
        Neighborhood::new("good", vec![EntityId::from(FOCUS)])
            .with_source_label("placement-options:domain-generated")
            .with_reason("placement then reroute repair"),
    )
    .with_relationship_edge_count(3)
    .with_failure_hint_count(1)
    .with_repair_mode(RepairMode::BoundedImprovement)
    .with_repair_budget(CpSolveBudget::assignment_limit(10))
    .with_repair_pool(repair_pool_up_to(4));
    let mut selector = SamplingNeighborhoodSelector::deterministic("sampling-selector")
        .with_sampler(ScriptedSampler::new(
            "route-only",
            vec![route_candidate],
            Rc::clone(&route_feedback),
        ))
        .with_sampler(ScriptedSampler::new(
            "placement-sampler",
            vec![placement_candidate],
            Rc::clone(&placement_feedback),
        ));
    let backend = RecordingBackend::default();
    let mut problem = SamplingToy::new(5);

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(41, 1),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus, 0);
    assert_eq!(report.iterations.len(), 1);
    assert_eq!(report.iterations[0].neighborhood.name, "good");
    assert_eq!(
        backend.calls.borrow().as_slice(),
        &[BackendCall {
            subproblem: "good".to_owned(),
            requested_candidate_count: 4,
            budget: CpSolveBudget::assignment_limit(10),
            mode: RepairMode::BoundedImprovement,
        }],
        "non-selected sampled neighborhoods must not run repair"
    );
    assert_eq!(
        *route_feedback.borrow(),
        0,
        "non-selected sampler should not receive selected-neighborhood feedback"
    );
    assert_eq!(*placement_feedback.borrow(), 1);

    let decision = report.iterations[0]
        .neighborhood
        .sampling_decision
        .as_ref()
        .expect("selected neighborhood should carry sampling decision");
    assert_eq!(decision.sampled_count, 2);
    assert_eq!(decision.selected_count, 1);
    assert_eq!(decision.rejected_count, 1);
    assert_eq!(
        decision.selected_sample_id.as_str(),
        "sample:placement-reroute"
    );
    assert_eq!(
        decision
            .selected_allocation()
            .map(constraint_solver_core::AllocatedRepairBudget::requested_candidate_count),
        Some(4)
    );
    let selected_record = decision
        .selected_record()
        .expect("selected sampling record should exist");
    assert_eq!(
        selected_record.ranking.features.destroy_family.as_str(),
        "placement-then-reroute"
    );
    assert_eq!(
        selected_record.ranking.features.producer_sampler.as_str(),
        "placement-sampler"
    );
    assert!(
        decision.records.iter().any(|record| {
            !record.selected
                && record.ranking.features.sample_id.as_str() == "sample:route-only"
                && record.rejection_reason
                    == Some(constraint_solver_core::NeighborhoodSamplingRejectionReason::LowerRank)
        }),
        "rejected sampled neighborhoods should remain visible as typed evidence"
    );
}

#[test]
fn sampling_decision_projects_to_observability_sinks() {
    let route_feedback = Rc::new(RefCell::new(0));
    let placement_feedback = Rc::new(RefCell::new(0));
    let route_candidate = NeighborhoodCandidate::new(
        "sample:route-only",
        "route-only",
        Neighborhood::new("bad", vec![EntityId::from(FOCUS)]),
    );
    let placement_candidate = NeighborhoodCandidate::new(
        "sample:placement-reroute",
        "placement-then-reroute",
        Neighborhood::new("good", vec![EntityId::from(FOCUS)]),
    )
    .with_relationship_edge_count(2)
    .with_repair_pool(repair_pool_up_to(3));
    let mut selector = SamplingNeighborhoodSelector::deterministic("sampling-selector")
        .with_sampler(ScriptedSampler::new(
            "route-only",
            vec![route_candidate],
            route_feedback,
        ))
        .with_sampler(ScriptedSampler::new(
            "placement-then-reroute",
            vec![placement_candidate],
            placement_feedback,
        ));
    let backend = RecordingBackend::default();
    let mut problem = SamplingToy::new(5);
    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(43, 1),
    )
    .expect("LNS run should succeed");
    let records = LnsObservabilityRecords::from_report(
        &report,
        LnsObservabilityOptions::new(RunMetadata::new(
            "lns-sampling",
            "projection",
            "hash:lns-sampling",
            43,
            RunTier::Dev,
        )),
    );
    let iteration = &records.iterations[0];
    let trace = iteration.trace_event();

    assert_field(&trace, ObservabilityFieldKey::SampledNeighborhoodCount, "2");
    assert_field(
        &trace,
        ObservabilityFieldKey::SelectedNeighborhoodCount,
        "1",
    );
    assert_field(
        &trace,
        ObservabilityFieldKey::RejectedNeighborhoodCount,
        "1",
    );
    assert_field(
        &trace,
        ObservabilityFieldKey::SelectedNeighborhoodSampleId,
        "sample:placement-reroute",
    );
    assert_field(
        &trace,
        ObservabilityFieldKey::RequestedRepairCandidateCount,
        "3",
    );

    let mut log_sink = CompactLogObservabilitySink::new(Vec::new());
    assert_eq!(
        log_sink
            .observe(iteration)
            .map_err(|error| error.to_string()),
        Ok(()),
        "log sink should accept projected sampling row"
    );
    let log = String::from_utf8_lossy(&log_sink.into_inner()).into_owned();
    assert!(log.contains("sampled-neighborhood-count=2"));
    assert!(log.contains("selected-neighborhood-sample-id=sample:placement-reroute"));
    assert!(log.contains("requested-repair-candidate-count=3"));
}

const fn repair_pool_up_to(max_candidate_count: usize) -> RepairPoolOptions {
    let requested = if let Some(value) = NonZeroUsize::new(max_candidate_count) {
        value
    } else {
        NonZeroUsize::MIN
    };
    RepairPoolOptions::up_to(requested)
}

fn assert_field(
    trace: &constraint_solver_core::ObservabilityTraceEvent,
    key: ObservabilityFieldKey,
    expected: &str,
) {
    let actual = trace
        .fields
        .iter()
        .find(|field| field.key == key)
        .map(|field| field.value.label());
    assert_eq!(actual.as_deref(), Some(expected), "field {}", key.label());
}

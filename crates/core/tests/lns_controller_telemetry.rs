// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Controller-ready LNS telemetry tests.

#![expect(
    clippy::expect_used,
    reason = "test fixtures should fail loudly and keep structural assertions dense"
)]

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use constraint_solver_core::{
    CONTROLLER_FEATURE_SCHEMA_VERSION, CheckerStatus, ControllerObservation,
    ControllerObservationError, ControllerObservationInput, ControllerPolicyKind, CpAssignment,
    DestroyOperatorKind, EntityId, LnsOperatorAction, LnsOperatorSelector, LnsOptions, LnsProblem,
    Neighborhood, NeighborhoodFeedback, NeighborhoodOutcomeKind, NeighborhoodSelector,
    ObservabilityEventName, ObservabilityFieldKey, ObservabilityProjection as _,
    OperatorRewardLedger, OperatorRewardObservation, OperatorSelectionPolicy,
    OperatorSelectionPolicyKind, OperatorSelectionSlot, RepairAssignment, RepairBatch,
    RepairBatchBackend, RepairCapabilities, RepairEvidence, RepairResult, RepairSubproblem,
    RewardEffort, RunMetadata, RunTier, StopReason, run_lns,
};

const FOCUS: &str = "entity:focus";

#[test]
fn controller_observation_serializes_deterministically_and_joins_rewards() {
    let report = fixed_seed_report();
    let run = run_metadata(report.seed);
    let first_iteration = report
        .iterations
        .first()
        .expect("fixed-seed report should retain an iteration")
        .iteration;
    let observation_id = ControllerObservation::id_for(&run, first_iteration);
    let reward_events = reward_events_for_observation(&run, &report, observation_id);

    let observation = observation_from_report(&run, &report, &reward_events);
    let encoded_once =
        serde_json::to_string_pretty(&observation).expect("observation should serialize");
    let encoded_twice =
        serde_json::to_string_pretty(&observation).expect("observation should serialize again");

    assert_eq!(encoded_once, encoded_twice);
    assert_eq!(
        observation.feature_schema_version(),
        CONTROLLER_FEATURE_SCHEMA_VERSION
    );
    assert_eq!(observation.rewards.len(), 1);
    assert_eq!(
        observation.rewards[0]
            .join_keys
            .controller_observation_id
            .as_ref(),
        Some(&observation.observation_id)
    );
    assert!(
        observation
            .action_set_fingerprint
            .as_ref()
            .expect("operator decision should expose an action-set fingerprint")
            .as_str()
            .starts_with("controller-action-set-v1")
    );
}

#[test]
fn controller_observation_rejects_the_previous_feature_schema() {
    let report = fixed_seed_report();
    let run = run_metadata(report.seed);
    let observation = observation_from_report(&run, &report, &[]);
    let mut wire = serde_json::to_value(&observation).expect("current observation serializes");
    assert_eq!(wire["feature_schema_version"], 4_u32);
    assert_eq!(
        serde_json::from_value::<ControllerObservation>(wire.clone())
            .expect("current observation decodes"),
        observation,
    );

    wire["feature_schema_version"] = serde_json::json!(3_u32);
    let error = serde_json::from_value::<ControllerObservation>(wire)
        .expect_err("an otherwise valid feature row with version 3 is unsupported");
    assert!(
        error
            .to_string()
            .contains("unsupported controller feature schema version 3")
    );
}

#[test]
fn controller_observation_projects_fixed_seed_lns_selector_evidence() {
    let report = fixed_seed_report();
    let run = run_metadata(report.seed);

    let observation = observation_from_report(&run, &report, &[]);
    let decision = observation
        .decision
        .as_ref()
        .expect("operator selector should project decision evidence");
    let selected_action = observation
        .selected_action
        .as_ref()
        .expect("operator selector should project selected action");

    assert_eq!(report.stop_reason, StopReason::IterationLimit);
    assert_eq!(observation.replay.run_seed, run.seed);
    assert_eq!(observation.replay.report_seed, report.seed);
    assert!(observation.replay.rng.is_some());
    assert_eq!(
        observation.policy.kind,
        ControllerPolicyKind::SolverOperatorSelection {
            policy: OperatorSelectionPolicyKind::SegmentedRoulette,
        }
    );
    assert_eq!(observation.policy.debug_mode, None);
    assert_eq!(selected_action.operator_id.as_str(), "op:useful");
    assert_eq!(decision.actions.len(), 1);
    assert_eq!(decision.selected_probability_per_mille, 1_000);
    assert_eq!(observation.state.candidate_evaluation_count, 1);
    assert_eq!(
        observation.state.best_score_before_repair,
        report.seed_score
    );
    assert!(observation.state.accepted);
    assert!(observation.state.new_best);
    assert_eq!(observation.state.checker_status, CheckerStatus::Valid);
}

#[test]
fn controller_observation_projects_to_trace_and_log_fields() {
    let report = fixed_seed_report();
    let run = run_metadata(report.seed);
    let observation = observation_from_report(&run, &report, &[]);

    let trace_event = observation.trace_event();
    let log_line = observation.log_line();

    assert_eq!(
        trace_event.event_name,
        ObservabilityEventName::LnsControllerObservation
    );
    assert_eq!(log_line.event_name, trace_event.event_name);
    assert!(trace_event.fields.iter().any(|field| {
        field.key == ObservabilityFieldKey::ControllerObservationId
            && field.value.label() == observation.observation_id.as_str()
    }));
    assert!(trace_event.fields.iter().any(|field| {
        field.key == ObservabilityFieldKey::OperatorId && field.value.label() == "op:useful"
    }));
    assert!(trace_event.fields.iter().any(|field| {
        field.key == ObservabilityFieldKey::SelectedProbabilityPerMille
            && field.value.label() == "1000"
    }));
}

#[cfg(feature = "tracing")]
#[test]
fn controller_observation_emits_controller_fields_through_tracing_sink() {
    use constraint_solver_core::{ObservabilitySink as _, TracingObservabilitySink};

    let report = fixed_seed_report();
    let run = run_metadata(report.seed);
    let observation = observation_from_report(&run, &report, &[]);
    let writer = SharedWriter::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(writer.clone())
        .without_time()
        .with_ansi(false)
        .finish();

    tracing::subscriber::with_default(subscriber, || {
        let mut sink = TracingObservabilitySink;
        sink.observe(&observation)
            .expect("tracing sink should accept controller observations");
    });

    let output = writer.text();
    assert!(output.contains("constraint solver observability event"));
    assert!(output.contains("event_name"));
    assert!(output.contains("lns.controller.observation"));
    assert!(output.contains("controller_observation_id"));
    assert!(output.contains(observation.observation_id.as_str()));
    assert!(output.contains("operator_id"));
    assert!(output.contains("op:useful"));
    assert!(output.contains("selected_probability_per_mille"));
    assert!(output.contains("1000"));
}

#[test]
fn controller_observation_reports_invalid_iteration_index() {
    let report = fixed_seed_report();
    let run = run_metadata(report.seed);

    let error = ControllerObservation::from_report(ControllerObservationInput::new(
        &run,
        &report,
        report.iterations.len(),
    ))
    .expect_err("out-of-bounds iteration should be a typed error");

    assert_eq!(
        error,
        ControllerObservationError::IterationIndexOutOfBounds {
            index: report.iterations.len(),
            iteration_count: report.iterations.len(),
        }
    );
}

fn observation_from_report(
    run: &RunMetadata,
    report: &constraint_solver_core::LnsReport,
    reward_events: &[constraint_solver_core::OperatorRewardEvent],
) -> ControllerObservation {
    let iteration = report
        .iterations
        .first()
        .expect("fixed-seed report should retain an iteration");
    let effort = RewardEffort::from_candidate_count(iteration.candidate_evaluations.len())
        .with_deterministic_time_ms(4)
        .with_assignment_count(1);
    ControllerObservation::from_report(
        ControllerObservationInput::new(run, report, 0)
            .with_checker_status(CheckerStatus::Valid)
            .with_reward_effort(effort)
            .with_reward_events(reward_events),
    )
    .expect("fixed-seed iteration should project")
}

fn reward_events_for_observation(
    run: &RunMetadata,
    report: &constraint_solver_core::LnsReport,
    observation_id: constraint_solver_core::ControllerObservationId,
) -> Vec<constraint_solver_core::OperatorRewardEvent> {
    let iteration = report
        .iterations
        .first()
        .expect("fixed-seed report should retain an iteration");
    let feedback =
        NeighborhoodFeedback::from_iteration(iteration, NeighborhoodOutcomeKind::NewBest, 1);
    let effort = RewardEffort::from_candidate_count(iteration.candidate_evaluations.len())
        .with_deterministic_time_ms(4)
        .with_assignment_count(1);
    let mut ledger = OperatorRewardLedger::new();
    ledger.record_feedback(
        OperatorRewardObservation {
            run: run.clone(),
            checker_status: CheckerStatus::Valid,
            effort,
            controller_observation_id: Some(observation_id),
        },
        &feedback,
    )
}

fn fixed_seed_report() -> constraint_solver_core::LnsReport {
    let mut problem = ControllerToy::new(4);
    let mut selector = LnsOperatorSelector::new(
        "portfolio",
        OperatorSelectionPolicy::SegmentedRoulette {
            config: constraint_solver_core::SegmentedRouletteConfig::robust_default(),
        },
    )
    .with_slot(slot("op:useful", "useful"))
    .expect("operator slot should be valid");

    run_lns(
        &mut problem,
        &mut selector,
        &AdaptiveBackend,
        LnsOptions::synthetic(19, 1),
    )
    .expect("LNS run should succeed")
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ControllerToy {
    focus: i64,
}

impl ControllerToy {
    const fn new(focus: i64) -> Self {
        Self { focus }
    }
}

impl LnsProblem for ControllerToy {
    type RepairUndo = i64;
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "controller-telemetry-toy"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        normalized_score(self.focus, 0)
    }

    fn apply_repair_assignment(
        &mut self,
        context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        let assignment = context.assignment;
        let undo = self.focus;
        let RepairAssignment::FiniteDomain(finite_assignment) = assignment else {
            return undo;
        };
        if let Some(value) = finite_assignment.get(FOCUS) {
            self.focus = value;
        }
        undo
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        self.focus = undo;
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct NamedSelector {
    name: &'static str,
}

impl NamedSelector {
    const fn new(name: &'static str) -> Self {
        Self { name }
    }
}

impl NeighborhoodSelector<ControllerToy> for NamedSelector {
    fn selector_id(&self) -> &str {
        self.name
    }

    fn select(
        &mut self,
        _problem: &ControllerToy,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        Some(Neighborhood::new(self.name, vec![EntityId::from(FOCUS)]).with_selector_id(self.name))
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct AdaptiveBackend;

impl RepairBatchBackend for AdaptiveBackend {
    fn batch_backend_name(&self) -> &'static str {
        "controller-telemetry-backend"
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
        let repaired_value = score_level(&subproblem.current_score, "hard")
            .saturating_sub(1)
            .max(0);
        RepairBatch::from_repair_result(
            self.batch_backend_name(),
            subproblem,
            repaired_focus(subproblem, repaired_value),
        )
    }
}

fn score_level(score: &constraint_solver_core::EvaluatedScore, level: &str) -> i64 {
    score
        .score
        .schema()
        .levels()
        .iter()
        .position(|id| id.as_str() == level)
        .and_then(|index| score.score.values().get(index).copied())
        .unwrap_or_default()
}

fn repaired_focus(subproblem: &RepairSubproblem, focus: i64) -> RepairResult {
    let mut assignment = CpAssignment::default();
    assignment.insert(EntityId::from(FOCUS), focus);
    RepairResult::Repaired {
        evidence: vec![RepairEvidence::backend_diagnostic(format!(
            "controller-telemetry:{}",
            subproblem.name
        ))],
        assignment: RepairAssignment::FiniteDomain(assignment),
        score_estimate: Some(normalized_score(focus, 0).score),
    }
}

fn slot(
    action_id: &'static str,
    neighborhood: &'static str,
) -> OperatorSelectionSlot<ControllerToy> {
    OperatorSelectionSlot::new(action(action_id), NamedSelector::new(neighborhood))
        .expect("slot should be valid")
}

fn action(action_id: &'static str) -> LnsOperatorAction {
    LnsOperatorAction::new(action_id, DestroyOperatorKind::selector(action_id))
}

fn run_metadata(seed: u64) -> RunMetadata {
    RunMetadata::new(
        "lns-controller-telemetry",
        "selector",
        "hash:controller-telemetry",
        seed,
        RunTier::Dev,
    )
}

#[cfg(feature = "tracing")]
#[derive(Clone, Default)]
struct SharedWriter {
    buffer: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
}

#[cfg(feature = "tracing")]
impl SharedWriter {
    fn text(&self) -> String {
        let bytes = self
            .buffer
            .lock()
            .expect("captured tracing buffer should not be poisoned")
            .clone();
        String::from_utf8(bytes).expect("captured tracing output should be UTF-8")
    }
}

#[cfg(feature = "tracing")]
struct SharedWriterGuard {
    buffer: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
}

#[cfg(feature = "tracing")]
impl std::io::Write for SharedWriterGuard {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.buffer
            .lock()
            .map_err(|_error| std::io::Error::other("captured tracing buffer poisoned"))?
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(feature = "tracing")]
impl<'writer> tracing_subscriber::fmt::MakeWriter<'writer> for SharedWriter {
    type Writer = SharedWriterGuard;

    fn make_writer(&'writer self) -> Self::Writer {
        SharedWriterGuard {
            buffer: std::sync::Arc::clone(&self.buffer),
        }
    }
}

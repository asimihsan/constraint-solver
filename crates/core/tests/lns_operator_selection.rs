// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS operator-selection policy tests.

#![expect(
    clippy::expect_used,
    reason = "test fixtures should fail loudly and keep structural assertions dense"
)]

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use std::num::NonZeroU64;

use constraint_solver_core::{
    CpAssignment, DestroyOperatorKind, EntityId, LnsOperatorAction, LnsOperatorSelector,
    LnsOptions, LnsProblem, LnsRepairStatus, Neighborhood, NeighborhoodFeedback,
    NeighborhoodOutcomeKind, NeighborhoodSelector, OperatorEligibility,
    OperatorIneligibilityReason, OperatorSelectionDebugMode, OperatorSelectionPolicy,
    OperatorSelectionPolicyKind, OperatorSelectionSlot, RepairAssignment, RepairBatch,
    RepairBatchBackend, RepairCapabilities, RepairEvidence, RepairResult, RepairSubproblem,
    ScoreDelta, SegmentedRouletteConfig, StopReason, run_lns,
};

const FOCUS: &str = "entity:focus";

#[derive(Clone, Debug, Eq, PartialEq)]
struct SelectorToy {
    focus: i64,
}

impl SelectorToy {
    const fn new(focus: i64) -> Self {
        Self { focus }
    }
}

impl LnsProblem for SelectorToy {
    type RepairUndo = i64;
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "operator-selection-toy"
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

impl NeighborhoodSelector<SelectorToy> for NamedSelector {
    fn selector_id(&self) -> &str {
        self.name
    }

    fn select(
        &mut self,
        _problem: &SelectorToy,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        Some(Neighborhood::new(self.name, vec![EntityId::from(FOCUS)]))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct EmptySelector;

impl NeighborhoodSelector<SelectorToy> for EmptySelector {
    fn selector_id(&self) -> &str {
        "empty"
    }

    fn select(
        &mut self,
        _problem: &SelectorToy,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        None
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct AdaptiveBackend;

impl RepairBatchBackend for AdaptiveBackend {
    fn batch_backend_name(&self) -> &'static str {
        "operator-selection-backend"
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
        let current = subproblem.current_score.score.values()[0];
        let repaired_value = if subproblem.name == "useful" {
            current.saturating_sub(1).max(0)
        } else {
            current.saturating_add(1)
        };
        RepairBatch::from_repair_result(
            self.batch_backend_name(),
            subproblem,
            repaired_focus(subproblem, repaired_value),
        )
    }
}

fn repaired_focus(subproblem: &RepairSubproblem, focus: i64) -> RepairResult {
    let mut assignment = CpAssignment::default();
    assignment.insert(EntityId::from(FOCUS), focus);
    RepairResult::Repaired {
        evidence: vec![RepairEvidence::backend_diagnostic(format!(
            "operator-selection:{}",
            subproblem.name
        ))],
        assignment: RepairAssignment::FiniteDomain(assignment),
        score_estimate: Some(normalized_score(-9_999, -9_999).score),
    }
}

#[test]
fn baseline_selectors_are_deterministic_and_emit_policy_evidence() {
    let problem = SelectorToy::new(5);

    let round_robin = selection_sequence(
        LnsOperatorSelector::round_robin("portfolio")
            .with_slot(slot("op:a", "a", 1))
            .expect("first slot should be valid")
            .with_slot(slot("op:b", "b", 1))
            .expect("second slot should be valid"),
        &problem,
        4,
    );
    assert_eq!(round_robin, ["op:a", "op:b", "op:a", "op:b"]);

    let first_uniform = selection_sequence(uniform_selector(), &problem, 6);
    let second_uniform = selection_sequence(uniform_selector(), &problem, 6);
    assert_eq!(first_uniform, second_uniform);

    let mut static_weighted = LnsOperatorSelector::static_weighted("portfolio")
        .with_slot(slot("op:a", "a", 3))
        .expect("first slot should be valid")
        .with_slot(slot("op:b", "b", 1))
        .expect("second slot should be valid");
    let selected = static_weighted
        .select(&problem, 0, 7)
        .expect("static selector should select an action");
    let evidence = selected
        .operator_selection
        .expect("selection evidence should be attached");
    assert_eq!(evidence.policy, OperatorSelectionPolicyKind::StaticWeighted);
    assert!(evidence.rng.is_some());
    assert_eq!(evidence.records[0].probability_per_mille, 750);
    assert_eq!(evidence.records[1].probability_per_mille, 250);
}

#[test]
fn segmented_roulette_updates_weights_with_reward_segments_and_min_probability() {
    let config = SegmentedRouletteConfig::builder()
        .segment_length(non_zero_u64(2))
        .decay_per_mille(500)
        .minimum_weight(non_zero_u32(100))
        .minimum_probability_per_mille(200)
        .build();
    let mut selector = LnsOperatorSelector::new(
        "portfolio",
        OperatorSelectionPolicy::SegmentedRoulette { config },
    )
    .with_slot(slot("op:useful", "useful", 1_000))
    .expect("first slot should be valid")
    .with_slot(slot("op:weak", "weak", 1_000))
    .expect("second slot should be valid");

    for iteration in 0..2 {
        let neighborhood = Neighborhood::new("useful", vec![EntityId::from(FOCUS)])
            .with_selector_id("op:useful")
            .with_operator_selection(selected_evidence(&selector, "op:useful", iteration));
        selector.feedback(&feedback(
            neighborhood,
            NeighborhoodOutcomeKind::NewBest,
            iteration,
        ));
    }

    let reaction = selector
        .latest_reaction("op:useful")
        .expect("completed reward segment should update useful action");
    assert_eq!(reaction.previous_weight, 1_000);
    assert_eq!(reaction.next_weight, 652);
    assert_eq!(reaction.combined_reward, 152);
    assert_eq!(reaction.decay_per_mille, 500);
    assert!(reaction.segment.quality_reward_sum > 0);
    assert!(reaction.segment.reliability_reward_sum > 0);

    for iteration in 2..4 {
        let weak = Neighborhood::new("weak", vec![EntityId::from(FOCUS)])
            .with_selector_id("op:weak")
            .with_operator_selection(selected_evidence(&selector, "op:weak", iteration));
        selector.feedback(&feedback(weak, NeighborhoodOutcomeKind::Timeout, iteration));
    }
    assert_eq!(selector.current_weight("op:weak"), Some(482));

    let neighborhood = selected_neighborhood(&mut selector, 4);
    let weak_record = neighborhood
        .operator_selection
        .expect("segmented decision should emit evidence")
        .records
        .into_iter()
        .find(|record| record.operator_id.as_str() == "op:weak")
        .expect("weak action should be present in evidence");
    assert!(weak_record.probability_per_mille >= 200);
}

#[test]
fn ineligible_actions_are_skipped_and_reported_without_weight_damage() {
    let problem = SelectorToy::new(5);
    let mut selector = LnsOperatorSelector::static_weighted("portfolio")
        .with_slot(
            OperatorSelectionSlot::new(action("op:empty"), EmptySelector)
                .expect("empty selector slot should be valid")
                .with_static_weight(9),
        )
        .expect("first slot should be valid")
        .with_slot(slot("op:useful", "useful", 1))
        .expect("second slot should be valid");

    let neighborhood = selector
        .select(&problem, 0, 7)
        .expect("eligible action should be selected after empty action is skipped");
    let evidence = neighborhood
        .operator_selection
        .expect("operator evidence should be attached");

    assert_eq!(evidence.selected_action.operator_id.as_str(), "op:useful");
    assert_eq!(evidence.ineligible_count, 1);
    let empty_record = evidence
        .records
        .iter()
        .find(|record| record.operator_id.as_str() == "op:empty")
        .expect("empty action should have evidence");
    assert_eq!(
        empty_record.eligibility,
        OperatorEligibility::Ineligible {
            reason: OperatorIneligibilityReason::SelectorReturnedNoNeighborhood,
        }
    );
    assert_eq!(selector.current_weight("op:empty"), Some(9));
}

#[test]
fn segmented_roulette_learns_from_domain_owned_lns_feedback() {
    let config = SegmentedRouletteConfig::builder()
        .segment_length(non_zero_u64(1))
        .minimum_probability_per_mille(100)
        .build();
    let mut selector = LnsOperatorSelector::new(
        "portfolio",
        OperatorSelectionPolicy::SegmentedRoulette { config },
    )
    .with_debug_mode(OperatorSelectionDebugMode::ForceRoundRobin)
    .with_slot(slot("op:weak", "weak", 1))
    .expect("first slot should be valid")
    .with_slot(slot("op:useful", "useful", 1))
    .expect("second slot should be valid");
    let backend = AdaptiveBackend;
    let mut problem = SelectorToy::new(6);

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(11, 6),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.stop_reason, StopReason::IterationLimit);
    assert!(selector.current_weight("op:useful") > selector.current_weight("op:weak"));
    assert!(
        report
            .iterations
            .iter()
            .all(|iteration| iteration.neighborhood.operator_selection.is_some())
    );
}

fn selection_sequence(
    mut selector: LnsOperatorSelector<SelectorToy>,
    problem: &SelectorToy,
    count: u64,
) -> Vec<&'static str> {
    (0..count)
        .map(|iteration| {
            let neighborhood = selector
                .select(problem, iteration, 7)
                .expect("selector should produce a neighborhood");
            let evidence = neighborhood
                .operator_selection
                .expect("operator evidence should be attached");
            let action_id = evidence.selected_action.operator_id.as_str();
            assert!(
                matches!(action_id, "op:a" | "op:b"),
                "unexpected operator ID: {action_id}"
            );
            if action_id == "op:a" { "op:a" } else { "op:b" }
        })
        .collect()
}

fn uniform_selector() -> LnsOperatorSelector<SelectorToy> {
    LnsOperatorSelector::uniform_random("portfolio")
        .with_slot(slot("op:a", "a", 1))
        .expect("first slot should be valid")
        .with_slot(slot("op:b", "b", 1))
        .expect("second slot should be valid")
}

fn selected_neighborhood(
    selector: &mut LnsOperatorSelector<SelectorToy>,
    iteration: u64,
) -> Neighborhood {
    selector
        .select(&SelectorToy::new(5), iteration, 7)
        .expect("selector should choose a neighborhood")
}

fn selected_evidence(
    selector: &LnsOperatorSelector<SelectorToy>,
    action_id: &'static str,
    iteration: u64,
) -> constraint_solver_core::OperatorSelectionEvidence {
    let selected = action(action_id);
    constraint_solver_core::OperatorSelectionEvidence {
        selector_id: constraint_solver_core::SelectorId::from("portfolio"),
        policy: OperatorSelectionPolicyKind::SegmentedRoulette,
        debug_mode: OperatorSelectionDebugMode::None,
        iteration,
        selected_action: selected,
        selected_record_index: 0,
        eligible_count: 1,
        ineligible_count: 0,
        selected_weight: selector.current_weight(action_id).unwrap_or(1),
        selected_probability_per_mille: 1_000,
        rng: None,
        ucb_scheme: None,
        ucb_epsilon_floor: None,
        dirichlet_scheme: None,
        dirichlet_decision: None,
        records: Vec::new(),
    }
}

fn feedback(
    neighborhood: Neighborhood,
    outcome: NeighborhoodOutcomeKind,
    iteration: u64,
) -> NeighborhoodFeedback {
    let before = normalized_score(5, 0);
    let after = if outcome.improves_current_score() {
        normalized_score(4, 0)
    } else {
        normalized_score(6, 0)
    };
    let subproblem = constraint_solver_core::RepairSubproblem::new(
        "operator-selection-feedback",
        neighborhood.free_entities.clone(),
        before.clone(),
    );
    NeighborhoodFeedback {
        iteration,
        budget_iterations: 10,
        remaining_iterations: 10_u64.saturating_sub(iteration.saturating_add(1)),
        neighborhood,
        outcome: outcome.clone(),
        repair_status: if matches!(outcome, NeighborhoodOutcomeKind::Timeout) {
            LnsRepairStatus::built(
                &subproblem,
                constraint_solver_core::LnsBuiltRepairStatus::Timeout,
            )
        } else {
            LnsRepairStatus::built(
                &subproblem,
                constraint_solver_core::LnsBuiltRepairStatus::Repaired,
            )
        },
        pre_repair_score: before.clone(),
        post_apply_score: Some(after.clone()),
        score_delta: Some(ScoreDelta::between(&before, &after).expect("matching schemas")),
        score_delta_error: None,
        best_score: after,
        candidate_count: 1,
        selected_candidate_id: None,
        representative_candidate_id: None,
        archive: constraint_solver_core::LnsArchiveFeedback::default(),
        failure_explanation: None,
    }
}

fn slot(
    action_id: &'static str,
    neighborhood: &'static str,
    static_weight: u32,
) -> OperatorSelectionSlot<SelectorToy> {
    OperatorSelectionSlot::new(action(action_id), NamedSelector::new(neighborhood))
        .expect("slot should be valid")
        .with_static_weight(static_weight)
}

fn action(action_id: &'static str) -> LnsOperatorAction {
    LnsOperatorAction::new(action_id, DestroyOperatorKind::selector(action_id))
}

const fn non_zero_u64(value: u64) -> NonZeroU64 {
    match NonZeroU64::new(value) {
        Some(non_zero) => non_zero,
        None => NonZeroU64::MIN,
    }
}

const fn non_zero_u32(value: u32) -> std::num::NonZeroU32 {
    match std::num::NonZeroU32::new(value) {
        Some(non_zero) => non_zero,
        None => std::num::NonZeroU32::MIN,
    }
}

#[test]
fn core_operator_and_visit_evidence_uses_the_model_types() {
    use constraint_solver_core::lns::{
        LnsDecisionRunId, SearchStateVisitId, SearchStateVisitIdentity,
    };

    let reason: constraint_solver_model::OperatorIneligibilityReason =
        OperatorIneligibilityReason::CapabilityUnavailable;
    let policy: constraint_solver_model::OperatorSelectionPolicyKind =
        OperatorSelectionPolicyKind::PortfolioSweep;
    let run_id: LnsDecisionRunId = "same-type".to_owned();
    let visit: constraint_solver_model::SearchStateVisitIdentity = SearchStateVisitIdentity {
        run_id,
        ordinal: SearchStateVisitId::RUN_START,
    };
    assert_eq!(reason.label(), "capability-unavailable");
    assert_eq!(policy.label(), "portfolio-sweep");
    assert_eq!(visit.ordinal.checked_next(), Some(SearchStateVisitId(1)));
}

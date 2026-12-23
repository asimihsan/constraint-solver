// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Contract tests for LNS operator-selection edge cases.

#![expect(
    clippy::expect_used,
    reason = "test fixtures should fail loudly and keep structural assertions dense"
)]

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

#[path = "support/non_zero.rs"]
mod non_zero_fixture;
use non_zero_fixture::{non_zero_u32, non_zero_u64};

use std::{
    num::NonZeroUsize,
    sync::{Arc, Mutex},
};

use constraint_solver_core::{
    CpAssignment, CpSolveBudget, DestroyOperatorKind, EntityId, LnsOperatorAction,
    LnsOperatorActionValidationError, LnsOperatorId, LnsOperatorSelector, LnsOptions, LnsProblem,
    Neighborhood, NeighborhoodCandidate, NeighborhoodFeatureBatch, NeighborhoodRankingReason,
    NeighborhoodSamplingDecision, NeighborhoodSelector, OperatorCreditAssignment,
    OperatorRewardSummary, OperatorRewardSummaryObservation, OperatorRewardUpdateSource,
    OperatorSelectionConfigError, OperatorSelectionDebugMode, OperatorSelectionEvidence,
    OperatorSelectionPolicy, OperatorSelectionPolicyKind, OperatorSelectionSlot,
    RankedNeighborhoodCandidate, RecentNeighborhoodOutcomes, RepairAssignment, RepairBatch,
    RepairBatchBackend, RepairBudgetAllocator, RepairCapabilities, RepairConfigId, RepairEvidence,
    RepairMode, RepairOperatorId, RepairPoolOptions, RepairResult, RepairSubproblem, RewardSegment,
    SegmentedRouletteConfig, SelectorId, run_lns,
};

const FOCUS: &str = "entity:focus";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct MinimalProblem;

impl LnsProblem for MinimalProblem {
    type RepairUndo = ();
    type StateSnapshot = constraint_solver_core::NoLnsStateSnapshot;

    fn fixture_name(&self) -> &str {
        "operator-selection-contract"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        normalized_score(1, 0)
    }

    fn apply_repair_assignment(
        &mut self,
        _context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
    }

    fn undo_repair_assignment(&mut self, _undo: Self::RepairUndo) {}
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct StringSelector {
    name: String,
}

impl NeighborhoodSelector<MinimalProblem> for StringSelector {
    fn selector_id(&self) -> &str {
        &self.name
    }

    fn select(
        &mut self,
        _problem: &MinimalProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        Some(Neighborhood::new(
            self.name.clone(),
            vec![EntityId::from(FOCUS)],
        ))
    }
}

#[test]
fn weighted_selection_uses_raw_weights_beyond_per_mille_evidence_resolution() {
    let problem = MinimalProblem;
    let mut selector = LnsOperatorSelector::uniform_random("portfolio");
    for index in 0_usize..1_001_usize {
        selector = selector
            .with_slot(slot(format!("op:{index}"), format!("neighborhood:{index}")))
            .expect("large portfolio slot should be valid");
    }

    let neighborhood = selector
        .select(&problem, 0, 7)
        .expect("large portfolio should still select an action");
    let evidence = neighborhood
        .operator_selection
        .expect("selection evidence should be attached");

    assert_eq!(evidence.eligible_count, 1_001);
    assert_eq!(
        evidence
            .records
            .iter()
            .filter(|record| record.selected)
            .count(),
        1
    );
    assert_eq!(
        evidence.selected_action().operator_id.as_str(),
        evidence.selected_action.operator_id.as_str()
    );
    assert_eq!(
        evidence
            .records
            .iter()
            .map(|record| u32::from(record.probability_per_mille))
            .sum::<u32>(),
        1_000
    );
}

#[test]
fn segmented_config_initial_weight_and_minimum_probability_are_enforced() {
    let config = SegmentedRouletteConfig::builder()
        .initial_weight(non_zero_u32(42))
        .minimum_probability_per_mille(200)
        .build();
    let initial_selector = LnsOperatorSelector::new(
        "portfolio",
        OperatorSelectionPolicy::SegmentedRoulette { config },
    )
    .with_slot(slot("op:initial".to_owned(), "initial".to_owned()))
    .expect("slot should be valid");
    assert_eq!(initial_selector.current_weight("op:initial"), Some(42));

    let mut skewed_selector = LnsOperatorSelector::new(
        "portfolio",
        OperatorSelectionPolicy::SegmentedRoulette { config },
    )
    .with_slot(slot("op:strong".to_owned(), "strong".to_owned()).with_static_weight(1_000_000))
    .expect("strong slot should be valid")
    .with_slot(slot("op:weak".to_owned(), "weak".to_owned()).with_static_weight(1))
    .expect("weak slot should be valid");
    let problem = MinimalProblem;
    let weak_count = (0_u64..50_u64)
        .filter(|iteration| {
            let neighborhood = skewed_selector
                .select(&problem, *iteration, 7)
                .expect("skewed selector should select an action");
            neighborhood
                .operator_selection
                .expect("selection evidence should be attached")
                .selected_action
                .operator_id
                == LnsOperatorId::from("op:weak")
        })
        .count();

    assert!(
        weak_count >= 5,
        "minimum probability should produce visible weak-action exploration, got {weak_count}"
    );
}

#[test]
fn broad_reward_summary_updates_all_matching_actions() {
    let config = SegmentedRouletteConfig::builder()
        .segment_length(non_zero_u64(1))
        .build();
    let mut first = LnsOperatorAction::new(
        "op:compound-a",
        DestroyOperatorKind::domain("destroy:compound"),
    );
    first.repair_config_id = "repair-config:a".into();
    let mut second = LnsOperatorAction::new(
        "op:compound-b",
        DestroyOperatorKind::domain("destroy:compound"),
    );
    second.repair_config_id = "repair-config:b".into();
    let mut selector = LnsOperatorSelector::new(
        "portfolio",
        OperatorSelectionPolicy::SegmentedRoulette { config },
    )
    .with_reward_update_source(OperatorRewardUpdateSource::LedgerSummary)
    .expect("ledger-summary source should be accepted")
    .with_slot(
        OperatorSelectionSlot::new(
            first,
            StringSelector {
                name: "first".to_owned(),
            },
        )
        .expect("first slot should be valid"),
    )
    .expect("first slot should be added")
    .with_slot(
        OperatorSelectionSlot::new(
            second,
            StringSelector {
                name: "second".to_owned(),
            },
        )
        .expect("second slot should be valid"),
    )
    .expect("second slot should be added");
    let summary = broad_summary("destroy:compound", 20, 5);

    assert_eq!(
        selector.observe_reward_summary(&summary),
        OperatorRewardSummaryObservation::Applied,
        "broad ledger summary should update all matching segmented actions"
    );
    assert!(selector.latest_reaction("op:compound-a").is_some());
    assert!(selector.latest_reaction("op:compound-b").is_some());
}

#[test]
fn selected_sampling_credit_uses_operator_repair_override() {
    let sampled_budget = CpSolveBudget::assignment_limit(10);
    let actual_budget = CpSolveBudget::assignment_limit(17);
    let actual_pool = RepairPoolOptions::up_to(NonZeroUsize::new(3).expect("3 is nonzero"));
    let decision = sampling_decision(sampled_budget);
    let selected_record = decision
        .selected_record()
        .expect("sampling decision should have a selected record")
        .clone();
    let mut action = LnsOperatorAction::new(
        "op:sampled-proof",
        DestroyOperatorKind::SamplingFamily {
            destroy_family: SelectorId::from("destroy:sampled"),
            producer_sampler: Some(SelectorId::from("sampler:a")),
        },
    );
    action.repair_mode = Some(RepairMode::LocalOptimalityProof);
    action.repair_budget = Some(actual_budget);
    action.repair_pool = Some(actual_pool);
    action.repair_operator_id = RepairOperatorId::from("repair:proof");
    action.repair_config_id = RepairConfigId::from("repair-config:proof");
    let neighborhood = Neighborhood::new("sampled", vec![EntityId::from(FOCUS)])
        .with_selector_id("op:sampled-proof")
        .with_sampling_decision(decision)
        .with_operator_selection(selection_evidence(action));

    let credit = OperatorCreditAssignment::from_selected_sampling_record(
        neighborhood.selector_id.clone(),
        &neighborhood,
        &selected_record,
        9,
    );

    assert_eq!(
        credit.selector_id,
        Some(SelectorId::from("portfolio")),
        "selected sampling credit should join on the operator portfolio selector"
    );
    assert_eq!(
        credit.destroy_family,
        Some(SelectorId::from("destroy:sampled"))
    );
    assert_eq!(credit.producer_sampler, Some(SelectorId::from("sampler:a")));
    assert_eq!(credit.repair_mode, Some(RepairMode::LocalOptimalityProof));
    assert_eq!(credit.repair_budget, Some(actual_budget));
    assert_eq!(
        credit.requested_repair_candidate_count,
        Some(actual_pool.max_candidate_count())
    );
    assert_eq!(
        credit.repair_operator_id,
        Some(RepairOperatorId::from("repair:proof"))
    );
    assert_eq!(
        credit.repair_config_id,
        Some(RepairConfigId::from("repair-config:proof"))
    );
}

#[test]
fn malformed_portfolios_return_typed_config_errors() {
    let empty_slot = OperatorSelectionSlot::new(
        LnsOperatorAction::new("", DestroyOperatorKind::selector("empty")),
        StringSelector {
            name: "empty".to_owned(),
        },
    );
    let Err(error) = empty_slot else {
        panic!("blank action ID must remain typed");
    };
    assert_eq!(
        error,
        OperatorSelectionConfigError::InvalidAction {
            source: LnsOperatorActionValidationError::EmptyOperatorId
        }
    );

    let json = serde_json::to_value(&error).expect("config error JSON");
    assert_eq!(
        json,
        serde_json::json!({
            "kind": "invalid-action",
            "source": {"kind": "empty-operator-id"}
        })
    );
    assert_eq!(
        serde_json::from_value::<OperatorSelectionConfigError>(json)
            .expect("config error round trip"),
        error
    );

    let selector = LnsOperatorSelector::round_robin("portfolio")
        .with_slot(slot("op:duplicate".to_owned(), "first".to_owned()))
        .expect("first duplicate fixture slot should be valid");
    let result = selector.with_slot(slot("op:duplicate".to_owned(), "second".to_owned()));

    assert!(matches!(
        result,
        Err(OperatorSelectionConfigError::DuplicateActionId { action_id })
            if action_id == LnsOperatorId::from("op:duplicate")
    ));
}

#[test]
fn selected_operator_action_drives_repair_subproblem_allocation() {
    let budget = CpSolveBudget::assignment_limit(17);
    let repair_pool = RepairPoolOptions::up_to(NonZeroUsize::new(3).expect("3 is nonzero"));
    let mut action = LnsOperatorAction::new(
        "op:bounded-local-proof",
        DestroyOperatorKind::selector("op:bounded-local-proof"),
    );
    action.repair_mode = Some(RepairMode::LocalOptimalityProof);
    action.repair_budget = Some(budget);
    action.repair_pool = Some(repair_pool);

    let mut selector = LnsOperatorSelector::round_robin("portfolio")
        .with_slot(
            OperatorSelectionSlot::new(
                action,
                StringSelector {
                    name: "bounded-local-proof".to_owned(),
                },
            )
            .expect("slot should be valid"),
        )
        .expect("selector slot should be valid");
    let backend = RecordingBackend::default();
    let captured = Arc::clone(&backend.captured);
    let mut problem = MinimalProblem;

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(7, 1),
    )
    .expect("LNS run should succeed");

    assert_eq!(report.iterations.len(), 1);
    let subproblem = captured
        .lock()
        .expect("capture mutex should not be poisoned")
        .pop()
        .expect("backend should receive one repair subproblem");
    assert_eq!(subproblem.mode, RepairMode::LocalOptimalityProof);
    assert_eq!(subproblem.budget, budget);
    assert_eq!(subproblem.repair_pool, repair_pool);
}

#[derive(Clone, Debug, Default)]
struct RecordingBackend {
    captured: Arc<Mutex<Vec<CapturedSubproblem>>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CapturedSubproblem {
    mode: RepairMode,
    budget: CpSolveBudget,
    repair_pool: RepairPoolOptions,
}

impl RepairBatchBackend for RecordingBackend {
    fn batch_backend_name(&self) -> &'static str {
        "recording-backend"
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        RepairCapabilities::default()
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        self.captured
            .lock()
            .expect("capture mutex should not be poisoned")
            .push(CapturedSubproblem {
                mode: subproblem.mode,
                budget: subproblem.budget,
                repair_pool: subproblem.repair_pool,
            });
        RepairBatch::from_repair_result(
            self.batch_backend_name(),
            subproblem,
            RepairResult::Repaired {
                evidence: vec![RepairEvidence::backend_diagnostic("captured allocation")],
                assignment: RepairAssignment::FiniteDomain(CpAssignment::default()),
                score_estimate: None,
            },
        )
    }
}

fn slot(action_id: String, selector_name: String) -> OperatorSelectionSlot<MinimalProblem> {
    let destroy = DestroyOperatorKind::selector(action_id.as_str());
    OperatorSelectionSlot::new(
        LnsOperatorAction::new(action_id, destroy),
        StringSelector {
            name: selector_name,
        },
    )
    .expect("slot should be valid")
}

fn broad_summary(destroy_family: &str, quality: i64, reliability: i64) -> OperatorRewardSummary {
    OperatorRewardSummary {
        credit: OperatorCreditAssignment {
            selector_id: None,
            destroy_family: Some(SelectorId::from(destroy_family)),
            producer_sampler: None,
            size_bucket: None,
            destroy_severity: None,
            repair_mode: None,
            repair_operator_id: None,
            repair_config_id: None,
            repair_budget: None,
            requested_scope_entity_count: None,
            dirty_region_count: None,
            requested_repair_candidate_count: None,
        },
        event_count: 1,
        repaired_event_count: 1,
        sampled_not_repaired_event_count: 0,
        quality_reward_sum: quality,
        reliability_reward_sum: reliability,
        current_segment: RewardSegment {
            index: 0,
            event_count: 1,
            quality_reward_sum: quality,
            reliability_reward_sum: reliability,
            smoothed_quality_reward: quality,
            smoothed_reliability_reward: reliability,
        },
    }
}

fn sampling_decision(sampled_budget: CpSolveBudget) -> NeighborhoodSamplingDecision {
    let candidate = NeighborhoodCandidate::new(
        "sample:one",
        "destroy:sampled",
        Neighborhood::new("sampled", vec![EntityId::from(FOCUS)]),
    )
    .with_repair_budget(sampled_budget);
    let producer_sampler = SelectorId::from("sampler:a");
    let features = NeighborhoodFeatureBatch::new(vec![
        constraint_solver_core::NeighborhoodCandidateFeatures::from_candidate(
            &candidate,
            &producer_sampler,
            RecentNeighborhoodOutcomes::default(),
        ),
    ]);
    let ranked = vec![RankedNeighborhoodCandidate {
        sample_id: candidate.sample_id.clone(),
        candidate_index: 0,
        score: 1,
        rank: 0,
        reasons: vec![NeighborhoodRankingReason::StableTieBreak],
    }];
    let candidates = [&candidate];
    let queue = RepairBudgetAllocator::one_selected().select_queue(&ranked, &candidates);
    NeighborhoodSamplingDecision::new(&features, ranked, &queue)
        .expect("fixture should produce a selected sampling decision")
}

fn selection_evidence(action: LnsOperatorAction) -> OperatorSelectionEvidence {
    OperatorSelectionEvidence {
        selector_id: SelectorId::from("portfolio"),
        policy: OperatorSelectionPolicyKind::RoundRobin,
        debug_mode: OperatorSelectionDebugMode::None,
        iteration: 0,
        selected_action: action,
        selected_record_index: 0,
        eligible_count: 1,
        ineligible_count: 0,
        selected_weight: 1,
        selected_probability_per_mille: 1_000,
        rng: None,
        ucb_scheme: None,
        ucb_epsilon_floor: None,
        dirichlet_scheme: None,
        dirichlet_decision: None,
        records: Vec::new(),
    }
}

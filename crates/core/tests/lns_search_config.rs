// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Native canonical LNS configuration, validation, and work-meter contracts.

#![expect(
    clippy::unwrap_used,
    reason = "contract fixtures fail loudly at the exact invalid construction boundary"
)]

#[path = "support/lns_search_config_parity.rs"]
mod parity;
#[path = "support/snapshot_parity.rs"]
mod snapshot_parity_support;

use constraint_solver_core::{
    DestroyOperatorKind, DraftAttemptMeter, DraftAttemptMeterError, LNS_CONFIG_COMMON_USIZE_MAX,
    LnsConfigWarning, LnsDecisionEvidenceContext, LnsLifecycleEvent, LnsLifecycleObserver,
    LnsOperatorAction, LnsOperatorId, LnsOptions, LnsRunError, LnsRunLimit, LnsSearchConfig,
    LnsSearchConfigError, MultiLevelAcceptancePolicyConfig, Neighborhood, NeighborhoodSelector,
    OperatorSelectionDebugMode, OperatorSelectionPolicy, OperatorSelectionPolicyKind,
    OperatorSelectionSlot, PreLnsOperatorScheduleConfig, PreLnsOperatorScheduleEntry,
    ProposalRefinementScheduleEntry, run_lns, run_lns_with_decision_evidence,
};

#[expect(
    dead_code,
    reason = "shared multi-repair support imports focused memory helpers"
)]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;

use lns_multi_repair_support::{BatchBackend, MultiRepairProblem, NamedSelector};

#[derive(Default)]
struct NoopObserver;

impl LnsLifecycleObserver for NoopObserver {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}
}

#[derive(Clone, Debug)]
struct BoundSelector;

impl NeighborhoodSelector<()> for BoundSelector {
    fn selector_id(&self) -> &str {
        "bound-child"
    }

    fn select(&mut self, _problem: &(), _iteration: u64, _seed: u64) -> Option<Neighborhood> {
        Some(Neighborhood::new("bound-child", Vec::new()))
    }
}

fn bound_slot() -> OperatorSelectionSlot<()> {
    OperatorSelectionSlot::new(
        LnsOperatorAction::new(
            "operator:bound",
            DestroyOperatorKind::domain("destroy:bound"),
        ),
        BoundSelector,
    )
    .unwrap()
}

#[test]
fn canonical_config_is_stable_and_defaults_disable_caller_roles() {
    let config = LnsSearchConfig::synthetic(17, 23);
    let validated = config.validate().expect("default config should validate");

    assert_eq!(
        validated.config().pre_lns_operators.entries,
        Vec::<constraint_solver_core::PreLnsOperatorScheduleEntry>::new()
    );
    assert_eq!(
        validated.config().proposal_refiners.entries,
        Vec::<constraint_solver_core::ProposalRefinementScheduleEntry>::new()
    );
    assert_eq!(
        validated.canonical_json(),
        validated.config().canonical_json().unwrap()
    );
    assert_eq!(validated.sha256_hex().len(), 64);
    assert_eq!(
        validated.clone().into_lns_options().unwrap(),
        LnsOptions::synthetic(17, 23)
    );
    assert_eq!(
        validated.sha256_hex(),
        LnsSearchConfig::synthetic(17, 23)
            .validate()
            .unwrap()
            .sha256_hex()
    );
    let decoded: LnsSearchConfig = serde_json::from_slice(&validated.canonical_json()).unwrap();
    assert_eq!(decoded, *validated.config());
}

#[test]
fn legacy_lns_options_without_role_schedules_decode_to_disabled() {
    let mut value = serde_json::to_value(LnsOptions::synthetic(1, 2)).unwrap();
    value.as_object_mut().unwrap().remove("pre_lns_operators");
    value.as_object_mut().unwrap().remove("proposal_refiners");
    let decoded: LnsOptions = serde_json::from_value(value).unwrap();
    assert!(!decoded.pre_lns_operators.has_enabled_entries());
    assert!(!decoded.proposal_refiners.has_enabled_entries());
}

#[test]
fn canonical_identity_matches_the_native_browser_proof_fixture() {
    insta::assert_snapshot!(
        "canonical_search_config",
        snapshot_parity_support::pretty_json(&parity::canonical_lns_search_config_json())
    );
    assert_ne!(parity::canonical_lns_search_config_json(), Vec::<u8>::new());
    assert!(parity::common_boundary_is_valid_and_oversized_json_is_rejected());
}

#[test]
fn schedule_validation_rejects_duplicates_zero_limits_and_overflow() {
    let entry = PreLnsOperatorScheduleEntry::enabled(LnsOperatorId::from("seed:a"), 2, 2);
    let mut duplicate = LnsSearchConfig::synthetic(1, 4);
    duplicate.pre_lns_operators.entries = vec![entry.clone(), entry];
    assert_eq!(
        duplicate.validate(),
        Err(LnsSearchConfigError::DuplicateOperatorId {
            role: "pre-lns",
            operator_id: LnsOperatorId::from("seed:a"),
        })
    );

    let mut zero = LnsSearchConfig::synthetic(1, 4);
    zero.proposal_refiners.entries = vec![ProposalRefinementScheduleEntry::enabled(
        LnsOperatorId::from("refine:a"),
        0,
        0,
    )];
    assert_eq!(
        zero.validate(),
        Err(LnsSearchConfigError::ZeroOutputMaximum {
            role: "proposal-refinement",
            operator_id: LnsOperatorId::from("refine:a"),
        })
    );

    let mut overflow = LnsSearchConfig::synthetic(1, 4);
    overflow.proposal_refiners.entries = vec![
        ProposalRefinementScheduleEntry::enabled(
            LnsOperatorId::from("refine:a"),
            u64::MAX,
            u64::MAX,
        ),
        ProposalRefinementScheduleEntry::enabled(LnsOperatorId::from("refine:b"), 2, 2),
    ];
    assert_eq!(
        overflow.validate(),
        Err(LnsSearchConfigError::RefinementMultiplicityOverflow {
            operator_id: LnsOperatorId::from("refine:b"),
        })
    );
}

#[test]
fn validation_rejects_hidden_zero_fallbacks() {
    let mut config = LnsSearchConfig::synthetic(1, 1);
    config
        .neighborhood
        .phase_exploration
        .operator_repeat_attempts = 0;
    assert_eq!(
        config.validate(),
        Err(LnsSearchConfigError::ZeroPolicyCount {
            field: "neighborhood.phase-exploration.operator-repeat-attempts",
        })
    );
}

#[test]
fn validation_reports_checkpoint_truncation_and_preview_is_not_runnable() {
    let mut deterministic = LnsSearchConfig::synthetic(3, 10);
    deterministic.checkpoint.completed_iterations = Some(4);
    assert_eq!(
        deterministic.validate().unwrap().warnings(),
        &[LnsConfigWarning::DeterministicCheckpointTruncation {
            checkpoint_iterations: 4,
            max_iterations: 10,
        }]
    );

    let mut preview = LnsSearchConfig::synthetic(3, 10);
    preview.termination.limit = LnsRunLimit::PreviewWallClock {
        seed: 3,
        max_milliseconds: 250,
    };
    let validated = preview.validate().unwrap();
    assert!(
        !validated
            .resolved_evidence()
            .unwrap()
            .deterministic_trajectory
    );
    assert_eq!(
        validated.into_lns_options(),
        Err(LnsSearchConfigError::PreviewOnlyLimit)
    );
}

#[test]
fn serialized_reset_scope_is_closed_and_disabled_entries_resolve_to_zero_work() {
    let mut config = LnsSearchConfig::synthetic(1, 1);
    let mut disabled =
        PreLnsOperatorScheduleEntry::enabled(LnsOperatorId::from("seed:disabled"), 7, 9);
    disabled.enabled = false;
    config.pre_lns_operators.entries.push(disabled);
    let validated = config.validate().unwrap();
    let evidence = validated.resolved_evidence().unwrap();
    assert_eq!(
        evidence.pre_lns_operators[0]
            .retained_output
            .effective_value,
        0
    );
    assert_eq!(
        evidence.pre_lns_operators[0].draft_attempts.effective_value,
        0
    );

    let mut value = serde_json::to_value(validated.config()).unwrap();
    value["pre_lns_operators"]["entries"][0]["draft_attempt_reset_scope"] =
        serde_json::json!("unknown-scope");
    let Err(error) = serde_json::from_value::<LnsSearchConfig>(value) else {
        panic!("unknown reset scope must not deserialize");
    };
    assert!(error.to_string().contains("unknown variant"));
}

#[test]
fn validated_config_binds_hashed_selector_policy_and_debug_mode() {
    let default_digest = LnsSearchConfig::synthetic(1, 1)
        .validate()
        .unwrap()
        .sha256_hex();
    let mut policy_config = LnsSearchConfig::synthetic(1, 1);
    policy_config.neighborhood.operator_selection = OperatorSelectionPolicy::RoundRobin;
    let policy_validated = policy_config.validate().unwrap();
    assert_ne!(policy_validated.sha256_hex(), default_digest);
    let mut policy_selector = policy_validated
        .operator_selector("selector:policy")
        .with_slot(bound_slot())
        .unwrap();
    assert_eq!(
        policy_selector
            .select(&(), 0, 7)
            .unwrap()
            .operator_selection
            .unwrap()
            .policy,
        OperatorSelectionPolicyKind::RoundRobin
    );

    let mut debug_config = LnsSearchConfig::synthetic(1, 1);
    debug_config.neighborhood.operator_selection = OperatorSelectionPolicy::RoundRobin;
    debug_config.neighborhood.debug_mode = OperatorSelectionDebugMode::ForceStaticWeighted;
    let debug_validated = debug_config.validate().unwrap();
    assert_ne!(debug_validated.sha256_hex(), policy_validated.sha256_hex());
    let mut selector = debug_validated
        .operator_selector("selector:from-config")
        .with_slot(bound_slot())
        .unwrap();
    let neighborhood = selector.select(&(), 0, 7).unwrap();
    let evidence = neighborhood.operator_selection.unwrap();
    assert_eq!(evidence.policy, OperatorSelectionPolicyKind::StaticWeighted);
    assert_eq!(
        evidence.debug_mode,
        OperatorSelectionDebugMode::ForceStaticWeighted
    );
}

#[test]
fn common_platform_count_boundary_and_acceptance_history_are_explicit() {
    let common_maximum = usize::try_from(LNS_CONFIG_COMMON_USIZE_MAX).unwrap();
    let mut config = LnsSearchConfig::synthetic(1, 1);
    config.evidence.max_final_violations = LNS_CONFIG_COMMON_USIZE_MAX;
    config.evidence.max_referenced_payload_bytes_per_visit = 0;
    config.evidence.max_referenced_subjects_per_visit = 0;
    config.memory.repeat_window = common_maximum;
    config.restart.archive.capacity = common_maximum;
    config.trajectory.acceptance = MultiLevelAcceptancePolicyConfig::Late {
        history_len: common_maximum,
    };
    let resolved = config.validate().unwrap().resolved_evidence().unwrap();
    assert_eq!(
        resolved.acceptance_history.configured_value,
        Some(LNS_CONFIG_COMMON_USIZE_MAX)
    );
    assert_eq!(
        resolved.acceptance_history.effective_value,
        Some(LNS_CONFIG_COMMON_USIZE_MAX)
    );
    for field in [
        "evidence.max-referenced-payload-bytes-per-visit",
        "evidence.max-referenced-subjects-per-visit",
    ] {
        let evidence = resolved
            .numbers
            .iter()
            .find(|number| number.field == field)
            .unwrap();
        assert_eq!(evidence.effective_value, 0);
        assert!(!evidence.zero_disables);
    }
}

#[test]
fn zero_late_acceptance_history_is_rejected() {
    let mut config = LnsSearchConfig::synthetic(1, 1);
    config.trajectory.acceptance = MultiLevelAcceptancePolicyConfig::Late { history_len: 0 };
    assert_eq!(
        config.validate(),
        Err(LnsSearchConfigError::ZeroLateAcceptanceHistory)
    );
}

#[cfg(target_pointer_width = "64")]
#[test]
fn native_rejects_counts_above_the_common_wasm32_maximum() {
    let oversized = usize::try_from(LNS_CONFIG_COMMON_USIZE_MAX + 1).unwrap();
    let cases = [
        {
            let mut config = LnsSearchConfig::synthetic(1, 1);
            config.evidence.max_final_violations = LNS_CONFIG_COMMON_USIZE_MAX + 1;
            (config, "evidence.max-final-violations")
        },
        {
            let mut config = LnsSearchConfig::synthetic(1, 1);
            config.memory.repeat_window = oversized;
            (config, "memory.repeat-window")
        },
        {
            let mut config = LnsSearchConfig::synthetic(1, 1);
            config.restart.archive.capacity = oversized;
            (config, "archive.capacity")
        },
        {
            let mut config = LnsSearchConfig::synthetic(1, 1);
            config.trajectory.acceptance = MultiLevelAcceptancePolicyConfig::Late {
                history_len: oversized,
            };
            (config, "trajectory.acceptance.late-history-length")
        },
    ];
    for (config, field) in cases {
        let expected = LnsSearchConfigError::PlatformCountOutOfRange {
            field,
            actual: LNS_CONFIG_COMMON_USIZE_MAX + 1,
            maximum: LNS_CONFIG_COMMON_USIZE_MAX,
        };
        assert_eq!(config.validate(), Err(expected.clone()));
        assert_eq!(config.canonical_json(), Err(expected));
    }
}

#[test]
fn draft_attempt_meter_requires_reservation_before_return() {
    let mut meter = DraftAttemptMeter::new("run:1/refiner:a/input:0", 3);
    assert_eq!(meter.reserve(2).unwrap(), 2);
    meter.record_returned(2).unwrap();
    assert_eq!(
        meter.reserve(2),
        Err(DraftAttemptMeterError::OverReservation {
            requested: 2,
            remaining: 1,
        })
    );
    assert_eq!(meter.reserve(1).unwrap(), 1);
    assert_eq!(
        meter.record_returned(2),
        Err(DraftAttemptMeterError::UnreservedDraft)
    );
    meter.record_returned(1).unwrap();
    assert_eq!(meter.reserve(1), Err(DraftAttemptMeterError::WorkExhausted));
    let evidence = meter.finish();
    assert_eq!(evidence.requested, 6);
    assert_eq!(evidence.reserved, 3);
    assert_eq!(evidence.returned, 3);
    assert_eq!(evidence.remaining, 0);
    assert!(evidence.exhausted);
}

#[test]
fn enabled_roles_require_caller_owned_decision_context_before_mutation() {
    let entry = PreLnsOperatorScheduleEntry::enabled(LnsOperatorId::from("seed:a"), 1, 1);
    let options = LnsOptions {
        pre_lns_operators: PreLnsOperatorScheduleConfig {
            entries: vec![entry],
            max_retained_snapshot_bytes: 0x0010_0000,
        },
        ..LnsOptions::synthetic(7, 0)
    };
    let backend = BatchBackend::new(Vec::new());
    let mut ordinary_problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut ordinary_selector = NamedSelector::new(Vec::new());
    assert_eq!(
        run_lns(
            &mut ordinary_problem,
            &mut ordinary_selector,
            &backend,
            options.clone(),
        ),
        Err(LnsRunError::OperatorRegistryRequired {
            lifecycle: constraint_solver_core::OperatorLifecycleKind::PreLns,
        })
    );
    assert_eq!(
        ordinary_problem.focus, 10,
        "preflight must not mutate state"
    );

    let mut evidenced_problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut evidenced_selector = NamedSelector::new(Vec::new());
    let mut observer = NoopObserver;
    assert_eq!(
        run_lns_with_decision_evidence(
            &mut evidenced_problem,
            &mut evidenced_selector,
            &backend,
            options,
            LnsDecisionEvidenceContext::new("run:search", "config:search").unwrap(),
            &mut observer,
        ),
        Err(LnsRunError::OperatorRegistryRequired {
            lifecycle: constraint_solver_core::OperatorLifecycleKind::PreLns,
        })
    );
    assert_eq!(evidenced_problem.focus, 10);
}

#[test]
fn validation_bounds_ucb_policy_scalars() {
    let mut coefficient = LnsSearchConfig::synthetic(1, 1);
    coefficient.neighborhood.operator_selection = OperatorSelectionPolicy::Ucb {
        config: constraint_solver_core::UcbConfig {
            coefficient_ppm: 10_000_001,
            cold_start_min_pulls: constraint_solver_core::DEFAULT_UCB_COLD_START_MIN_PULLS,
            ..constraint_solver_core::UcbConfig::robust_default()
        },
    };
    assert_eq!(
        coefficient.validate(),
        Err(LnsSearchConfigError::UcbCoefficientOutOfRange {
            value: 10_000_001,
            maximum: 10_000_000,
        })
    );

    let mut pulls = LnsSearchConfig::synthetic(1, 1);
    pulls.neighborhood.operator_selection = OperatorSelectionPolicy::Ucb {
        config: constraint_solver_core::UcbConfig {
            coefficient_ppm: 50_000,
            cold_start_min_pulls: std::num::NonZeroU64::new(10_001).expect("nonzero"),
            ..constraint_solver_core::UcbConfig::robust_default()
        },
    };
    assert_eq!(
        pulls.validate(),
        Err(LnsSearchConfigError::UcbColdStartMinPullsOutOfRange {
            value: 10_001,
            maximum: 10_000,
        })
    );

    let mut valid = LnsSearchConfig::synthetic(1, 1);
    valid.neighborhood.operator_selection = OperatorSelectionPolicy::Ucb {
        config: constraint_solver_core::UcbConfig {
            coefficient_ppm: 10_000_000,
            cold_start_min_pulls: std::num::NonZeroU64::new(10_000).expect("nonzero"),
            ..constraint_solver_core::UcbConfig::robust_default()
        },
    };
    assert!(valid.validate().is_ok(), "inclusive maxima must validate");
}

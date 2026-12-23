// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Checked proposal-realization-bound contracts.

#![expect(
    clippy::expect_used,
    clippy::missing_assert_message,
    clippy::panic,
    reason = "contract fixtures fail loudly"
)]

use std::num::NonZeroUsize;

use constraint_solver_core::{
    DestroyOperatorKind, LnsArchiveOptions, LnsExplorationConfig, LnsOperatorAction,
    LnsOperatorActionValidationError, LnsOperatorSelector, LnsOptions, Neighborhood,
    NeighborhoodSelector, OperatorSelectionConfigError, OperatorSelectionSlot,
    ProposalBoundArithmeticOperation, ProposalBoundProjectionWireError,
    ProposalRealizationBoundError, RepairPoolBoundCapability, RepairPoolOptions,
};

#[derive(Clone, Debug)]
struct StaticSelector {
    id: &'static str,
    capability: RepairPoolBoundCapability,
    selections: u64,
}

#[derive(Clone, Debug)]
struct RuntimeIneligibleSelector;

impl NeighborhoodSelector<()> for RuntimeIneligibleSelector {
    fn selector_id(&self) -> &str {
        "runtime-ineligible"
    }

    fn repair_pool_bound_capability(&self) -> RepairPoolBoundCapability {
        RepairPoolBoundCapability::Explicit(nonzero(4))
    }

    fn select(&mut self, _problem: &(), _iteration: u64, _seed: u64) -> Option<Neighborhood> {
        None
    }
}

impl StaticSelector {
    const fn explicit(id: &'static str, width: usize) -> Self {
        Self {
            id,
            capability: RepairPoolBoundCapability::Explicit(nonzero(width)),
            selections: 0,
        }
    }

    const fn uses_default(id: &'static str) -> Self {
        Self {
            id,
            capability: RepairPoolBoundCapability::UsesDefault,
            selections: 0,
        }
    }
}

impl NeighborhoodSelector<()> for StaticSelector {
    fn selector_id(&self) -> &str {
        self.id
    }

    fn repair_pool_bound_capability(&self) -> RepairPoolBoundCapability {
        self.capability
    }

    fn select(&mut self, _problem: &(), _iteration: u64, _seed: u64) -> Option<Neighborhood> {
        self.selections += 1;
        Some(Neighborhood::new(self.id, Vec::new()))
    }
}

#[test]
fn ordinary_bound_uses_safe_maximum_width_and_effective_checkpoint() {
    let selector = portfolio(&[("a", 2), ("b", 5)]);
    let options = LnsOptions::synthetic(1, 9)
        .with_checkpoint_iterations(3)
        .with_archive(LnsArchiveOptions::disabled());
    assert_bound(&selector, &options, 15);
}

#[test]
fn startup_phase_counts_coverage_and_shared_continuation_budget_once() {
    let selector = portfolio(&[("a", 2), ("b", 5)]);
    let options = LnsOptions::synthetic(1, 1)
        .with_archive(LnsArchiveOptions::disabled())
        .with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(4)
                .with_max_sequence_depth(4)
                .with_operator_repeat_attempts(2),
        );
    // coverage = 2 * (2 + 5); continuation = 4 * 5; ordinary fall-through = 5.
    assert_bound(&selector, &options, 39);
}

#[test]
fn depth_one_ignores_positive_continuation_budget_and_zero_repeat_means_one() {
    let selector = portfolio(&[("a", 2), ("b", 5)]);
    let options = LnsOptions::synthetic(1, 1)
        .with_archive(LnsArchiveOptions::disabled())
        .with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(99)
                .with_max_sequence_depth(1)
                .with_operator_repeat_attempts(0),
        );
    assert_bound(&selector, &options, 12);
}

#[test]
fn archive_restart_schedule_bounds_barren_phase_fall_through() {
    let selector = portfolio(&[("a", 2), ("b", 5)]);
    let exploration = LnsExplorationConfig::disabled()
        .with_restart_iterations(2)
        .with_max_sequence_depth(3)
        .with_operator_repeat_attempts(2);

    let threshold_one = LnsOptions::synthetic(1, 4)
        .with_archive(LnsArchiveOptions::elite(1).with_restart_after_non_improving_iterations(1))
        .with_exploration(exploration.clone());
    // Four possible ordinary iterations and three restart phases of 14 + 10 proposals.
    assert_bound(&selector, &threshold_one, 92);

    let threshold_two = LnsOptions::synthetic(1, 5)
        .with_archive(LnsArchiveOptions::elite(1).with_restart_after_non_improving_iterations(2))
        .with_exploration(exploration);
    // Five possible ordinary iterations and two restart phases.
    assert_bound(&selector, &threshold_two, 73);
}

#[test]
fn disabled_or_capacity_zero_archive_and_short_horizon_have_no_restart_phase() {
    let selector = portfolio(&[("a", 5)]);
    let exploration = LnsExplorationConfig::disabled().with_restart_iterations(7);
    for archive in [
        LnsArchiveOptions::disabled(),
        LnsArchiveOptions::elite(0).with_restart_after_non_improving_iterations(1),
    ] {
        assert_bound(
            &selector,
            &LnsOptions::synthetic(1, 3)
                .with_archive(archive)
                .with_exploration(exploration.clone()),
            15,
        );
    }
    assert_bound(
        &selector,
        &LnsOptions::synthetic(1, 2)
            .with_archive(
                LnsArchiveOptions::elite(1).with_restart_after_non_improving_iterations(3),
            )
            .with_exploration(exploration),
        10,
    );
}

#[test]
fn literal_zero_phase_budgets_disable_phases_without_removing_ordinary_work() {
    let selector = portfolio(&[("a", 5)]);
    let options = LnsOptions::synthetic(1, 3)
        .with_archive(LnsArchiveOptions::elite(1).with_restart_after_non_improving_iterations(1))
        .with_exploration(LnsExplorationConfig::disabled());
    assert_bound(&selector, &options, 15);
}

#[test]
fn action_override_wins_over_larger_child_and_default_is_not_copied() {
    let mut override_action = action("override");
    override_action.repair_pool = Some(RepairPoolOptions::up_to(nonzero(3)));
    let selector = LnsOperatorSelector::round_robin("portfolio")
        .with_slot(
            OperatorSelectionSlot::new(override_action, StaticSelector::explicit("child", 99))
                .expect("slot"),
        )
        .expect("portfolio");
    assert_bound(
        &selector,
        &LnsOptions::synthetic(1, 2).with_archive(LnsArchiveOptions::disabled()),
        6,
    );

    let default_selector = LnsOperatorSelector::round_robin("default")
        .with_slot(
            OperatorSelectionSlot::new(action("default"), StaticSelector::uses_default("child"))
                .expect("slot"),
        )
        .expect("portfolio");
    let canonical_default = u64::try_from(RepairPoolOptions::default().max_candidate_count())
        .expect("supported target");
    assert_bound(
        &default_selector,
        &LnsOptions::synthetic(1, 1).with_archive(LnsArchiveOptions::disabled()),
        canonical_default,
    );
}

#[test]
fn unsupported_dynamic_and_empty_portfolios_are_typed() {
    let dynamic = LnsOperatorSelector::round_robin("dynamic")
        .with_slot(
            OperatorSelectionSlot::new(
                action("dynamic"),
                StaticSelector {
                    id: "dynamic-child",
                    capability: RepairPoolBoundCapability::UnsupportedDynamicRepairPool,
                    selections: 0,
                },
            )
            .expect("slot"),
        )
        .expect("portfolio");
    assert_eq!(
        dynamic.proposal_realization_bound(&LnsOptions::synthetic(1, 1)),
        Err(
            ProposalRealizationBoundError::UnsupportedDynamicRepairPool {
                action_id: "op:dynamic".into(),
                selector_id: "dynamic-child".to_owned(),
            }
        )
    );
    let empty = LnsOperatorSelector::<()>::round_robin("empty");
    assert_eq!(
        empty.proposal_realization_bound(&LnsOptions::synthetic(1, 1)),
        Err(ProposalRealizationBoundError::EmptyPortfolio)
    );
}

#[test]
fn runtime_ineligibility_is_conservatively_retained_and_overflow_is_checked() {
    let selector = LnsOperatorSelector::round_robin("ineligible")
        .with_slot(
            OperatorSelectionSlot::new(action("may-return-none"), RuntimeIneligibleSelector)
                .expect("slot"),
        )
        .expect("portfolio");
    assert_bound(
        &selector,
        &LnsOptions::synthetic(1, 2).with_archive(LnsArchiveOptions::disabled()),
        8,
    );

    let max_selector = portfolio(&[("max", usize::MAX)]);
    let error = max_selector
        .proposal_realization_bound(
            &LnsOptions::synthetic(1, 2).with_archive(LnsArchiveOptions::disabled()),
        )
        .expect_err("two maximum-width iterations overflow");
    assert_eq!(
        error,
        ProposalRealizationBoundError::ArithmeticOverflow {
            operation: ProposalBoundArithmeticOperation::Multiply,
            left: 2,
            right: u64::MAX,
        }
    );
}

#[test]
fn projection_wire_is_canonical_validated_and_never_authoritative() {
    let selector = portfolio(&[("a", 2), ("b", 5)]);
    let evidence = selector
        .proposal_bound_projection()
        .expect("projection")
        .evidence();
    evidence.validate().expect("canonical evidence");
    assert_eq!(
        serde_json::to_string(&evidence).expect("json"),
        r#"{"registered_action_count":2,"actions":[{"action_id":"op:a","repair_config_id":"repair-config:default","max_candidates":2},{"action_id":"op:b","repair_config_id":"repair-config:default","max_candidates":5}]}"#
    );

    let mut duplicate = evidence.clone();
    duplicate.actions[1].action_id = duplicate.actions[0].action_id.clone();
    assert_eq!(
        duplicate.validate(),
        Err(ProposalBoundProjectionWireError::DuplicateActionIdentity {
            action_id: "op:a".into(),
        })
    );
    let mut zero = evidence;
    zero.actions[0].max_candidates = 0;
    assert_eq!(
        zero.validate(),
        Err(ProposalBoundProjectionWireError::ZeroMaximum {
            action_id: "op:a".into(),
        })
    );
}

#[test]
fn empty_repair_config_identity_is_rejected_by_authority_and_wire() {
    let mut empty_config_action = action("empty-config");
    empty_config_action.repair_config_id = "".into();
    let authority_error = OperatorSelectionSlot::new(
        empty_config_action,
        StaticSelector::explicit("empty-config", 2),
    )
    .err()
    .expect("empty repair-config identity must be rejected at slot construction");
    assert_eq!(
        authority_error,
        OperatorSelectionConfigError::InvalidAction {
            source: LnsOperatorActionValidationError::EmptyRepairConfigId,
        },
        "slot construction must retain the typed intrinsic action failure",
    );

    let wire = constraint_solver_core::ProposalBoundProjectionEvidence {
        registered_action_count: 1,
        actions: vec![constraint_solver_core::ProposalBoundProjectionRecord {
            action_id: "op:empty-config".into(),
            repair_config_id: "".into(),
            max_candidates: 2,
        }],
    };
    assert_eq!(
        wire.validate(),
        Err(
            ProposalBoundProjectionWireError::EmptyRepairConfigIdentity {
                index: 0,
                action_id: "op:empty-config".into(),
            }
        )
    );
}

#[test]
fn bound_calls_are_byte_identical_and_do_not_advance_selection_state() {
    let options = LnsOptions::synthetic(9, 3).with_archive(LnsArchiveOptions::disabled());
    let mut observed = portfolio(&[("a", 2), ("b", 5)]);
    let mut control = portfolio(&[("a", 2), ("b", 5)]);
    let before = canonical_bytes(&observed, &options);
    let first_observed = observed.select(&(), 0, 9).expect("selection");
    let first_control = control.select(&(), 0, 9).expect("selection");
    assert_eq!(first_observed.name, first_control.name);
    let after = canonical_bytes(&observed, &options);
    assert_eq!(before, after);
    assert_eq!(
        observed.select(&(), 1, 9).expect("selection").name,
        control.select(&(), 1, 9).expect("selection").name,
    );
}

fn portfolio(widths: &[(&'static str, usize)]) -> LnsOperatorSelector<()> {
    widths.iter().fold(
        LnsOperatorSelector::round_robin("portfolio"),
        |selector, (id, width)| {
            selector
                .with_slot(
                    OperatorSelectionSlot::new(action(id), StaticSelector::explicit(id, *width))
                        .expect("slot"),
                )
                .expect("unique action")
        },
    )
}

fn action(id: &str) -> LnsOperatorAction {
    LnsOperatorAction::new(
        format!("op:{id}"),
        DestroyOperatorKind::domain(format!("destroy:{id}")),
    )
}

const fn nonzero(value: usize) -> NonZeroUsize {
    match NonZeroUsize::new(value) {
        Some(nonzero_value) => nonzero_value,
        None => panic!("fixture width must be nonzero"),
    }
}

fn assert_bound(selector: &LnsOperatorSelector<()>, options: &LnsOptions, expected: u64) {
    assert_eq!(
        selector
            .proposal_realization_bound(options)
            .expect("checked bound")
            .max_realized_proposals,
        expected,
    );
}

fn canonical_bytes(selector: &LnsOperatorSelector<()>, options: &LnsOptions) -> Vec<u8> {
    serde_json::to_vec(&(
        selector
            .proposal_bound_projection()
            .expect("projection")
            .evidence(),
        selector.proposal_realization_bound(options),
    ))
    .expect("canonical bytes")
}

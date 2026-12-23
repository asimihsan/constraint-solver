// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

#![expect(
    clippy::expect_used,
    clippy::redundant_pub_crate,
    reason = "shared parity fixtures fail loudly and expose one parent-module helper"
)]

use std::num::NonZeroUsize;

use constraint_solver_core::{
    DestroyOperatorKind, LnsArchiveOptions, LnsOperatorAction, LnsOperatorActionValidationError,
    LnsOperatorSelector, LnsOptions, Neighborhood, NeighborhoodSelector,
    OperatorSelectionConfigError, OperatorSelectionSlot, RepairPoolBoundCapability,
};
use serde::Serialize;

#[derive(Clone, Debug)]
struct StaticSelector {
    id: &'static str,
    width: NonZeroUsize,
}

impl NeighborhoodSelector<()> for StaticSelector {
    fn selector_id(&self) -> &str {
        self.id
    }

    fn repair_pool_bound_capability(&self) -> RepairPoolBoundCapability {
        RepairPoolBoundCapability::Explicit(self.width)
    }

    fn select(&mut self, _problem: &(), _iteration: u64, _seed: u64) -> Option<Neighborhood> {
        Some(Neighborhood::new(self.id, Vec::new()))
    }
}

#[derive(Serialize)]
struct ParityEnvelope {
    projection: constraint_solver_core::ProposalBoundProjectionEvidence,
    ordinary_bound: constraint_solver_core::ProposalRealizationBound,
    unsupported_error: constraint_solver_core::ProposalRealizationBoundError,
    overflow_error: constraint_solver_core::ProposalRealizationBoundError,
    empty_config_authority_error: OperatorSelectionConfigError,
    empty_config_wire_error: constraint_solver_core::ProposalBoundProjectionWireError,
    oversized_batch_error: constraint_solver_core::RepairBatchValidationError,
    oversized_request_error: constraint_solver_core::RepairBatchValidationError,
}

pub(super) fn canonical_parity_bytes() -> Vec<u8> {
    let selector = selector_with_width(
        "common-max",
        usize::try_from(u32::MAX).expect("all supported targets represent u32"),
    );
    let projection = selector
        .proposal_bound_projection()
        .expect("common maximum projects")
        .evidence();
    let ordinary_bound = selector
        .proposal_realization_bound(
            &LnsOptions::synthetic(7, 2).with_archive(LnsArchiveOptions::disabled()),
        )
        .expect("common maximum times two fits u64");

    let unsupported = LnsOperatorSelector::round_robin("unsupported")
        .with_slot(
            OperatorSelectionSlot::new(
                LnsOperatorAction::new(
                    "op:dynamic",
                    DestroyOperatorKind::domain("destroy:dynamic"),
                ),
                UnsupportedSelector,
            )
            .expect("slot"),
        )
        .expect("portfolio");
    let unsupported_error = unsupported
        .proposal_realization_bound(&LnsOptions::synthetic(7, 1))
        .expect_err("dynamic capability is unsupported");
    let overflow_error = selector
        .proposal_realization_bound(
            &LnsOptions::synthetic(7, u64::MAX).with_archive(LnsArchiveOptions::disabled()),
        )
        .expect_err("canonical multiplication overflows");
    let mut empty_action = LnsOperatorAction::new(
        "op:empty-config",
        DestroyOperatorKind::domain("destroy:empty-config"),
    );
    empty_action.repair_config_id = "".into();
    let empty_config_authority_error = OperatorSelectionSlot::new(
        empty_action,
        StaticSelector {
            id: "empty-config",
            width: NonZeroUsize::MIN,
        },
    )
    .err()
    .expect("empty repair-config identity must be rejected at slot construction");
    assert_eq!(
        empty_config_authority_error,
        OperatorSelectionConfigError::InvalidAction {
            source: LnsOperatorActionValidationError::EmptyRepairConfigId,
        },
        "slot construction must retain the typed intrinsic action failure",
    );
    let empty_config_wire_error = constraint_solver_core::ProposalBoundProjectionEvidence {
        registered_action_count: 1,
        actions: vec![constraint_solver_core::ProposalBoundProjectionRecord {
            action_id: "op:empty-config".into(),
            repair_config_id: "".into(),
            max_candidates: 1,
        }],
    }
    .validate()
    .expect_err("empty wire config identity is rejected");
    let oversized_batch_error =
        constraint_solver_core::RepairBatchValidationError::CandidateCountExceedsRequestedMaximum {
            requested: 2,
            returned: 3,
        };
    let oversized_request_error =
        constraint_solver_core::RepairBatchValidationError::RequestedPoolExceedsFinalizedMaximum {
            requested: 3,
            finalized_maximum: 2,
        };
    serde_json::to_vec(&ParityEnvelope {
        projection,
        ordinary_bound,
        unsupported_error,
        overflow_error,
        empty_config_authority_error,
        empty_config_wire_error,
        oversized_batch_error,
        oversized_request_error,
    })
    .expect("canonical parity JSON")
}

fn selector_with_width(id: &'static str, width: usize) -> LnsOperatorSelector<()> {
    LnsOperatorSelector::round_robin("parity")
        .with_slot(
            OperatorSelectionSlot::new(
                LnsOperatorAction::new(
                    format!("op:{id}"),
                    DestroyOperatorKind::domain(format!("destroy:{id}")),
                ),
                StaticSelector {
                    id,
                    width: NonZeroUsize::new(width).expect("fixture width is nonzero"),
                },
            )
            .expect("slot"),
        )
        .expect("portfolio")
}

#[derive(Clone, Debug)]
struct UnsupportedSelector;

impl NeighborhoodSelector<()> for UnsupportedSelector {
    fn selector_id(&self) -> &str {
        "dynamic-child"
    }

    fn select(&mut self, _problem: &(), _iteration: u64, _seed: u64) -> Option<Neighborhood> {
        None
    }
}

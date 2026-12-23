// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use crate::{LnsDecisionEvidenceContext, LnsOptions, LnsRunError};

pub(super) fn require_score_only_context(
    context: &LnsDecisionEvidenceContext,
) -> Result<(), LnsRunError> {
    if context
        .validated_objective_observation_contract()?
        .is_some()
    {
        Err(LnsRunError::ObjectiveEvaluatorRequired)
    } else {
        Ok(())
    }
}

pub(super) fn require_no_refinement_without_registry(
    options: &LnsOptions,
) -> Result<(), LnsRunError> {
    require_no_operator_registry(options)
}

pub(super) fn require_no_operator_registry(options: &LnsOptions) -> Result<(), LnsRunError> {
    if options.pre_lns_operators.has_enabled_entries() {
        Err(LnsRunError::OperatorRegistryRequired {
            lifecycle: crate::OperatorLifecycleKind::PreLns,
        })
    } else if options.proposal_refiners.has_enabled_entries() {
        Err(LnsRunError::OperatorRegistryRequired {
            lifecycle: crate::OperatorLifecycleKind::Refinement,
        })
    } else {
        Ok(())
    }
}

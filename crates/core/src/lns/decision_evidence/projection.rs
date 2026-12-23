// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Small typed projection inputs shared by the online recorder.

use super::{
    LnsDecisionEvidenceContext, LnsDecisionExecutionContext, LnsProposalDecisionIdentity,
    LnsStepDecisionIdentity,
};
use crate::{EvaluatedScore, RepairCandidateEvaluation};

pub(super) struct ProposalProjectionInput<'projection> {
    pub identity: LnsProposalDecisionIdentity,
    pub evaluation: &'projection RepairCandidateEvaluation,
    pub operator_action: Option<&'projection crate::LnsOperatorAction>,
    pub current_score: &'projection EvaluatedScore,
    pub best_so_far_before_decision: &'projection EvaluatedScore,
    pub context: &'projection LnsDecisionEvidenceContext,
}

pub(super) fn step_identity(
    context: &LnsDecisionEvidenceContext,
    outer_iteration: u64,
    execution: LnsDecisionExecutionContext,
    phase_instance_ordinal: Option<u64>,
    trajectory_ordinal: Option<u64>,
    step_decision_ordinal: u64,
) -> LnsStepDecisionIdentity {
    LnsStepDecisionIdentity {
        run_id: context.run_id.clone(),
        outer_iteration,
        execution,
        phase_instance_ordinal,
        trajectory_ordinal,
        step_decision_ordinal,
    }
}

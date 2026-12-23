// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Scoped draft normalization, failure disposition, and convergent deduplication.

use std::collections::BTreeMap;

use crate::{
    DomainEvidenceRef, ProposalRefinementOutcomeAction, RefinementPathStep, RepairCandidate,
    RepairSource,
};

use super::{
    Branch, ConvergentRefinementAlias, InputDisposition, ProposalRefinementExecutionError,
    ProposalRefinementInvocationFailure, ProposalRefinementLayerBinding, ProposalRefinementVisit,
};

pub(super) struct NormalizedOutputs {
    branches: Vec<Branch>,
    unchanged: Vec<crate::UnchangedRefinementOutput>,
}

impl NormalizedOutputs {
    pub(super) fn into_parts(self) -> (Vec<Branch>, Vec<crate::UnchangedRefinementOutput>) {
        (self.branches, self.unchanged)
    }
}

pub(super) fn merged_domain_evidence(
    changed: &[crate::RefinementOutputNode],
    unchanged: &[crate::UnchangedRefinementOutput],
) -> Vec<DomainEvidenceRef> {
    let mut children = changed
        .iter()
        .map(|node| {
            (
                node.path
                    .steps
                    .last()
                    .expect("changed node has a step")
                    .child_ordinal,
                &node.domain_evidence,
            )
        })
        .chain(
            unchanged
                .iter()
                .map(|output| (output.child_ordinal, &output.domain_evidence)),
        )
        .collect::<Vec<_>>();
    children.sort_by_key(|(ordinal, _)| *ordinal);
    children
        .into_iter()
        .flat_map(|(_, evidence)| evidence.iter().cloned())
        .collect()
}

pub(super) fn normalize_drafts(
    layer: &ProposalRefinementLayerBinding,
    subproblem: &crate::RepairSubproblem,
    parent: Branch,
    drafts: Vec<super::super::OperatorCandidateDraft>,
    visit_ordinal: u64,
    producing_visit: crate::OperatorVisitId,
) -> Result<NormalizedOutputs, ProposalRefinementInvocationFailure> {
    let mut outputs = Vec::with_capacity(drafts.len());
    let mut unchanged = Vec::new();
    let mut unchanged_emitted = false;
    for (child_ordinal, draft) in drafts.into_iter().enumerate() {
        let scoped = draft
            .assignment
            .scoped_to_entities(subproblem.assignment_scope_entities());
        if scoped.ignored_assignment_count != 0 {
            return Err(ProposalRefinementInvocationFailure::ScopeViolation {
                operator_id: layer.operator_id.clone(),
                ignored_count: scoped.ignored_assignment_count,
            });
        }
        let fingerprint = scoped.assignment.fingerprint();
        if fingerprint == parent.candidate.assignment_fingerprint {
            unchanged.push(crate::UnchangedRefinementOutput {
                producing_operator_visit: producing_visit.clone(),
                child_ordinal: u64::try_from(child_ordinal).map_err(|_error| {
                    ProposalRefinementInvocationFailure::IdentityIntegerOverflow
                })?,
                parent_assignment_fingerprint: parent.candidate.assignment_fingerprint.clone(),
                domain_evidence: draft.domain_evidence,
            });
            if !unchanged_emitted {
                outputs.push(parent.clone());
                unchanged_emitted = true;
            }
            continue;
        }
        let mut path = parent.path.clone();
        path.steps.push(RefinementPathStep {
            schedule_slot: layer.schedule_slot,
            visit_ordinal,
            child_ordinal: u64::try_from(child_ordinal)
                .map_err(|_error| ProposalRefinementInvocationFailure::IdentityIntegerOverflow)?,
        });
        let mut source = RepairSource::new(draft.source_label);
        source
            .fingerprint
            .clone_from(&parent.candidate.source.fingerprint);
        let mut candidate =
            RepairCandidate::new("refinement:intermediate", source, scoped.assignment);
        candidate.assignment_fingerprint = fingerprint;
        outputs.push(Branch {
            root_candidate_id: parent.root_candidate_id.clone(),
            candidate,
            path,
            domain_evidence: draft.domain_evidence,
            producing_operator_visit: Some(producing_visit.clone()),
        });
    }
    Ok(NormalizedOutputs {
        branches: outputs,
        unchanged,
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "closed outcome evidence remains explicit"
)]
pub(super) fn outcome_disposition(
    operator_id: &crate::LnsOperatorId,
    visit_id: crate::OperatorVisitId,
    visit_parent: crate::OperatorVisitParent,
    action: ProposalRefinementOutcomeAction,
    parent: Branch,
    outcome: &'static str,
    visit_outcome: crate::OperatorVisitOutcome,
    work: super::super::OperatorWorkEvidence,
) -> Result<InputDisposition, ProposalRefinementExecutionError> {
    let visit = || ProposalRefinementVisit {
        id: visit_id.clone(),
        parent: visit_parent.clone(),
        outcome: visit_outcome.clone(),
        disposition: match action {
            ProposalRefinementOutcomeAction::DropInput => crate::RefinementVisitDisposition::Drop,
            ProposalRefinementOutcomeAction::PassThroughInput => {
                crate::RefinementVisitDisposition::PassThrough
            }
            ProposalRefinementOutcomeAction::RollbackLayerAndPassThrough => {
                crate::RefinementVisitDisposition::Rollback
            }
            ProposalRefinementOutcomeAction::TerminateRun => {
                crate::RefinementVisitDisposition::Drop
            }
        },
        domain_evidence: Vec::new(),
        realized_outputs: Vec::new(),
        unchanged_outputs: Vec::new(),
        work: work.clone(),
    };
    match action {
        ProposalRefinementOutcomeAction::DropInput => {
            Ok(InputDisposition::Outputs(Vec::new(), visit()))
        }
        ProposalRefinementOutcomeAction::PassThroughInput => {
            Ok(InputDisposition::Outputs(vec![parent], visit()))
        }
        ProposalRefinementOutcomeAction::RollbackLayerAndPassThrough => {
            Ok(InputDisposition::RollbackLayer(visit()))
        }
        ProposalRefinementOutcomeAction::TerminateRun => {
            Err(ProposalRefinementExecutionError::Terminated {
                operator_id: operator_id.clone(),
                outcome,
                visits: vec![visit()],
            })
        }
    }
}

pub(super) fn deduplicate(
    branches: Vec<Branch>,
    aliases: &mut Vec<ConvergentRefinementAlias>,
) -> Vec<Branch> {
    let mut retained: Vec<Branch> = Vec::new();
    let mut fingerprints: BTreeMap<crate::RepairAssignmentFingerprint, usize> = BTreeMap::new();
    for branch in branches {
        if let Some(&winner) = fingerprints.get(&branch.candidate.assignment_fingerprint) {
            aliases.push(ConvergentRefinementAlias {
                schema_version: crate::CONVERGENT_REFINEMENT_ALIAS_SCHEMA_VERSION,
                discarded_path: branch.path,
                retained_path: retained[winner].path.clone(),
                assignment_fingerprint: branch.candidate.assignment_fingerprint,
            });
        } else {
            fingerprints.insert(
                branch.candidate.assignment_fingerprint.clone(),
                retained.len(),
            );
            retained.push(branch);
        }
    }
    retained
}

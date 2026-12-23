// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Metered reconstruction of authenticated portable prefixes.

use super::check_work;
use super::replay::{ReplayPathResult, replay_path_metered};
use crate::domain_enumeration::tree::{
    DeterministicTreeNodeProjection, TreeNodeCertificate, validate_domain,
};
use crate::domain_enumeration::{TreeDomainRun, TreeExpansionAdapter, TreeExpansionError};

pub(super) enum PrefixValidationOutcome {
    Complete {
        authority: Vec<TreeNodeCertificate>,
    },
    Insufficient {
        work_used: u64,
        minimum_next_work: u64,
    },
}

pub(super) fn revalidate_prefix<A: TreeExpansionAdapter>(
    adapter: &A,
    run: &super::TreeRunIdentity,
    root: &A::State,
    root_context: &A::Context,
    expected: &[DeterministicTreeNodeProjection],
    work_limit: u64,
) -> Result<PrefixValidationOutcome, TreeExpansionError> {
    let mut authority = Vec::with_capacity(expected.len());
    let mut work_used = 0_u64;
    let mut remaining = work_limit;
    for node in expected {
        let (mut state, mut context, replay_work) =
            match replay_path_metered(adapter, root, root_context, node.path(), remaining)? {
                ReplayPathResult::Complete {
                    state,
                    context,
                    work_used: replay_work,
                } => (state, context, replay_work),
                ReplayPathResult::Paused { work_used: used } => {
                    return Ok(PrefixValidationOutcome::Insufficient {
                        work_used: work_used
                            .checked_add(used)
                            .ok_or(TreeExpansionError::ArithmeticOverflow)?,
                        minimum_next_work: u64::try_from(node.path().depth())
                            .map_err(|_error| TreeExpansionError::ArithmeticOverflow)?
                            .checked_add(2)
                            .ok_or(TreeExpansionError::ArithmeticOverflow)?,
                    });
                }
            };
        work_used = work_used
            .checked_add(replay_work)
            .ok_or(TreeExpansionError::ArithmeticOverflow)?;
        remaining = remaining
            .checked_sub(replay_work)
            .ok_or(TreeExpansionError::ArithmeticOverflow)?;
        let validation = adapter
            .validation_context(&state, &context, node.path())
            .map_err(|message| domain_error(node, message))?;
        let domain = match adapter
            .actions_until(&mut state, &mut context, None, remaining)
            .map_err(|message| domain_error(node, message))?
        {
            TreeDomainRun::Complete {
                work_used: used,
                domain,
            } => {
                check_work(used, remaining)?;
                work_used = work_used
                    .checked_add(used)
                    .ok_or(TreeExpansionError::ArithmeticOverflow)?;
                remaining = remaining
                    .checked_sub(used)
                    .ok_or(TreeExpansionError::ArithmeticOverflow)?;
                *domain
            }
            TreeDomainRun::Paused {
                work_used: used, ..
            } => {
                check_work(used, remaining)?;
                return Ok(PrefixValidationOutcome::Insufficient {
                    work_used: work_used
                        .checked_add(used)
                        .ok_or(TreeExpansionError::ArithmeticOverflow)?,
                    minimum_next_work: used
                        .checked_add(1)
                        .ok_or(TreeExpansionError::ArithmeticOverflow)?,
                });
            }
        };
        validate_domain(&domain, &validation, node.path())?;
        let evidence = domain.certificate.evidence().clone();
        let at_boundary = node.path().depth()
            == usize::try_from(run.requested_depth().get())
                .map_err(|_error| TreeExpansionError::ArithmeticOverflow)?;
        let terminal = !at_boundary
            && evidence
                .action_cardinality()
                .is_some_and(|cardinality| cardinality == 0);
        let actual = DeterministicTreeNodeProjection::checked(
            node.path().clone(),
            evidence,
            run.requested_depth(),
        )?;
        if actual != *node {
            return Err(super::replay_error(
                "completed prefix diverged during finalization",
            ));
        }
        authority.push(TreeNodeCertificate {
            path: node.path().clone(),
            domain_certificate: domain.certificate,
            required_children: node.required_children().to_vec(),
            depth_boundary: at_boundary,
            terminal,
        });
    }
    Ok(PrefixValidationOutcome::Complete { authority })
}

fn domain_error(node: &DeterministicTreeNodeProjection, message: String) -> TreeExpansionError {
    TreeExpansionError::Domain {
        path: node.path().clone(),
        message,
    }
}

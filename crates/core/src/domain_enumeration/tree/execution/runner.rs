// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Canonical replay executor for bounded and resumed tree work.

use std::collections::VecDeque;

use super::finalization::{PrefixValidationOutcome, revalidate_prefix};
use super::replay::{ReplayPathResult, replay_path_metered};
use super::{TreeReplayCheckpoint, check_work, replay_error};
use crate::domain_enumeration::tree::{
    DeterministicTreeExpansionReport, DeterministicTreeNodeProjection, DeterministicTreeRunReport,
    TreeDomainRun, TreeRunDisposition, TreeRunIdentity,
};
use crate::domain_enumeration::tree::{TreeNodeCertificate, report_from_nodes, validate_domain};
use crate::domain_enumeration::{
    CheckpointAuthority, TreeExpansionAdapter, TreeExpansionError, TreePath,
};

/// Starts bounded expansion from an immutable caller-owned root.
pub fn run_tree_until<A: TreeExpansionAdapter>(
    adapter: &A,
    run: &TreeRunIdentity,
    authority: &CheckpointAuthority,
    root: &A::State,
    root_context: &A::Context,
    work_limit: u64,
) -> TreeRunDisposition {
    execute(
        adapter,
        run,
        authority,
        root,
        root_context,
        ReplayState {
            frontier: VecDeque::from([TreePath::root()]),
            completed_nodes: Vec::new(),
            completed_authority: Vec::new(),
            cursor: None,
            completed_work: 0,
        },
        work_limit,
    )
    .unwrap_or_else(TreeRunDisposition::Failed)
}

/// Resumes by replaying canonical paths from the supplied immutable root.
#[expect(
    clippy::too_many_arguments,
    reason = "explicit replay authority boundary"
)]
pub fn resume_tree_until<A: TreeExpansionAdapter>(
    adapter: &A,
    run: &TreeRunIdentity,
    authority: &CheckpointAuthority,
    root: &A::State,
    root_context: &A::Context,
    checkpoint: &TreeReplayCheckpoint,
    work_limit: u64,
) -> TreeRunDisposition {
    let result = (|| {
        checkpoint.validate_mac(authority)?;
        validate_checkpoint_run(run, checkpoint)?;
        execute(
            adapter,
            run,
            authority,
            root,
            root_context,
            ReplayState {
                frontier: checkpoint.frontier().iter().cloned().collect(),
                completed_nodes: checkpoint.completed_nodes().to_vec(),
                completed_authority: Vec::new(),
                cursor: checkpoint.current_proof_cursor().cloned(),
                completed_work: checkpoint.completed_work(),
            },
            work_limit,
        )
    })();
    result.unwrap_or_else(TreeRunDisposition::Failed)
}

struct ReplayState {
    frontier: VecDeque<TreePath>,
    completed_nodes: Vec<DeterministicTreeNodeProjection>,
    completed_authority: Vec<TreeNodeCertificate>,
    cursor: Option<super::TreeProofCursor>,
    completed_work: u64,
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "explicit authority boundary"
)]
fn execute<A: TreeExpansionAdapter>(
    adapter: &A,
    run: &TreeRunIdentity,
    authority: &CheckpointAuthority,
    root: &A::State,
    root_context: &A::Context,
    mut replay: ReplayState,
    work_limit: u64,
) -> Result<TreeRunDisposition, TreeExpansionError> {
    validate_root(adapter, run, root, root_context)?;
    let initial_work = replay.completed_work;
    loop {
        let Some(path) = replay.frontier.front().cloned() else {
            return finalize(
                adapter,
                run,
                authority,
                root,
                root_context,
                replay,
                initial_work,
                work_limit,
            );
        };
        let replay_consumed = replay
            .completed_work
            .checked_sub(initial_work)
            .ok_or(TreeExpansionError::ArithmeticOverflow)?;
        let mut remaining = work_limit.saturating_sub(replay_consumed);
        let proof_cursor = replay.cursor.take();
        let (mut state, mut context, replay_work) =
            match replay_path_metered(adapter, root, root_context, &path, remaining)? {
                ReplayPathResult::Complete {
                    state,
                    context,
                    work_used,
                } => (state, context, work_used),
                ReplayPathResult::Paused { work_used } => {
                    check_work(work_used, remaining)?;
                    replay.completed_work = replay
                        .completed_work
                        .checked_add(work_used)
                        .ok_or(TreeExpansionError::ArithmeticOverflow)?;
                    let minimum = u64::try_from(path.depth())
                        .map_err(|_error| TreeExpansionError::ArithmeticOverflow)?
                        .checked_add(1)
                        .ok_or(TreeExpansionError::ArithmeticOverflow)?
                        .max(work_limit.saturating_mul(2).max(1));
                    let checkpoint = TreeReplayCheckpoint::seal(
                        run,
                        authority,
                        replay.frontier.into(),
                        false,
                        replay.completed_nodes,
                        proof_cursor,
                        minimum,
                        replay.completed_work,
                    )?;
                    return Ok(TreeRunDisposition::Paused(Box::new(checkpoint)));
                }
            };
        replay.completed_work = replay
            .completed_work
            .checked_add(replay_work)
            .ok_or(TreeExpansionError::ArithmeticOverflow)?;
        replay.cursor = proof_cursor;
        let consumed_after_replay = replay
            .completed_work
            .checked_sub(initial_work)
            .ok_or(TreeExpansionError::ArithmeticOverflow)?;
        remaining = work_limit.saturating_sub(consumed_after_replay);
        let expected = adapter
            .validation_context(&state, &context, &path)
            .map_err(|message| domain_error(&path, message))?;
        match adapter
            .actions_until(&mut state, &mut context, replay.cursor.as_ref(), remaining)
            .map_err(|message| domain_error(&path, message))?
        {
            TreeDomainRun::Paused { work_used, cursor } => {
                check_work(work_used, remaining)?;
                replay.completed_work = replay
                    .completed_work
                    .checked_add(work_used)
                    .ok_or(TreeExpansionError::ArithmeticOverflow)?;
                let minimum = u64::try_from(path.depth())
                    .map_err(|_error| TreeExpansionError::ArithmeticOverflow)?
                    .checked_add(1)
                    .ok_or(TreeExpansionError::ArithmeticOverflow)?
                    .max(work_limit.saturating_mul(2).max(1));
                let checkpoint = TreeReplayCheckpoint::seal(
                    run,
                    authority,
                    replay.frontier.into(),
                    false,
                    replay.completed_nodes,
                    Some(cursor),
                    minimum,
                    replay.completed_work,
                )?;
                return Ok(TreeRunDisposition::Paused(Box::new(checkpoint)));
            }
            TreeDomainRun::Complete { work_used, domain } => {
                check_work(work_used, remaining)?;
                validate_domain(&domain, &expected, &path)?;
                replay.completed_work = replay
                    .completed_work
                    .checked_add(work_used)
                    .ok_or(TreeExpansionError::ArithmeticOverflow)?;
                let projection = DeterministicTreeNodeProjection::checked(
                    path.clone(),
                    domain.certificate.evidence().clone(),
                    run.requested_depth(),
                )?;
                let at_boundary = path.depth()
                    == usize::try_from(run.requested_depth().get())
                        .map_err(|_error| TreeExpansionError::ArithmeticOverflow)?;
                let terminal = !at_boundary && domain.actions.is_empty();
                let authority_node = TreeNodeCertificate {
                    path,
                    domain_certificate: domain.certificate,
                    required_children: projection.required_children().to_vec(),
                    depth_boundary: at_boundary,
                    terminal,
                };
                let children = projection.required_children().to_vec();
                replay.completed_nodes.push(projection);
                replay.completed_authority.push(authority_node);
                replay.frontier.pop_front();
                for child in children.into_iter().rev() {
                    replay.frontier.push_front(child);
                }
                replay.cursor = None;
            }
        }
    }
}

#[expect(clippy::too_many_arguments, reason = "explicit finalization authority")]
fn finalize<A: TreeExpansionAdapter>(
    adapter: &A,
    run: &TreeRunIdentity,
    authority: &CheckpointAuthority,
    root: &A::State,
    root_context: &A::Context,
    replay: ReplayState,
    initial_work: u64,
    work_limit: u64,
) -> Result<TreeRunDisposition, TreeExpansionError> {
    if replay.completed_authority.len() == replay.completed_nodes.len() {
        return finish(run, replay.completed_nodes, replay.completed_authority);
    }
    let consumed = replay
        .completed_work
        .checked_sub(initial_work)
        .ok_or(TreeExpansionError::ArithmeticOverflow)?;
    let remaining = work_limit.saturating_sub(consumed);
    let outcome = revalidate_prefix(
        adapter,
        run,
        root,
        root_context,
        &replay.completed_nodes,
        remaining,
    )?;
    match outcome {
        PrefixValidationOutcome::Insufficient {
            work_used,
            minimum_next_work,
        } => {
            let completed_work = replay
                .completed_work
                .checked_add(work_used)
                .ok_or(TreeExpansionError::ArithmeticOverflow)?;
            let minimum = minimum_next_work.max(work_limit.saturating_mul(2).max(1));
            let checkpoint = TreeReplayCheckpoint::seal(
                run,
                authority,
                Vec::new(),
                true,
                replay.completed_nodes,
                None,
                minimum,
                completed_work,
            )?;
            Ok(TreeRunDisposition::Paused(Box::new(checkpoint)))
        }
        PrefixValidationOutcome::Complete {
            authority: completed_authority,
        } => finish(run, replay.completed_nodes, completed_authority),
    }
}

fn finish(
    run: &TreeRunIdentity,
    completed: Vec<DeterministicTreeNodeProjection>,
    completed_authority: Vec<TreeNodeCertificate>,
) -> Result<TreeRunDisposition, TreeExpansionError> {
    let authority = report_from_nodes(completed_authority, run.requested_depth())?;
    let deterministic =
        DeterministicTreeExpansionReport::from_authority(&authority, run.requested_depth())?;
    if deterministic.nodes() != completed {
        return Err(replay_error(
            "completed prefix diverged from checked full replay",
        ));
    }
    Ok(TreeRunDisposition::Complete(DeterministicTreeRunReport {
        authority,
        deterministic,
    }))
}

pub(in crate::domain_enumeration::tree) fn validate_root<A: TreeExpansionAdapter>(
    adapter: &A,
    run: &TreeRunIdentity,
    root: &A::State,
    root_context: &A::Context,
) -> Result<[u8; 32], TreeExpansionError> {
    let actual_identity = adapter
        .node_identity(root, root_context, &TreePath::root())
        .map_err(|message| domain_error(&TreePath::root(), message))?;
    let actual_digest = actual_identity
        .digest()
        .map_err(|error| replay_error(&error.to_string()))?
        .0;
    let declared_digest = run
        .root_identity()
        .digest()
        .map_err(|error| replay_error(&error.to_string()))?
        .0;
    if actual_identity != *run.root_identity() || actual_digest != declared_digest {
        return Err(replay_error(
            "caller root identity does not match run identity",
        ));
    }
    let context = adapter
        .validation_context(root, root_context, &TreePath::root())
        .map_err(|message| domain_error(&TreePath::root(), message))?;
    if context.manifest_identity() != &run.root_identity().manifest_identity {
        return Err(replay_error(
            "caller root manifest does not match run identity",
        ));
    }
    Ok(actual_digest)
}

fn validate_checkpoint_run(
    run: &TreeRunIdentity,
    checkpoint: &TreeReplayCheckpoint,
) -> Result<(), TreeExpansionError> {
    let root_digest = run
        .root_identity()
        .digest()
        .map_err(|error| replay_error(&error.to_string()))?
        .0;
    if checkpoint.run_digest() != run.digest()?
        || checkpoint.root_digest() != root_digest
        || checkpoint.requested_depth() != run.requested_depth()
        || checkpoint.work_policy_identity() != run.work_policy_identity()
    {
        return Err(replay_error(
            "checkpoint is stale or belongs to another run",
        ));
    }
    Ok(())
}

fn domain_error(path: &TreePath, message: String) -> TreeExpansionError {
    TreeExpansionError::Domain {
        path: path.clone(),
        message,
    }
}

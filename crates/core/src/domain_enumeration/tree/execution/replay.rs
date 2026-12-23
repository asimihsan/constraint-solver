// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Bounded canonical reconstruction helpers.

use super::{check_work, replay_error};
use crate::domain_enumeration::tree::{TreeDomainRun, validate_domain};
use crate::domain_enumeration::{TreeExpansionAdapter, TreeExpansionError, TreePath};

pub(super) enum ReplayPathResult<S, C> {
    Complete {
        state: S,
        context: C,
        work_used: u64,
    },
    Paused {
        work_used: u64,
    },
}

pub(in crate::domain_enumeration::tree) fn replay_path<A: TreeExpansionAdapter>(
    adapter: &A,
    root: &A::State,
    root_context: &A::Context,
    target: &TreePath,
) -> Result<(A::State, A::Context), TreeExpansionError> {
    let result = replay_path_metered(adapter, root, root_context, target, u64::MAX)?;
    match result {
        ReplayPathResult::Complete { state, context, .. } => Ok((state, context)),
        ReplayPathResult::Paused { .. } => {
            Err(replay_error("unbounded path replay unexpectedly paused"))
        }
    }
}

pub(super) fn replay_path_metered<A: TreeExpansionAdapter>(
    adapter: &A,
    root: &A::State,
    root_context: &A::Context,
    target: &TreePath,
    work_limit: u64,
) -> Result<ReplayPathResult<A::State, A::Context>, TreeExpansionError> {
    let mut state = adapter
        .clone_state(root)
        .map_err(|message| isolation_error(target, message))?;
    let mut context = adapter
        .clone_context(root_context)
        .map_err(|message| isolation_error(target, message))?;
    let mut path = TreePath::root();
    let mut work_used = 0_u64;
    let mut remaining = work_limit;
    for ordinal in target.ordinals() {
        let expected = adapter
            .validation_context(&state, &context, &path)
            .map_err(|message| domain_error(&path, message))?;
        let result = adapter
            .actions_until(&mut state, &mut context, None, remaining)
            .map_err(|message| domain_error(&path, message))?;
        match result {
            TreeDomainRun::Paused {
                work_used: used, ..
            } => {
                check_work(used, remaining)?;
                return Ok(ReplayPathResult::Paused {
                    work_used: work_used
                        .checked_add(used)
                        .ok_or(TreeExpansionError::ArithmeticOverflow)?,
                });
            }
            TreeDomainRun::Complete {
                work_used: used,
                domain,
            } => {
                check_work(used, remaining)?;
                validate_domain(&domain, &expected, &path)?;
                work_used = work_used
                    .checked_add(used)
                    .ok_or(TreeExpansionError::ArithmeticOverflow)?;
                remaining = remaining
                    .checked_sub(used)
                    .ok_or(TreeExpansionError::ArithmeticOverflow)?;
                let action_index = usize::try_from(*ordinal)
                    .map_err(|_error| TreeExpansionError::ArithmeticOverflow)?;
                let action = domain
                    .actions
                    .get(action_index)
                    .ok_or(TreeExpansionError::InvalidComposition)?;
                path = path.child(*ordinal);
                adapter
                    .apply(&mut state, &mut context, action)
                    .map_err(|message| TreeExpansionError::Application {
                        path: path.clone(),
                        message,
                    })?;
            }
        }
    }
    Ok(ReplayPathResult::Complete {
        state,
        context,
        work_used,
    })
}

fn domain_error(path: &TreePath, message: String) -> TreeExpansionError {
    TreeExpansionError::Domain {
        path: path.clone(),
        message,
    }
}

fn isolation_error(path: &TreePath, message: String) -> TreeExpansionError {
    TreeExpansionError::Isolation {
        path: path.clone(),
        message,
    }
}

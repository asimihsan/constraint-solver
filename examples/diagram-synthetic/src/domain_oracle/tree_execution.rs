// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Portable monolithic, resumed, and canonical-shard execution proof.

use constraint_solver_core::{
    CheckpointAuthority, CpSolveBudget, DeterministicTreeExpansionReport, FiniteTreeDepth,
    TreePath, TreeReplayCheckpoint, TreeRunDisposition, TreeRunIdentity, TreeShardMerger,
    execute_tree_shard, expand_tree, plan_tree_shards, resume_tree_until, run_tree_until,
};

use super::{
    DiagramDomainAdapter, DiagramOracleContext, DiagramOracleError, DiagramOracleTreeExecution,
};
use crate::cp_repair::LabelRepairProblem;

const CHECKPOINT_KEY: [u8; 32] = [0x5a; 32];

/// Produces canonical timing-free tree bytes through one requested execution path.
pub fn diagram_oracle_tree_bytes(
    depth: FiniteTreeDepth,
    execution: DiagramOracleTreeExecution,
) -> Result<Vec<u8>, DiagramOracleError> {
    let hooks = super::NoopDiagramOracleAdapterHooks;
    let adapter =
        DiagramDomainAdapter::new(&hooks).map_err(|error| DiagramOracleError::sidecar(&error))?;
    let state = LabelRepairProblem::seeded(CpSolveBudget::unbounded());
    let context = DiagramOracleContext::root();
    match execution {
        DiagramOracleTreeExecution::Monolithic => {
            let report = expand_tree(&adapter, state, context, depth)
                .map_err(|error| DiagramOracleError::sidecar(&error))?;
            DeterministicTreeExpansionReport::from_authority(&report, depth)
                .and_then(|deterministic| deterministic.canonical_bytes())
                .map_err(|error| DiagramOracleError::sidecar(&error))
        }
        DiagramOracleTreeExecution::Resumed { work_limit } => {
            resumed_bytes(&adapter, &state, &context, depth, work_limit)
        }
        DiagramOracleTreeExecution::Sharded { prefix_depth } => {
            sharded_bytes(&adapter, &state, &context, depth, prefix_depth)
        }
    }
}

fn resumed_bytes(
    adapter: &DiagramDomainAdapter<'_>,
    state: &LabelRepairProblem,
    context: &DiagramOracleContext,
    depth: FiniteTreeDepth,
    work_limit: u64,
) -> Result<Vec<u8>, DiagramOracleError> {
    if work_limit == 0 {
        return Err(DiagramOracleError::sidecar(
            &"resumed tree work limit must be positive",
        ));
    }
    let run = run_identity(state, context, depth)?;
    let authority = checkpoint_authority()?;
    let mut disposition = run_tree_until(adapter, &run, &authority, state, context, work_limit);
    loop {
        match disposition {
            TreeRunDisposition::Complete(report) => {
                return report
                    .deterministic
                    .canonical_bytes()
                    .map_err(|error| DiagramOracleError::sidecar(&error));
            }
            TreeRunDisposition::Paused(checkpoint) => {
                let encoded = checkpoint
                    .encode()
                    .map_err(|error| DiagramOracleError::sidecar(&error))?;
                let decoded = TreeReplayCheckpoint::decode(&encoded, &authority)
                    .map_err(|error| DiagramOracleError::sidecar(&error))?;
                let next_work_limit = decoded.minimum_next_work().max(work_limit);
                disposition = resume_tree_until(
                    adapter,
                    &run,
                    &authority,
                    state,
                    context,
                    &decoded,
                    next_work_limit,
                );
            }
            TreeRunDisposition::Failed(error) => {
                return Err(DiagramOracleError::sidecar(&error));
            }
        }
    }
}

fn sharded_bytes(
    adapter: &DiagramDomainAdapter<'_>,
    state: &LabelRepairProblem,
    context: &DiagramOracleContext,
    depth: FiniteTreeDepth,
    prefix_depth: FiniteTreeDepth,
) -> Result<Vec<u8>, DiagramOracleError> {
    let run = run_identity(state, context, depth)?;
    let authority = checkpoint_authority()?;
    let plan = plan_tree_shards(adapter, &run, state, context, prefix_depth)
        .map_err(|error| DiagramOracleError::sidecar(&error))?;
    let mut merger = TreeShardMerger::new(plan.clone(), authority.clone())
        .map_err(|error| DiagramOracleError::sidecar(&error))?;
    for shard in plan.shards().iter().rev() {
        let output = execute_tree_shard(adapter, &run, &plan, &authority, state, context, shard)
            .map_err(|error| DiagramOracleError::sidecar(&error))?;
        let encoded = output
            .encode()
            .map_err(|error| DiagramOracleError::sidecar(&error))?;
        let decoded = constraint_solver_core::TreeShardOutput::decode(&encoded, &plan, &authority)
            .map_err(|error| DiagramOracleError::sidecar(&error))?;
        merger
            .merge(decoded)
            .map_err(|error| DiagramOracleError::sidecar(&error))?;
    }
    let report = merger
        .finish()
        .map_err(|error| DiagramOracleError::sidecar(&error))?;
    report
        .canonical_bytes()
        .map_err(|error| DiagramOracleError::sidecar(&error))
}

fn run_identity(
    state: &LabelRepairProblem,
    context: &DiagramOracleContext,
    depth: FiniteTreeDepth,
) -> Result<TreeRunIdentity, DiagramOracleError> {
    let root_identity = super::diagram_tree_node_identity(state, context, &TreePath::root())
        .map_err(|error| DiagramOracleError::sidecar(&error))?;
    TreeRunIdentity::new(
        root_identity,
        "run:diagram-domain-oracle/v1",
        depth,
        "work:one-complete-pumpkin-pool-per-node/v1",
    )
    .map_err(|error| DiagramOracleError::sidecar(&error))
}

fn checkpoint_authority() -> Result<CheckpointAuthority, DiagramOracleError> {
    CheckpointAuthority::new("key:diagram-domain-oracle/v1", CHECKPOINT_KEY)
        .map_err(|error| DiagramOracleError::sidecar(&error))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use constraint_solver_core::{
        TreeExpansionAdapter as _, TreeRunDisposition, plan_tree_shards, resume_tree_until,
        run_tree_until,
    };

    use super::super::DiagramOracleAdapterHooks;
    use super::*;

    struct NodeIdentityCallbackPoison(Cell<u64>);

    impl DiagramOracleAdapterHooks for NodeIdentityCallbackPoison {
        fn adapter_constructed(&self) -> Result<(), String> {
            Ok(())
        }

        fn adapter_callback(&self) -> Result<(), String> {
            self.0.set(self.0.get() + 1);
            Err("node-identity callback poison".to_owned())
        }
    }

    #[test]
    fn node_identity_is_an_accounted_fail_closed_adapter_callback() {
        let hooks = NodeIdentityCallbackPoison(Cell::new(0));
        let adapter = DiagramDomainAdapter::new(&hooks).expect("adapter construction");
        let state = LabelRepairProblem::seeded(CpSolveBudget::unbounded());
        let context = DiagramOracleContext::root();

        let error = adapter
            .node_identity(&state, &context, &TreePath::root())
            .expect_err("node identity callback poison must fail");

        assert_eq!(error, "node-identity callback poison");
        assert_eq!(hooks.0.get(), 1);
    }

    #[test]
    fn complete_context_mutations_change_identity_and_fail_run_resume_and_shard() {
        let hooks = super::super::NoopDiagramOracleAdapterHooks;
        let adapter = DiagramDomainAdapter::new(&hooks).expect("adapter construction");
        let state = LabelRepairProblem::seeded(CpSolveBudget::unbounded());
        let context = DiagramOracleContext::root();
        let depth = FiniteTreeDepth::new(1);
        let run = run_identity(&state, &context, depth).expect("run identity");
        let authority = checkpoint_authority().expect("checkpoint authority");

        let mut altered_lineage = context.clone();
        altered_lineage.lineage.push("foreign-lineage".to_owned());
        assert!(matches!(
            run_tree_until(
                &adapter,
                &run,
                &authority,
                &state,
                &altered_lineage,
                u64::MAX,
            ),
            TreeRunDisposition::Failed(_)
        ));

        let checkpoint = match run_tree_until(&adapter, &run, &authority, &state, &context, 1) {
            TreeRunDisposition::Paused(checkpoint) => checkpoint,
            disposition @ (TreeRunDisposition::Complete(_) | TreeRunDisposition::Failed(_)) => {
                panic!("expected resumable checkpoint, got {disposition:?}")
            }
        };
        let mut altered_archive = context.clone();
        altered_archive.archive.push(vec![99]);
        assert!(matches!(
            resume_tree_until(
                &adapter,
                &run,
                &authority,
                &state,
                &altered_archive,
                &checkpoint,
                checkpoint.minimum_next_work(),
            ),
            TreeRunDisposition::Failed(_)
        ));

        let mut altered_reports = context;
        altered_reports.reports.push(b"foreign-report".to_vec());
        plan_tree_shards(
            &adapter,
            &run,
            &state,
            &altered_reports,
            FiniteTreeDepth::new(0),
        )
        .expect_err("altered report context must fail shard planning");
    }
}

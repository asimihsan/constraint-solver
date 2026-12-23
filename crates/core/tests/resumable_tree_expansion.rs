// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exact parity fixtures for authenticated replay and canonical tree shards.
#![expect(
    clippy::assertions_on_result_states,
    clippy::expect_used,
    clippy::panic,
    reason = "fixtures"
)]

use std::cell::Cell;
use std::rc::Rc;

use constraint_solver_core::{
    CertifiedActionDomain, CheckpointAuthority, CompletionOracle, DeterministicTreeExpansionReport,
    DomainClassification, DomainDimensionManifest, DomainScope,
    EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION, ExhaustivenessManifest, FiniteEnumeratedDimension,
    FiniteOccurrenceDecision, FiniteTreeDepth, LnsOperatorId, OperatorExhaustivenessManifest,
    OperatorRegistry, OracleValidationContext, TreeDomainRun, TreeExpansionAdapter,
    TreeNodeIdentity, TreePath, TreeProofCursor, TreeReplayCheckpoint, TreeRunDisposition,
    TreeRunIdentity, TreeShardError, TreeShardMerger, enumerate_finite, execute_tree_shard,
    expand_tree, plan_tree_shards, resume_tree_until, run_tree_until,
};

#[path = "resumable_tree_expansion/continuation.rs"]
mod continuation;

fn manifest() -> ExhaustivenessManifest {
    ExhaustivenessManifest {
        schema_version: EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
        schema_identity: "tree-schema/v1".to_owned(),
        operator_registry_identity: "tree-registry/v1".to_owned(),
        model_state_identity: "immutable-root/v1".to_owned(),
        configuration_identity: "tree-config/v1".to_owned(),
        work_policy_identity: "two-proof-steps-per-node/v1".to_owned(),
        generator_identity: "binary-tree/v1".to_owned(),
        ordering_identity: "zero-then-one/v1".to_owned(),
        deduplication_identity: "path/v1".to_owned(),
        proof_checker_identity: "tree-checker/v1".to_owned(),
        sampling_policy_identity: "none/v1".to_owned(),
        registry: OperatorRegistry {
            operator_ids: vec![LnsOperatorId::from("branch")],
        },
        operators: vec![OperatorExhaustivenessManifest {
            operator_id: LnsOperatorId::from("branch"),
            dimensions: vec![DomainDimensionManifest {
                dimension_id: "bit".to_owned(),
                classification: DomainClassification::FiniteEnumerated(FiniteEnumeratedDimension {
                    cardinality: 2,
                    value_source_identity: "bits/v1".to_owned(),
                }),
            }],
        }],
    }
}

fn scope() -> DomainScope {
    DomainScope::new("branch", "bit").expect("valid scope")
}

#[derive(Clone)]
struct BinaryTree {
    manifest: ExhaustivenessManifest,
    bounded_calls: Rc<Cell<u64>>,
    finalization_overreport: Rc<Cell<Option<OverreportKind>>>,
}

#[derive(Clone, Copy)]
enum OverreportKind {
    Complete,
    Paused,
}

impl BinaryTree {
    fn context(&self, state: &[u8]) -> OracleValidationContext {
        OracleValidationContext::new(
            &self.manifest,
            format!("path/{state:?}"),
            "seed:17/stream:tree/cursor:0",
        )
        .expect("valid context")
    }

    fn domain(&self, state: &[u8]) -> CertifiedActionDomain<u8> {
        let context = self.context(state);
        let oracle = CompletionOracle::new();
        let constituent = oracle
            .certify_finite(
                &context,
                enumerate_finite(scope(), 2, [0_u8, 1], |bit| {
                    Ok(FiniteOccurrenceDecision::Candidate {
                        fingerprint: vec![*bit],
                    })
                })
                .expect("complete finite domain"),
            )
            .expect("constituent");
        CertifiedActionDomain {
            actions: vec![0, 1],
            certificate: oracle
                .certify_aggregate(&context, vec![constituent])
                .expect("aggregate"),
        }
    }
}

impl TreeExpansionAdapter for BinaryTree {
    type State = Vec<u8>;
    type Action = u8;
    type Context = ();

    fn clone_state(&self, state: &Self::State) -> Result<Self::State, String> {
        Ok(state.clone())
    }

    fn clone_context(&self, _context: &Self::Context) -> Result<Self::Context, String> {
        Ok(())
    }

    fn node_identity(
        &self,
        state: &Self::State,
        _context: &Self::Context,
        path: &TreePath,
    ) -> Result<TreeNodeIdentity, String> {
        Ok(TreeNodeIdentity {
            state_identity: if state.is_empty() {
                "immutable-root/v1".to_owned()
            } else {
                format!("immutable-root/v1/state:{state:?}")
            },
            budget_identity: "unbounded-offline/v1".to_owned(),
            history_identity: "empty-history/v1".to_owned(),
            rng_identity: "seed:17/stream:tree/cursor:0".to_owned(),
            proof_session_identity: "binary-proof/v1".to_owned(),
            manifest_identity: self
                .manifest
                .identity_digest()
                .map_err(|error| error.to_string())?,
            path: path.clone(),
        })
    }

    fn validation_context(
        &self,
        state: &Self::State,
        _context: &Self::Context,
        _path: &TreePath,
    ) -> Result<OracleValidationContext, String> {
        Ok(self.context(state))
    }

    fn actions(
        &self,
        state: &mut Self::State,
        _context: &mut Self::Context,
    ) -> Result<CertifiedActionDomain<Self::Action>, String> {
        Ok(self.domain(state))
    }

    fn actions_until(
        &self,
        state: &mut Self::State,
        _context: &mut Self::Context,
        cursor: Option<&TreeProofCursor>,
        work_limit: u64,
    ) -> Result<TreeDomainRun<Self::Action>, String> {
        self.bounded_calls.set(self.bounded_calls.get() + 1);
        if let Some(kind) = self.finalization_overreport.get() {
            let overreported = work_limit
                .checked_add(1)
                .ok_or_else(|| "cannot overreport unbounded work".to_owned())?;
            return match kind {
                OverreportKind::Complete => {
                    Ok(TreeDomainRun::complete(overreported, self.domain(state)))
                }
                OverreportKind::Paused => TreeDomainRun::paused(
                    overreported,
                    TreeProofCursor::new("binary-proof/v1", vec![0])
                        .map_err(|error| error.to_string())?,
                )
                .map_err(|error| error.to_string()),
            };
        }
        let prior = match cursor {
            None => 0_u64,
            Some(value)
                if value.proof_system_identity() == "binary-proof/v1"
                    && matches!(value.bytes(), [0 | 1]) =>
            {
                u64::from(value.bytes()[0])
            }
            Some(_) => return Err("foreign cursor".to_owned()),
        };
        let remaining = 2_u64 - prior;
        if work_limit < remaining {
            let completed = prior + work_limit;
            return TreeDomainRun::paused(
                work_limit,
                TreeProofCursor::new(
                    "binary-proof/v1",
                    vec![u8::try_from(completed).map_err(|error| error.to_string())?],
                )
                .map_err(|error| error.to_string())?,
            )
            .map_err(|error| error.to_string());
        }
        Ok(TreeDomainRun::complete(remaining, self.domain(state)))
    }

    fn apply(
        &self,
        state: &mut Self::State,
        _context: &mut Self::Context,
        action: &Self::Action,
    ) -> Result<(), String> {
        state.push(*action);
        Ok(())
    }
}

fn run_identity(
    value: &ExhaustivenessManifest,
    depth: FiniteTreeDepth,
    suffix: &str,
) -> TreeRunIdentity {
    TreeRunIdentity::new(
        TreeNodeIdentity {
            state_identity: "immutable-root/v1".to_owned(),
            budget_identity: "unbounded-offline/v1".to_owned(),
            history_identity: "empty-history/v1".to_owned(),
            rng_identity: "seed:17/stream:tree/cursor:0".to_owned(),
            proof_session_identity: "binary-proof/v1".to_owned(),
            manifest_identity: value.identity_digest().expect("manifest identity"),
            path: TreePath::root(),
        },
        format!("binary-tree/{suffix}"),
        depth,
        "proof-step/v1",
    )
    .expect("run identity")
}

fn complete(disposition: TreeRunDisposition) -> constraint_solver_core::DeterministicTreeRunReport {
    match disposition {
        TreeRunDisposition::Complete(report) => report,
        TreeRunDisposition::Paused(_) => panic!("expected complete tree"),
        TreeRunDisposition::Failed(error) => panic!("tree failed: {error}"),
    }
}

fn reach_finalization_checkpoint(
    adapter: &BinaryTree,
    run: &TreeRunIdentity,
    authority: &CheckpointAuthority,
) -> TreeReplayCheckpoint {
    let root = Vec::new();
    let mut disposition = run_tree_until(adapter, run, authority, &root, &(), 0);
    for _attempt in 0_u32..100_u32 {
        let checkpoint = match disposition {
            TreeRunDisposition::Paused(checkpoint) => *checkpoint,
            TreeRunDisposition::Complete(_) => panic!("expected a metered finalization boundary"),
            TreeRunDisposition::Failed(error) => panic!("tree failed before finalization: {error}"),
        };
        if checkpoint.frontier().is_empty() {
            return checkpoint;
        }
        let work_slice = checkpoint.minimum_next_work().max(1);
        disposition =
            resume_tree_until(adapter, run, authority, &root, &(), &checkpoint, work_slice);
    }
    panic!("tree did not reach finalization within the bounded test loop");
}

#[test]
fn finalization_rejects_adapter_work_overreporting() {
    for overreport in [OverreportKind::Complete, OverreportKind::Paused] {
        let adapter = BinaryTree {
            manifest: manifest(),
            bounded_calls: Rc::new(Cell::new(0)),
            finalization_overreport: Rc::new(Cell::new(None)),
        };
        let authority = CheckpointAuthority::new("tree-overreport-key/v1", [11; 32])
            .expect("checkpoint authority");
        let run = run_identity(
            &adapter.manifest,
            FiniteTreeDepth::new(2),
            "finalization-overreport",
        );
        let checkpoint = reach_finalization_checkpoint(&adapter, &run, &authority);
        adapter.finalization_overreport.set(Some(overreport));

        assert!(matches!(
            resume_tree_until(
                &adapter,
                &run,
                &authority,
                &Vec::new(),
                &(),
                &checkpoint,
                checkpoint.minimum_next_work(),
            ),
            TreeRunDisposition::Failed(_)
        ));
    }
}

#[test]
fn monolithic_every_pause_boundary_and_shards_are_byte_identical() {
    let authority = CheckpointAuthority::new("tree-test-key/v1", [9; 32]).expect("authority");
    for depth_value in [0_u32, 1, 2, 4] {
        let adapter = BinaryTree {
            manifest: manifest(),
            bounded_calls: Rc::new(Cell::new(0)),
            finalization_overreport: Rc::new(Cell::new(None)),
        };
        let depth = FiniteTreeDepth::new(depth_value);
        let run = run_identity(&adapter.manifest, depth, "parity");
        let root = Vec::new();
        let monolithic = expand_tree(&adapter, root.clone(), (), depth).expect("monolithic");
        let expected =
            DeterministicTreeExpansionReport::from_authority(&monolithic, depth).expect("project");

        let direct = complete(run_tree_until(
            &adapter,
            &run,
            &authority,
            &root,
            &(),
            u64::MAX,
        ));
        assert_eq!(
            direct.deterministic.canonical_bytes().expect("bytes"),
            expected.canonical_bytes().expect("bytes")
        );

        let initial = run_tree_until(&adapter, &run, &authority, &root, &(), 0);
        let mut checkpoint = match initial {
            TreeRunDisposition::Paused(checkpoint) => *checkpoint,
            other @ (TreeRunDisposition::Complete(_) | TreeRunDisposition::Failed(_)) => {
                panic!("zero work must pause, got {other:?}")
            }
        };
        assert_eq!(checkpoint.completed_work(), 0);
        assert!(checkpoint.current_proof_cursor().is_some());
        let encoded = checkpoint.encode().expect("checkpoint bytes");
        checkpoint =
            TreeReplayCheckpoint::decode(&encoded, &authority).expect("authenticated checkpoint");
        let mut pauses = 1_u64;
        let resumed = loop {
            let work_slice = checkpoint.minimum_next_work().max(1);
            match resume_tree_until(
                &adapter,
                &run,
                &authority,
                &root,
                &(),
                &checkpoint,
                work_slice,
            ) {
                TreeRunDisposition::Complete(report) => break report,
                TreeRunDisposition::Paused(next) => {
                    pauses += 1;
                    checkpoint = *next;
                    assert!(pauses < 100, "resume made no progress: {checkpoint:?}");
                }
                TreeRunDisposition::Failed(error) => panic!("resume failed: {error}"),
            }
        };
        assert!(pauses > 1);
        assert_eq!(
            resumed.deterministic.canonical_bytes().expect("bytes"),
            expected.canonical_bytes().expect("bytes")
        );

        let prefix_depth = FiniteTreeDepth::new(depth_value.min(2));
        let plan =
            plan_tree_shards(&adapter, &run, &root, &(), prefix_depth).expect("canonical plan");
        let mut outputs = plan
            .shards()
            .iter()
            .map(|shard| {
                execute_tree_shard(&adapter, &run, &plan, &authority, &root, &(), shard)
                    .expect("shard")
            })
            .collect::<Vec<_>>();
        outputs.reverse();
        let mut merger =
            TreeShardMerger::new(plan.clone(), authority.clone()).expect("valid merger");
        if !outputs.is_empty() {
            assert_eq!(merger.finish(), Err(TreeShardError::Missing));
        }
        for output in outputs {
            let bytes = output.encode().expect("shard bytes");
            let decoded =
                constraint_solver_core::TreeShardOutput::decode(&bytes, &plan, &authority)
                    .expect("authenticated shard");
            merger.merge(decoded.clone()).expect("merge");
            merger.merge(decoded).expect("idempotent duplicate");
        }
        assert_eq!(
            merger.finish().expect("complete shards").canonical_bytes(),
            expected.canonical_bytes()
        );
    }
}

#[test]
fn replay_and_shards_reject_corruption_staleness_and_omission() {
    let adapter = BinaryTree {
        manifest: manifest(),
        bounded_calls: Rc::new(Cell::new(0)),
        finalization_overreport: Rc::new(Cell::new(None)),
    };
    let authority = CheckpointAuthority::new("tree-test-key/v1", [7; 32]).expect("authority");
    let depth = FiniteTreeDepth::new(2);
    let run = run_identity(&adapter.manifest, depth, "current");
    let root = Vec::new();
    let checkpoint = match run_tree_until(&adapter, &run, &authority, &root, &(), 1) {
        TreeRunDisposition::Paused(checkpoint) => *checkpoint,
        other @ (TreeRunDisposition::Complete(_) | TreeRunDisposition::Failed(_)) => {
            panic!("expected in-node pause, got {other:?}")
        }
    };
    let mut corrupt = checkpoint.encode().expect("checkpoint bytes");
    let last = corrupt.len() - 1;
    corrupt[last] ^= 1;
    assert!(TreeReplayCheckpoint::decode(&corrupt, &authority).is_err());
    let stale_run = run_identity(&adapter.manifest, depth, "stale");
    assert!(matches!(
        resume_tree_until(&adapter, &stale_run, &authority, &root, &(), &checkpoint, 1),
        TreeRunDisposition::Failed(_)
    ));

    let plan =
        plan_tree_shards(&adapter, &run, &root, &(), FiniteTreeDepth::new(1)).expect("shard plan");
    let first = plan.shards().first().expect("shard");
    let output =
        execute_tree_shard(&adapter, &run, &plan, &authority, &root, &(), first).expect("output");
    let mut corrupt_output = output.encode().expect("output bytes");
    let output_last = corrupt_output.len() - 1;
    corrupt_output[output_last] ^= 1;
    assert!(
        constraint_solver_core::TreeShardOutput::decode(&corrupt_output, &plan, &authority)
            .is_err()
    );
    let stale_plan = plan_tree_shards(&adapter, &stale_run, &root, &(), FiniteTreeDepth::new(1))
        .expect("stale plan");
    let mut merger =
        TreeShardMerger::new(stale_plan, authority).expect("stale merger itself valid");
    assert!(merger.merge(output).is_err());
    assert_eq!(merger.finish(), Err(TreeShardError::Missing));
}

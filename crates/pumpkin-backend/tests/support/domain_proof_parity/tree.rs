// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Authenticated tree pause/resume and canonical shard fixture.

use constraint_solver_core::{
    CertifiedActionDomain, CheckpointAuthority, CompletionOracle, DomainScope,
    ExhaustivenessManifest, FiniteOccurrenceDecision, FiniteTreeDepth, OracleValidationContext,
    TreeDomainRun, TreeExpansionAdapter, TreeNodeIdentity, TreePath, TreeProofCursor,
    TreeReplayCheckpoint, TreeRunDisposition, TreeRunIdentity, TreeShardMerger, enumerate_finite,
    execute_tree_shard, plan_tree_shards, resume_tree_until, run_tree_until,
};

use super::manifest::{ROOT_STATE_IDENTITY, tree_manifest};

const SCHEMA: &str = "domain-parity/tree-schema/v1";
const REVISION: &str = ROOT_STATE_IDENTITY;
const CAPABILITY: &str = "domain-parity/two-proof-steps/v1";
const REQUEST: &str = "domain-parity/tree-request/v1";

#[derive(Clone)]
pub(crate) struct BinaryTree {
    manifest: ExhaustivenessManifest,
}

impl BinaryTree {
    pub(crate) fn current() -> Self {
        Self {
            manifest: tree_manifest(SCHEMA, REVISION, CAPABILITY),
        }
    }

    fn context(&self, state: &[u8]) -> OracleValidationContext {
        OracleValidationContext::new(
            &self.manifest,
            format!("domain-parity/path/{state:?}"),
            "seed:126/stream:tree/cursor:0",
        )
        .expect("tree context")
    }

    fn domain(&self, state: &[u8]) -> CertifiedActionDomain<u8> {
        let context = self.context(state);
        let oracle = CompletionOracle::new();
        let finite = oracle
            .certify_finite(
                &context,
                enumerate_finite(scope(), 2, [0_u8, 1], |bit| {
                    Ok(FiniteOccurrenceDecision::Candidate {
                        fingerprint: vec![*bit],
                    })
                })
                .expect("finite node domain"),
            )
            .expect("finite node certificate");
        CertifiedActionDomain {
            actions: vec![0, 1],
            certificate: oracle
                .certify_aggregate(&context, vec![finite])
                .expect("aggregate node certificate"),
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
                REVISION.to_owned()
            } else {
                format!("{REVISION}:state:{state:?}")
            },
            budget_identity: "domain-parity/unbounded-budget/v1".to_owned(),
            history_identity: "domain-parity/empty-history/v1".to_owned(),
            rng_identity: "seed:126/stream:tree/cursor:0".to_owned(),
            proof_session_identity: CAPABILITY.to_owned(),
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
        let completed = match cursor {
            None => 0_u64,
            Some(proof_cursor)
                if proof_cursor.proof_system_identity() == CAPABILITY
                    && matches!(proof_cursor.bytes(), [0 | 1]) =>
            {
                u64::from(proof_cursor.bytes()[0])
            }
            Some(_) => return Err("unsupported proof cursor".to_owned()),
        };
        let remaining = 2_u64 - completed;
        if work_limit < remaining {
            let next_completed = completed + work_limit;
            return TreeDomainRun::paused(
                work_limit,
                TreeProofCursor::new(
                    CAPABILITY,
                    vec![u8::try_from(next_completed).map_err(|error| error.to_string())?],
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

pub(crate) fn authority() -> CheckpointAuthority {
    CheckpointAuthority::new("domain-parity/key/v1", [126; 32]).expect("checkpoint authority")
}

pub(crate) fn wrong_authority() -> CheckpointAuthority {
    CheckpointAuthority::new("domain-parity/wrong-key/v1", [42; 32]).expect("wrong authority")
}

pub(crate) fn run(
    schema: &str,
    revision: &str,
    capability: &str,
    request: &str,
) -> TreeRunIdentity {
    let manifest = tree_manifest(schema, revision, capability);
    TreeRunIdentity::new(
        TreeNodeIdentity {
            state_identity: revision.to_owned(),
            budget_identity: "domain-parity/unbounded-budget/v1".to_owned(),
            history_identity: "domain-parity/empty-history/v1".to_owned(),
            rng_identity: "seed:126/stream:tree/cursor:0".to_owned(),
            proof_session_identity: capability.to_owned(),
            manifest_identity: manifest.identity_digest().expect("manifest identity"),
            path: TreePath::root(),
        },
        request,
        FiniteTreeDepth::new(2),
        capability,
    )
    .expect("tree run identity")
}

pub(crate) fn current_run() -> TreeRunIdentity {
    run(SCHEMA, REVISION, CAPABILITY, REQUEST)
}

pub(crate) fn native_checkpoint_bytes() -> Vec<u8> {
    let adapter = BinaryTree::current();
    let run = current_run();
    let TreeRunDisposition::Paused(checkpoint) =
        run_tree_until(&adapter, &run, &authority(), &Vec::new(), &(), 1)
    else {
        panic!("one proof step must pause");
    };
    checkpoint.encode().expect("checkpoint bytes")
}

pub(crate) fn resume_pinned_checkpoint(encoded: &[u8]) -> Vec<u8> {
    let adapter = BinaryTree::current();
    let run = current_run();
    let checkpoint =
        TreeReplayCheckpoint::decode(encoded, &authority()).expect("authenticated checkpoint");
    let TreeRunDisposition::Complete(report) = resume_tree_until(
        &adapter,
        &run,
        &authority(),
        &Vec::new(),
        &(),
        &checkpoint,
        u64::MAX,
    ) else {
        panic!("pinned checkpoint must resume");
    };
    report
        .deterministic
        .canonical_bytes()
        .expect("tree report bytes")
}

pub(crate) fn canonical_tree_bytes() -> Vec<u8> {
    let adapter = BinaryTree::current();
    let run = current_run();
    let TreeRunDisposition::Complete(direct) =
        run_tree_until(&adapter, &run, &authority(), &Vec::new(), &(), u64::MAX)
    else {
        panic!("direct tree must complete");
    };
    let expected = direct
        .deterministic
        .canonical_bytes()
        .expect("direct tree bytes");
    assert_eq!(
        resume_pinned_checkpoint(&native_checkpoint_bytes()),
        expected
    );
    let plan = plan_tree_shards(&adapter, &run, &Vec::new(), &(), FiniteTreeDepth::new(1))
        .expect("tree shard plan");
    let mut merger = TreeShardMerger::new(plan.clone(), authority()).expect("tree shard merger");
    for shard in plan.shards().iter().rev() {
        let output =
            execute_tree_shard(&adapter, &run, &plan, &authority(), &Vec::new(), &(), shard)
                .expect("tree shard");
        merger.merge(output.clone()).expect("tree shard merge");
        merger.merge(output).expect("idempotent duplicate");
    }
    assert_eq!(
        merger
            .finish()
            .expect("complete shard partition")
            .canonical_bytes()
            .expect("merged shard bytes"),
        expected
    );
    expected
}

fn scope() -> DomainScope {
    DomainScope::new("branch", "bit").expect("tree scope")
}

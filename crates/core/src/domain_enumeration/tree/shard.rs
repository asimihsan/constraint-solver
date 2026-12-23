// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Canonical prefix shard planning, execution, and fail-closed merging.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::execution::{digest_serialized, replay_error, replay_path, validate_root};
use super::{
    DeterministicTreeExpansionReport, DeterministicTreeNodeProjection, FiniteTreeDepth,
    TreeExpansionAdapter, TreeExpansionError, TreePath, expand_tree, validate_domain,
};
use crate::domain_enumeration::{CertificateDigest, CheckpointAuthority};

/// One canonical subtree root in a worker-count-independent partition.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct TreePrefixShard {
    root: TreePath,
    remaining_depth: FiniteTreeDepth,
}

impl TreePrefixShard {
    /// Returns the global root path of this subtree.
    #[must_use]
    pub const fn root(&self) -> &TreePath {
        &self.root
    }

    /// Returns depth remaining below the shard root.
    #[must_use]
    pub const fn remaining_depth(&self) -> FiniteTreeDepth {
        self.remaining_depth
    }
}

/// Checked canonical prefix partition derived from the immutable root.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CanonicalTreeShardPlan {
    run_digest: [u8; 32],
    root_digest: [u8; 32],
    requested_depth: FiniteTreeDepth,
    prefix_depth: FiniteTreeDepth,
    base_nodes: Vec<DeterministicTreeNodeProjection>,
    shards: Vec<TreePrefixShard>,
    plan_digest: [u8; 32],
}

impl CanonicalTreeShardPlan {
    /// Returns canonical shard specifications, independent of worker count.
    #[must_use]
    pub fn shards(&self) -> &[TreePrefixShard] {
        &self.shards
    }

    /// Returns a stable plan digest.
    #[must_use]
    pub const fn digest(&self) -> &[u8; 32] {
        &self.plan_digest
    }

    fn validate(&self) -> Result<(), TreeShardError> {
        let expected = plan_digest(
            self.run_digest,
            self.root_digest,
            self.requested_depth,
            self.prefix_depth,
            &self.base_nodes,
            &self.shards,
        )?;
        let roots = self
            .shards
            .iter()
            .map(|shard| &shard.root)
            .collect::<BTreeSet<_>>();
        if expected != self.plan_digest
            || roots.len() != self.shards.len()
            || self.shards.iter().any(|left| {
                self.shards.iter().any(|right| {
                    left != right
                        && (is_prefix(&left.root, &right.root)
                            || is_prefix(&right.root, &left.root))
                })
            })
        {
            return Err(TreeShardError::MalformedPlan);
        }
        Ok(())
    }
}

/// Authenticated portable output for one canonical prefix shard.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TreeShardOutput {
    plan_digest: [u8; 32],
    root_digest: [u8; 32],
    shard: TreePrefixShard,
    nodes: Vec<DeterministicTreeNodeProjection>,
    output_digest: CertificateDigest,
    key_identity: String,
    mac: [u8; 32],
}

#[derive(Deserialize)]
struct TreeShardOutputWire {
    plan_digest: [u8; 32],
    root_digest: [u8; 32],
    shard: TreePrefixShard,
    nodes: Vec<DeterministicTreeNodeProjection>,
    output_digest: CertificateDigest,
    key_identity: String,
    mac: [u8; 32],
}

impl TreeShardOutput {
    fn seal(
        plan: &CanonicalTreeShardPlan,
        authority: &CheckpointAuthority,
        shard: TreePrefixShard,
        nodes: Vec<DeterministicTreeNodeProjection>,
    ) -> Result<Self, TreeShardError> {
        let mut output = Self {
            plan_digest: plan.plan_digest,
            root_digest: plan.root_digest,
            shard,
            output_digest: output_digest(&nodes)?,
            nodes,
            key_identity: authority.key_identity().to_owned(),
            mac: [0; 32],
        };
        output.mac = output.expected_mac(authority)?;
        output.validate(plan, authority)?;
        Ok(output)
    }

    /// Returns authenticated portable bytes.
    pub fn encode(&self) -> Result<Vec<u8>, TreeShardError> {
        serde_json::to_vec(self).map_err(serialization_error)
    }

    /// Decodes and authenticates a portable shard without creating authority.
    pub fn decode(
        encoded: &[u8],
        plan: &CanonicalTreeShardPlan,
        authority: &CheckpointAuthority,
    ) -> Result<Self, TreeShardError> {
        let wire: TreeShardOutputWire =
            serde_json::from_slice(encoded).map_err(serialization_error)?;
        let output = Self {
            plan_digest: wire.plan_digest,
            root_digest: wire.root_digest,
            shard: wire.shard,
            nodes: wire.nodes,
            output_digest: wire.output_digest,
            key_identity: wire.key_identity,
            mac: wire.mac,
        };
        output.validate(plan, authority)?;
        Ok(output)
    }

    fn validate(
        &self,
        plan: &CanonicalTreeShardPlan,
        authority: &CheckpointAuthority,
    ) -> Result<(), TreeShardError> {
        plan.validate()?;
        if self.plan_digest != plan.plan_digest
            || self.root_digest != plan.root_digest
            || self.key_identity != authority.key_identity()
            || self.mac != self.expected_mac(authority)?
            || self.output_digest != output_digest(&self.nodes)?
            || self
                .nodes
                .first()
                .map(DeterministicTreeNodeProjection::path)
                != Some(&self.shard.root)
            || self
                .nodes
                .iter()
                .any(|node| !is_prefix(&self.shard.root, node.path()))
        {
            return Err(TreeShardError::Corrupt);
        }
        Ok(())
    }

    fn expected_mac(&self, authority: &CheckpointAuthority) -> Result<[u8; 32], TreeShardError> {
        authority
            .mac(
                b"constraint-solver/tree-prefix-shard/v1",
                &(
                    self.plan_digest,
                    self.root_digest,
                    &self.shard,
                    &self.nodes,
                    &self.output_digest,
                    self.key_identity.as_str(),
                ),
            )
            .map_err(|error| TreeShardError::Serialization {
                message: error.to_string(),
            })
    }
}

/// Canonical shard validation and merge failures.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum TreeShardError {
    /// Plan has overlapping, duplicate, or corrupted prefixes.
    #[error("tree shard plan is malformed")]
    MalformedPlan,
    /// Output belongs to a different run, plan, key, or prefix.
    #[error("tree shard output is stale or mixed")]
    StaleOrMixed,
    /// Output bytes, digest, or MAC are invalid.
    #[error("tree shard output is corrupt")]
    Corrupt,
    /// A duplicate root produced different output.
    #[error("tree shard duplicate conflicts with prior output")]
    ConflictingDuplicate,
    /// One or more required shards are missing.
    #[error("tree shard partition is incomplete")]
    Missing,
    /// Adapter expansion failed.
    #[error("tree shard expansion failed: {message}")]
    Expansion {
        /// Underlying fail-closed diagnostic.
        message: String,
    },
    /// Portable encoding failed.
    #[error("tree shard serialization failed: {message}")]
    Serialization {
        /// Encoding diagnostic.
        message: String,
    },
}

/// Plans canonical disjoint prefixes by expanding only through `prefix_depth`.
pub fn plan_tree_shards<A: TreeExpansionAdapter>(
    adapter: &A,
    run: &super::TreeRunIdentity,
    root: &A::State,
    root_context: &A::Context,
    prefix_depth: FiniteTreeDepth,
) -> Result<CanonicalTreeShardPlan, TreeShardError> {
    let root_digest = validate_root(adapter, run, root, root_context).map_err(expansion_error)?;
    let cutoff = prefix_depth.get().min(run.requested_depth().get());
    let canonical_prefix_depth = FiniteTreeDepth::new(cutoff);
    let prefix_authority = expand_tree(
        adapter,
        adapter.clone_state(root).map_err(expansion_message)?,
        adapter
            .clone_context(root_context)
            .map_err(expansion_message)?,
        canonical_prefix_depth,
    )
    .map_err(expansion_error)?;
    let prefix =
        DeterministicTreeExpansionReport::from_authority(&prefix_authority, canonical_prefix_depth)
            .map_err(expansion_error)?;
    let full_depth = run.requested_depth();
    let base_nodes = prefix
        .nodes()
        .iter()
        .filter(|node| node.path().depth() < usize::try_from(cutoff).unwrap_or(usize::MAX))
        .map(|node| {
            DeterministicTreeNodeProjection::checked(
                node.path().clone(),
                node.domain_evidence().clone(),
                full_depth,
            )
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(expansion_error)?;
    let shards = prefix
        .nodes()
        .iter()
        .filter(|node| node.path().depth() == usize::try_from(cutoff).unwrap_or(usize::MAX))
        .map(|node| TreePrefixShard {
            root: node.path().clone(),
            remaining_depth: FiniteTreeDepth::new(full_depth.get() - cutoff),
        })
        .collect::<Vec<_>>();
    let run_digest = run.digest().map_err(expansion_error)?;
    let plan_digest = plan_digest(
        run_digest,
        root_digest,
        full_depth,
        canonical_prefix_depth,
        &base_nodes,
        &shards,
    )?;
    let plan = CanonicalTreeShardPlan {
        run_digest,
        root_digest,
        requested_depth: full_depth,
        prefix_depth: canonical_prefix_depth,
        base_nodes,
        shards,
        plan_digest,
    };
    plan.validate()?;
    Ok(plan)
}

/// Executes one planned prefix from canonical root replay.
#[expect(
    clippy::too_many_arguments,
    reason = "explicit shard authority boundary"
)]
pub fn execute_tree_shard<A: TreeExpansionAdapter>(
    adapter: &A,
    run: &super::TreeRunIdentity,
    plan: &CanonicalTreeShardPlan,
    authority: &CheckpointAuthority,
    root: &A::State,
    root_context: &A::Context,
    shard: &TreePrefixShard,
) -> Result<TreeShardOutput, TreeShardError> {
    plan.validate()?;
    let actual_root_digest =
        validate_root(adapter, run, root, root_context).map_err(expansion_error)?;
    if plan.run_digest != run.digest().map_err(expansion_error)? || !plan.shards.contains(shard) {
        return Err(TreeShardError::StaleOrMixed);
    }
    if actual_root_digest != plan.root_digest {
        return Err(TreeShardError::StaleOrMixed);
    }
    let (state, context) =
        replay_path(adapter, root, root_context, &shard.root).map_err(expansion_error)?;
    let nodes = expand_projection_subtree(
        adapter,
        state,
        context,
        shard.root.clone(),
        shard.remaining_depth,
        plan.requested_depth,
    )
    .map_err(expansion_error)?;
    TreeShardOutput::seal(plan, authority, shard.clone(), nodes)
}

/// Fail-closed merger for out-of-order canonical shard results.
pub struct TreeShardMerger {
    plan: CanonicalTreeShardPlan,
    authority: CheckpointAuthority,
    outputs: BTreeMap<TreePath, TreeShardOutput>,
}

impl TreeShardMerger {
    /// Creates a merger after validating the exact plan.
    pub fn new(
        plan: CanonicalTreeShardPlan,
        authority: CheckpointAuthority,
    ) -> Result<Self, TreeShardError> {
        plan.validate()?;
        Ok(Self {
            plan,
            authority,
            outputs: BTreeMap::new(),
        })
    }

    /// Merges one output; identical duplicates are idempotent.
    pub fn merge(&mut self, output: TreeShardOutput) -> Result<(), TreeShardError> {
        output.validate(&self.plan, &self.authority)?;
        if !self.plan.shards.contains(&output.shard) {
            return Err(TreeShardError::StaleOrMixed);
        }
        match self.outputs.get(&output.shard.root) {
            Some(existing) if existing.output_digest == output.output_digest => Ok(()),
            Some(_) => Err(TreeShardError::ConflictingDuplicate),
            None => {
                self.outputs.insert(output.shard.root.clone(), output);
                Ok(())
            }
        }
    }

    /// Produces the complete timing-free report only when coverage is exact.
    pub fn finish(&self) -> Result<DeterministicTreeExpansionReport, TreeShardError> {
        if self.outputs.len() != self.plan.shards.len() {
            return Err(TreeShardError::Missing);
        }
        let mut nodes = self.plan.base_nodes.clone();
        for shard in &self.plan.shards {
            let output = self
                .outputs
                .get(&shard.root)
                .ok_or(TreeShardError::Missing)?;
            nodes.extend(output.nodes.clone());
        }
        nodes.sort_by(|left, right| left.path().cmp(right.path()));
        DeterministicTreeExpansionReport::checked(self.plan.requested_depth, nodes)
            .map_err(expansion_error)
    }
}

fn expand_projection_subtree<A: TreeExpansionAdapter>(
    adapter: &A,
    root: A::State,
    root_context: A::Context,
    root_path: TreePath,
    remaining_depth: FiniteTreeDepth,
    requested_depth: FiniteTreeDepth,
) -> Result<Vec<DeterministicTreeNodeProjection>, TreeExpansionError> {
    let mut nodes = Vec::new();
    let mut stack = vec![(root, root_context, root_path, remaining_depth.get())];
    while let Some((mut state, mut context, path, remaining)) = stack.pop() {
        let expected = adapter
            .validation_context(&state, &context, &path)
            .map_err(|message| TreeExpansionError::Domain {
                path: path.clone(),
                message,
            })?;
        let domain = adapter
            .actions(&mut state, &mut context)
            .map_err(|message| TreeExpansionError::Domain {
                path: path.clone(),
                message,
            })?;
        validate_domain(&domain, &expected, &path)?;
        let projection = DeterministicTreeNodeProjection::checked(
            path,
            domain.certificate.evidence().clone(),
            requested_depth,
        )?;
        let children = projection.required_children().to_vec();
        nodes.push(projection);
        if remaining == 0 || children.is_empty() {
            continue;
        }
        for (child_path, action) in children.iter().zip(&domain.actions).rev() {
            let mut child =
                adapter
                    .clone_state(&state)
                    .map_err(|message| TreeExpansionError::Isolation {
                        path: child_path.clone(),
                        message,
                    })?;
            let mut child_context = adapter.clone_context(&context).map_err(|message| {
                TreeExpansionError::Isolation {
                    path: child_path.clone(),
                    message,
                }
            })?;
            adapter
                .apply(&mut child, &mut child_context, action)
                .map_err(|message| TreeExpansionError::Application {
                    path: child_path.clone(),
                    message,
                })?;
            stack.push((child, child_context, child_path.clone(), remaining - 1));
        }
    }
    Ok(nodes)
}

fn plan_digest(
    run_digest: [u8; 32],
    root_digest: [u8; 32],
    depth: FiniteTreeDepth,
    prefix_depth: FiniteTreeDepth,
    base: &[DeterministicTreeNodeProjection],
    shards: &[TreePrefixShard],
) -> Result<[u8; 32], TreeShardError> {
    digest_serialized(
        b"constraint-solver/tree-shard-plan/v1",
        &(run_digest, root_digest, depth, prefix_depth, base, shards),
    )
    .map_err(expansion_error)
}

fn output_digest(
    nodes: &[DeterministicTreeNodeProjection],
) -> Result<CertificateDigest, TreeShardError> {
    digest_serialized(b"constraint-solver/tree-shard-output/v1", &nodes)
        .map(CertificateDigest::new)
        .map_err(expansion_error)
}

fn is_prefix(prefix: &TreePath, path: &TreePath) -> bool {
    path.ordinals().starts_with(prefix.ordinals())
}

fn expansion_error(error: TreeExpansionError) -> TreeShardError {
    TreeShardError::Expansion {
        message: error.to_string(),
    }
}

fn expansion_message(message: String) -> TreeShardError {
    expansion_error(replay_error(&message))
}

fn serialization_error(error: serde_json::Error) -> TreeShardError {
    TreeShardError::Serialization {
        message: error.to_string(),
    }
}

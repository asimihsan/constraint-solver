// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generic finite tree paths, node identities, and resumable checkpoints.

use blake3::Hasher;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::certificate::CompletionCertificate;
use super::manifest::CanonicalIdentityDigest;
use super::oracle::{OracleValidationContext, ValidatedCompletionCertificate};

mod checkpoint;
mod execution;
mod projection;
mod report;
mod shard;
pub use checkpoint::{CheckpointValidationError, EnumerationCheckpoint};
pub use execution::{
    DeterministicTreeRunReport, TreeDomainRun, TreeProofCursor, TreeReplayCheckpoint,
    TreeRunDisposition, TreeRunIdentity, resume_tree_until, run_tree_until,
};
pub use projection::{DeterministicTreeExpansionReport, DeterministicTreeNodeProjection};
pub use shard::{
    CanonicalTreeShardPlan, TreePrefixShard, TreeShardError, TreeShardMerger, TreeShardOutput,
    execute_tree_shard, plan_tree_shards,
};

/// A requested finite tree depth.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct FiniteTreeDepth(u32);

impl FiniteTreeDepth {
    /// Creates any representable finite depth, including zero.
    #[must_use]
    pub const fn new(depth: u32) -> Self {
        Self(depth)
    }

    /// Returns the requested depth.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Stable root-to-node path, represented by canonical child ordinals.
#[derive(Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct TreePath(Vec<u32>);

impl TreePath {
    /// Returns the root path.
    #[must_use]
    pub const fn root() -> Self {
        Self(Vec::new())
    }

    /// Returns a child path without mutating the parent.
    #[must_use]
    pub fn child(&self, ordinal: u32) -> Self {
        let mut path = self.0.clone();
        path.push(ordinal);
        Self(path)
    }

    /// Returns the path depth.
    #[must_use]
    pub const fn depth(&self) -> usize {
        self.0.len()
    }

    /// Returns canonical child ordinals.
    #[must_use]
    pub fn ordinals(&self) -> &[u32] {
        &self.0
    }
}

/// Complete identity inputs for one isolated tree node.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TreeNodeIdentity {
    /// Canonical state snapshot identity.
    pub state_identity: String,
    /// Remaining deterministic budget identity.
    pub budget_identity: String,
    /// Caller history/controller identity.
    pub history_identity: String,
    /// Complete deterministic RNG seed/stream/cursor identity.
    pub rng_identity: String,
    /// Mutable backend proof-session or certified replay identity.
    pub proof_session_identity: String,
    /// Validated manifest identity.
    pub manifest_identity: CanonicalIdentityDigest,
    /// Root-to-node tree path.
    pub path: TreePath,
}

/// Stable digest of a complete node identity.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct TreeNodeIdentityDigest(pub [u8; 32]);

impl TreeNodeIdentity {
    /// Validates required authority identities and computes a canonical digest.
    pub fn digest(&self) -> Result<TreeNodeIdentityDigest, TreeIdentityError> {
        for (field, value) in [
            ("state_identity", self.state_identity.as_str()),
            ("budget_identity", self.budget_identity.as_str()),
            ("history_identity", self.history_identity.as_str()),
            ("rng_identity", self.rng_identity.as_str()),
            (
                "proof_session_identity",
                self.proof_session_identity.as_str(),
            ),
        ] {
            if value.trim().is_empty() {
                return Err(TreeIdentityError::EmptyIdentity { field });
            }
        }
        let bytes = serde_json::to_vec(self).map_err(|error| TreeIdentityError::Serialization {
            message: error.to_string(),
        })?;
        let mut hasher = Hasher::new();
        hasher.update(b"constraint-solver/tree-node/v1");
        hasher.update(&bytes);
        Ok(TreeNodeIdentityDigest(*hasher.finalize().as_bytes()))
    }
}

/// Tree identity validation failures.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum TreeIdentityError {
    /// Required identity is empty.
    #[error("tree identity field `{field}` is empty")]
    EmptyIdentity {
        /// Identity field name.
        field: &'static str,
    },
    /// Canonical serialization failed.
    #[error("failed to serialize tree identity: {message}")]
    Serialization {
        /// Serialization diagnostic.
        message: String,
    },
}

/// Domain adapter seam for isolated finite counterfactual expansion.
pub trait TreeExpansionAdapter {
    /// State snapshot owned by the adapter.
    type State;
    /// Action or projected assignment owned by the adapter.
    type Action: Clone;
    /// Sibling-local controller, RNG, budget, and proof-session state.
    type Context;

    /// Produces an isolated state clone, including interior-mutable storage.
    fn clone_state(&self, state: &Self::State) -> Result<Self::State, String>;

    /// Produces isolated controller/RNG/budget/proof-session state.
    fn clone_context(&self, context: &Self::Context) -> Result<Self::Context, String>;

    /// Derives the complete canonical identity of the supplied node.
    ///
    /// This is the adapter's authority boundary: callers must not infer root
    /// identity from a manifest or a partial validation context.  Every
    /// mutable input that can affect a branch (budget, history, RNG, and proof
    /// session) belongs in the returned identity.
    fn node_identity(
        &self,
        state: &Self::State,
        context: &Self::Context,
        path: &TreePath,
    ) -> Result<TreeNodeIdentity, String>;

    /// Builds the exact authority context expected for this isolated node.
    fn validation_context(
        &self,
        state: &Self::State,
        context: &Self::Context,
        path: &TreePath,
    ) -> Result<OracleValidationContext, String>;

    /// Recomputes and certifies the applicable domain from this exact node.
    fn actions(
        &self,
        state: &mut Self::State,
        context: &mut Self::Context,
    ) -> Result<CertifiedActionDomain<Self::Action>, String>;

    /// Performs bounded work toward the exact node domain.
    ///
    /// The default treats [`Self::actions`] as one indivisible work item.
    /// Symbolic adapters may override this method to return an authenticated
    /// opaque proof cursor and continue checked enumeration on a later call.
    fn actions_until(
        &self,
        state: &mut Self::State,
        context: &mut Self::Context,
        cursor: Option<&TreeProofCursor>,
        work_limit: u64,
    ) -> Result<TreeDomainRun<Self::Action>, String> {
        TreeDomainRun::default_actions(self, state, context, cursor, work_limit)
    }

    /// Applies and authoritatively checks one action in an isolated child.
    fn apply(
        &self,
        state: &mut Self::State,
        context: &mut Self::Context,
        action: &Self::Action,
    ) -> Result<(), String>;
}

/// Certified finite action set returned by one node-domain recomputation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CertifiedActionDomain<A> {
    /// Actions in canonical child order.
    pub actions: Vec<A>,
    /// Opaque completion certificate for this exact node domain.
    pub certificate: ValidatedCompletionCertificate,
}

/// Compositional certificate for one realized tree node.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TreeNodeCertificate {
    /// Canonical root-to-node path.
    path: TreePath,
    /// Exact node-domain certificate, including at the requested depth.
    domain_certificate: ValidatedCompletionCertificate,
    /// Every required child edge in canonical order.
    required_children: Vec<TreePath>,
    /// Node is at the requested depth boundary.
    depth_boundary: bool,
    /// Domain proved that this non-boundary node has no legal action.
    terminal: bool,
}

/// Aggregate evidence from a successfully expanded finite tree.
///
/// Reports are produced only by [`expand_tree`]; their fields are deliberately
/// opaque and the type does not implement `Deserialize`.
///
/// ```compile_fail
/// use constraint_solver_core::TreeExpansionReport;
///
/// let _ = TreeExpansionReport {
///     node_count: 0,
///     terminal_node_count: 0,
///     edge_count: 0,
///     nodes: Vec::new(),
/// };
/// ```
///
/// ```compile_fail
/// use constraint_solver_core::TreeExpansionReport;
///
/// let _: TreeExpansionReport = serde_json::from_str("{}").unwrap();
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TreeExpansionReport {
    /// Number of realized nodes, including the root.
    node_count: u64,
    /// Nodes with no legal action.
    terminal_node_count: u64,
    /// Number of expanded action edges.
    edge_count: u64,
    /// Compositional node certificates in stable depth-first order.
    nodes: Vec<TreeNodeCertificate>,
}

pub(in crate::domain_enumeration::tree) fn report_from_nodes(
    nodes: Vec<TreeNodeCertificate>,
    depth: FiniteTreeDepth,
) -> Result<TreeExpansionReport, TreeExpansionError> {
    let node_count =
        u64::try_from(nodes.len()).map_err(|_error| TreeExpansionError::ArithmeticOverflow)?;
    let terminal_node_count = u64::try_from(nodes.iter().filter(|node| node.terminal).count())
        .map_err(|_error| TreeExpansionError::ArithmeticOverflow)?;
    let edge_count = nodes.iter().try_fold(0_u64, |count, node| {
        count
            .checked_add(
                u64::try_from(node.required_children.len())
                    .map_err(|_error| TreeExpansionError::ArithmeticOverflow)?,
            )
            .ok_or(TreeExpansionError::ArithmeticOverflow)
    })?;
    let report = TreeExpansionReport {
        node_count,
        terminal_node_count,
        edge_count,
        nodes,
    };
    report.validate(depth)?;
    Ok(report)
}

/// Failures that prevent a tree from becoming a completion certificate.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum TreeExpansionError {
    /// Domain construction failed for a node.
    #[error("domain construction failed at {path:?}: {message}")]
    Domain {
        /// Node path where domain construction failed.
        path: TreePath,
        /// Adapter diagnostic.
        message: String,
    },
    /// Applying a branch failed.
    #[error("branch application failed at {path:?}: {message}")]
    Application {
        /// Child path where application failed.
        path: TreePath,
        /// Adapter diagnostic.
        message: String,
    },
    /// State/context isolation failed.
    #[error("sibling isolation failed at {path:?}: {message}")]
    Isolation {
        /// Child path whose clone failed.
        path: TreePath,
        /// Adapter diagnostic.
        message: String,
    },
    /// Node paths, depth boundaries, or required children are inconsistent.
    #[error("tree completion certificates are not compositionally closed")]
    InvalidComposition,
    /// Work accounting overflowed.
    #[error("tree expansion accounting overflowed")]
    ArithmeticOverflow,
    /// Portable tree evidence or authenticated replay state was invalid.
    #[error("tree replay evidence is invalid: {message}")]
    ReplayEvidence {
        /// Fail-closed validation or encoding diagnostic.
        message: String,
    },
}

/// Expands every finite branch through the requested depth.
///
/// ```ignore
/// let report = expand_tree(&adapter, root_state, root_context, FiniteTreeDepth::new(2))?;
/// report.validate(FiniteTreeDepth::new(2))?;
/// ```
pub fn expand_tree<A: TreeExpansionAdapter>(
    adapter: &A,
    root: A::State,
    root_context: A::Context,
    depth: FiniteTreeDepth,
) -> Result<TreeExpansionReport, TreeExpansionError> {
    let mut report = TreeExpansionReport {
        node_count: 0,
        terminal_node_count: 0,
        edge_count: 0,
        nodes: Vec::new(),
    };
    let mut stack = vec![(root, root_context, TreePath::root(), depth.get())];
    while let Some((mut state, mut context, path, remaining_depth)) = stack.pop() {
        report.node_count = report
            .node_count
            .checked_add(1)
            .ok_or(TreeExpansionError::ArithmeticOverflow)?;
        let expected_context = adapter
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
        validate_domain(&domain, &expected_context, &path)?;
        let at_boundary = remaining_depth == 0;
        let terminal = !at_boundary && domain.actions.is_empty();
        let required_children = required_children(&path, domain.actions.len(), at_boundary)?;
        report.nodes.push(TreeNodeCertificate {
            path,
            domain_certificate: domain.certificate,
            required_children: required_children.clone(),
            depth_boundary: at_boundary,
            terminal,
        });
        if terminal {
            report.terminal_node_count = report
                .terminal_node_count
                .checked_add(1)
                .ok_or(TreeExpansionError::ArithmeticOverflow)?;
        }
        if at_boundary || terminal {
            continue;
        }
        let child_depth = remaining_depth
            .checked_sub(1)
            .ok_or(TreeExpansionError::ArithmeticOverflow)?;
        for (child_path, action) in required_children.iter().zip(&domain.actions).rev() {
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
            report.edge_count = report
                .edge_count
                .checked_add(1)
                .ok_or(TreeExpansionError::ArithmeticOverflow)?;
            stack.push((child, child_context, child_path.clone(), child_depth));
        }
    }
    report.validate(depth)?;
    Ok(report)
}

fn validate_domain<A>(
    domain: &CertifiedActionDomain<A>,
    expected_context: &OracleValidationContext,
    path: &TreePath,
) -> Result<(), TreeExpansionError> {
    let CompletionCertificate::Aggregate(aggregate) = domain.certificate.evidence() else {
        return Err(TreeExpansionError::InvalidComposition);
    };
    let operator_coverage =
        aggregate
            .constituents
            .iter()
            .fold(Vec::<String>::new(), |mut operators, constituent| {
                if operators
                    .last()
                    .is_none_or(|last| last != constituent.scope.operator_id())
                {
                    operators.push(constituent.scope.operator_id().to_owned());
                }
                operators
            });
    if operator_coverage != expected_context.operator_registry() {
        return Err(TreeExpansionError::InvalidComposition);
    }
    domain
        .certificate
        .validate_context(expected_context)
        .map_err(|error| TreeExpansionError::Domain {
            path: path.clone(),
            message: error.to_string(),
        })?;
    let action_count = u64::try_from(domain.actions.len())
        .map_err(|_error| TreeExpansionError::ArithmeticOverflow)?;
    if domain.certificate.evidence().action_cardinality() != Some(action_count) {
        return Err(TreeExpansionError::InvalidComposition);
    }
    Ok(())
}

fn required_children(
    path: &TreePath,
    action_count: usize,
    at_boundary: bool,
) -> Result<Vec<TreePath>, TreeExpansionError> {
    if at_boundary || action_count == 0 {
        return Ok(Vec::new());
    }
    (0..action_count)
        .map(|ordinal_index| {
            u32::try_from(ordinal_index)
                .map(|ordinal| path.child(ordinal))
                .map_err(|_error| TreeExpansionError::ArithmeticOverflow)
        })
        .collect()
}

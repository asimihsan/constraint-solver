// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};

use crate::{
    DestroyOperatorKind, LnsOperatorAction, LnsOperatorId, ObjectiveComponentDefinition,
    ObjectiveComponentId, RepairOperatorId,
};

/// A typed operator identity that cannot be confused with another ownership dimension.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectiveOwnerKey {
    /// Exact selectable action identity.
    CanonicalAction(LnsOperatorId),
    /// Destroy or neighborhood family identity.
    DestroyFamily(DestroyOperatorKind),
    /// Solver-neutral repair-operator identity.
    RepairOperator(RepairOperatorId),
}

impl ObjectiveOwnerKey {
    pub(crate) fn is_empty(&self) -> bool {
        match self {
            Self::CanonicalAction(id) => id.as_str().is_empty(),
            Self::DestroyFamily(kind) => kind.family_id().as_str().is_empty(),
            Self::RepairOperator(id) => id.as_str().is_empty(),
        }
    }
}

/// Canonical declaration that an operator identity owns one component's movement.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ObjectiveOwnershipDeclaration {
    /// Typed operator identity that owns the movement.
    pub owner: ObjectiveOwnerKey,
    /// Component whose movement is owned.
    pub component_id: ObjectiveComponentId,
}

/// Per-contract index from component ordinal to that component's declared
/// owners.
///
/// A validated snapshot's observation ledger is exactly the contract's
/// component catalog in canonical order, so an observation's position is its
/// component's ordinal here. Building this once per contract lets per-candidate
/// delta attribution intersect against the action's owner keys without
/// rebuilding an ownership map on every call.
#[expect(
    clippy::redundant_pub_crate,
    reason = "attribution internals stay crate-private behind the public glob re-export"
)]
#[derive(Clone, Debug)]
pub(crate) struct ObjectiveOwnerIndex {
    owners_by_component_ordinal: Vec<Vec<ObjectiveOwnerKey>>,
    owned_component_count: usize,
}

impl ObjectiveOwnerIndex {
    /// Indexes ownership declarations against a strictly ID-sorted component
    /// catalog.
    ///
    /// Contract validation rejects declarations naming unknown components and
    /// non-canonical catalogs before this runs, so every declaration resolves
    /// to exactly one ordinal. Owners keep declaration order per component.
    pub(crate) fn new(
        components: &[ObjectiveComponentDefinition],
        ownership: &[ObjectiveOwnershipDeclaration],
    ) -> Self {
        let mut owners_by_component_ordinal = vec![Vec::new(); components.len()];
        for declaration in ownership {
            let Ok(ordinal) = components.binary_search_by(|definition| {
                definition.identity.id.cmp(&declaration.component_id)
            }) else {
                continue;
            };
            owners_by_component_ordinal[ordinal].push(declaration.owner.clone());
        }
        let owned_component_count = owners_by_component_ordinal
            .iter()
            .filter(|owners| !owners.is_empty())
            .count();
        Self {
            owners_by_component_ordinal,
            owned_component_count,
        }
    }

    /// Returns declared owners per component ordinal, parallel to the catalog.
    pub(crate) fn owners_by_component_ordinal(&self) -> &[Vec<ObjectiveOwnerKey>] {
        &self.owners_by_component_ordinal
    }

    /// Returns how many components have at least one declared owner.
    pub(crate) const fn owned_component_count(&self) -> usize {
        self.owned_component_count
    }
}

/// Projects the exact three ownership identities retained by an action.
pub fn objective_owner_keys(action: &LnsOperatorAction) -> Vec<ObjectiveOwnerKey> {
    let mut keys = vec![
        ObjectiveOwnerKey::CanonicalAction(action.operator_id.clone()),
        ObjectiveOwnerKey::DestroyFamily(action.destroy.clone()),
        ObjectiveOwnerKey::RepairOperator(action.repair_operator_id.clone()),
    ];
    keys.sort();
    keys.dedup();
    keys
}

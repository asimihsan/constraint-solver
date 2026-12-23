// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Backend-neutral repair-failure explanations.

use serde::{Deserialize, Serialize};

use crate::{EntityId, SourceLabel, ViolationKey};

/// Origin of a repair-failure explanation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum FailureExplanationSource {
    /// A backend projected an unsatisfiable core into public solver IDs.
    BackendUnsatCore,
    /// Domain validation or domain repair logic found an incompatible scope.
    DomainConflict,
    /// Constraint propagation failed before a complete repair assignment existed.
    PropagationFailure,
    /// An independent checker rejected the repaired state.
    CheckerFailure,
    /// The failure source is not known yet.
    Unknown,
}

/// Whether the reported conflict core covers all causes known to the source.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum CoreCompleteness {
    /// The source claims the core covers the complete known cause.
    Complete,
    /// The source claims the core is only a partial explanation.
    Partial,
    /// The source does not know whether the core is complete.
    Unknown,
}

/// Whether the reported conflict core has been minimized.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum CoreMinimality {
    /// The source claims removing any item would stop explaining the failure.
    Minimal,
    /// The source claims the core may include redundant items.
    NonMinimal,
    /// The source does not know whether the core is minimal.
    Unknown,
}

/// Entity named by a failure core.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct CoreEntity {
    /// Public domain entity ID.
    pub entity: EntityId,
}

impl CoreEntity {
    /// Creates a core entity reference.
    #[must_use]
    pub fn new(entity: impl Into<EntityId>) -> Self {
        Self {
            entity: entity.into(),
        }
    }
}

/// Constraint or violation named by a failure core.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct CoreConstraint {
    /// Public violation or constraint key.
    pub constraint: ViolationKey,
}

impl CoreConstraint {
    /// Creates a core constraint reference.
    #[must_use]
    pub fn new(constraint: impl Into<ViolationKey>) -> Self {
        Self {
            constraint: constraint.into(),
        }
    }
}

/// Source stream named by a failure core.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct CoreSourceLabel {
    /// Public source label.
    pub label: SourceLabel,
}

impl CoreSourceLabel {
    /// Creates a core source-label reference.
    #[must_use]
    pub fn new(label: impl Into<SourceLabel>) -> Self {
        Self {
            label: label.into(),
        }
    }
}

/// Backend-neutral conflict core over public solver IDs.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ConflictCore {
    /// Entities involved in the failure explanation.
    pub entities: Vec<CoreEntity>,
    /// Constraints or violations involved in the explanation.
    pub constraints: Vec<CoreConstraint>,
    /// Source streams involved in the explanation.
    pub source_labels: Vec<CoreSourceLabel>,
    /// Completeness claim made by the explanation source.
    pub completeness: CoreCompleteness,
    /// Minimality claim made by the explanation source.
    pub minimality: CoreMinimality,
}

impl ConflictCore {
    /// Creates an empty core with explicit completeness and minimality claims.
    #[must_use]
    pub const fn new(completeness: CoreCompleteness, minimality: CoreMinimality) -> Self {
        Self {
            entities: Vec::new(),
            constraints: Vec::new(),
            source_labels: Vec::new(),
            completeness,
            minimality,
        }
    }

    /// Creates an empty core with unknown completeness and minimality.
    #[must_use]
    pub const fn unknown() -> Self {
        Self::new(CoreCompleteness::Unknown, CoreMinimality::Unknown)
    }

    /// Adds one entity to the core.
    #[must_use]
    pub fn with_entity(self, entity: impl Into<EntityId>) -> Self {
        self.with_entities([entity.into()])
    }

    /// Adds entities to the core.
    #[must_use]
    pub fn with_entities<I>(mut self, entities: I) -> Self
    where
        I: IntoIterator<Item = EntityId>,
    {
        self.entities
            .extend(entities.into_iter().map(CoreEntity::new));
        sort_dedup(&mut self.entities);
        self
    }

    /// Adds one constraint or violation key to the core.
    #[must_use]
    pub fn with_constraint(self, constraint: impl Into<ViolationKey>) -> Self {
        self.with_constraints([constraint.into()])
    }

    /// Adds constraints or violation keys to the core.
    #[must_use]
    pub fn with_constraints<I>(mut self, constraints: I) -> Self
    where
        I: IntoIterator<Item = ViolationKey>,
    {
        self.constraints
            .extend(constraints.into_iter().map(CoreConstraint::new));
        sort_dedup(&mut self.constraints);
        self
    }

    /// Adds one source label to the core.
    #[must_use]
    pub fn with_source_label(self, label: impl Into<SourceLabel>) -> Self {
        self.with_source_labels([label.into()])
    }

    /// Adds source labels to the core.
    #[must_use]
    pub fn with_source_labels<I>(mut self, labels: I) -> Self
    where
        I: IntoIterator<Item = SourceLabel>,
    {
        self.source_labels
            .extend(labels.into_iter().map(CoreSourceLabel::new));
        sort_dedup(&mut self.source_labels);
        self
    }

    /// Returns true when the core names no public IDs.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.entities.is_empty() && self.constraints.is_empty() && self.source_labels.is_empty()
    }

    /// Counts public facts that a selector can use for later scope expansion.
    #[must_use]
    pub const fn selector_signal_count(&self) -> usize {
        self.entities
            .len()
            .saturating_add(self.constraints.len())
            .saturating_add(self.source_labels.len())
    }
}

/// Strength of a selector-facing unfreeze hint.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum UnfreezeHintStrength {
    /// The selector should include the entities to keep the repair coherent.
    Required,
    /// The selector may include the entities to improve repair chances.
    Suggested,
}

/// Hint that a later neighborhood should unfreeze additional entities.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct ForcedUnfreezeHint {
    /// Source that produced the hint.
    pub source: FailureExplanationSource,
    /// Strength of the hint.
    pub strength: UnfreezeHintStrength,
    /// Entities a selector should consider freeing.
    pub entities: Vec<EntityId>,
    /// Constraints or violations motivating the hint.
    pub constraints: Vec<CoreConstraint>,
    /// Source streams motivating the hint.
    pub source_labels: Vec<CoreSourceLabel>,
}

impl ForcedUnfreezeHint {
    /// Creates a required unfreeze hint.
    #[must_use]
    pub fn required(source: FailureExplanationSource, entities: Vec<EntityId>) -> Self {
        Self::new(source, UnfreezeHintStrength::Required, entities)
    }

    /// Creates a suggested unfreeze hint.
    #[must_use]
    pub fn suggested(source: FailureExplanationSource, entities: Vec<EntityId>) -> Self {
        Self::new(source, UnfreezeHintStrength::Suggested, entities)
    }

    /// Creates an unfreeze hint with explicit strength.
    #[must_use]
    pub fn new(
        source: FailureExplanationSource,
        strength: UnfreezeHintStrength,
        mut entities: Vec<EntityId>,
    ) -> Self {
        entities.sort();
        entities.dedup();
        Self {
            source,
            strength,
            entities,
            constraints: Vec::new(),
            source_labels: Vec::new(),
        }
    }

    /// Adds one constraint or violation key that motivated this hint.
    #[must_use]
    pub fn with_constraint(self, constraint: impl Into<ViolationKey>) -> Self {
        self.with_constraints([constraint.into()])
    }

    /// Adds constraints or violation keys that motivated this hint.
    #[must_use]
    pub fn with_constraints<I>(mut self, constraints: I) -> Self
    where
        I: IntoIterator<Item = ViolationKey>,
    {
        self.constraints
            .extend(constraints.into_iter().map(CoreConstraint::new));
        sort_dedup(&mut self.constraints);
        self
    }

    /// Adds one source label that motivated this hint.
    #[must_use]
    pub fn with_source_label(self, label: impl Into<SourceLabel>) -> Self {
        self.with_source_labels([label.into()])
    }

    /// Adds source labels that motivated this hint.
    #[must_use]
    pub fn with_source_labels<I>(mut self, labels: I) -> Self
    where
        I: IntoIterator<Item = SourceLabel>,
    {
        self.source_labels
            .extend(labels.into_iter().map(CoreSourceLabel::new));
        sort_dedup(&mut self.source_labels);
        self
    }
}

/// Backend-neutral explanation for a failed repair attempt.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FailureExplanation {
    /// Source that produced the explanation.
    pub source: FailureExplanationSource,
    /// Conflict core projected into public solver IDs.
    pub core: ConflictCore,
    /// Selector-facing hints for future neighborhoods.
    pub forced_unfreeze_hints: Vec<ForcedUnfreezeHint>,
}

impl FailureExplanation {
    /// Creates an explanation with an unknown empty core.
    #[must_use]
    pub const fn new(source: FailureExplanationSource) -> Self {
        Self {
            source,
            core: ConflictCore::unknown(),
            forced_unfreeze_hints: Vec::new(),
        }
    }

    /// Builds a coarse explanation from existing infeasible-core keys.
    #[must_use]
    pub fn from_infeasible_core(core: Vec<ViolationKey>) -> Option<Self> {
        if core.is_empty() {
            return None;
        }
        let conflict_core = ConflictCore::new(CoreCompleteness::Partial, CoreMinimality::Unknown)
            .with_constraints(core);
        Some(Self::new(FailureExplanationSource::BackendUnsatCore).with_core(conflict_core))
    }

    /// Builds a bounded coarse explanation from existing infeasible-core keys.
    #[must_use]
    pub fn from_limited_infeasible_core(core: &[ViolationKey], limit: usize) -> Option<Self> {
        if core.is_empty() || limit == 0 {
            return None;
        }
        let limited_core = core.iter().take(limit).cloned().collect();
        Self::from_infeasible_core(limited_core)
    }

    /// Replaces the conflict core.
    #[must_use]
    pub fn with_core(mut self, core: ConflictCore) -> Self {
        self.core = core;
        self
    }

    /// Adds one selector-facing unfreeze hint.
    #[must_use]
    pub fn with_forced_unfreeze_hint(mut self, hint: ForcedUnfreezeHint) -> Self {
        self.forced_unfreeze_hints.push(hint);
        sort_dedup(&mut self.forced_unfreeze_hints);
        self
    }

    /// Returns selector-facing forced-unfreeze hints.
    #[must_use]
    pub const fn forced_unfreeze_hints(&self) -> &[ForcedUnfreezeHint] {
        self.forced_unfreeze_hints.as_slice()
    }

    /// Returns true when the explanation names data a selector can consume.
    #[must_use]
    pub const fn has_selector_signal(&self) -> bool {
        !self.core.is_empty() || !self.forced_unfreeze_hints.is_empty()
    }

    /// Counts selector-facing facts carried by this explanation.
    #[must_use]
    pub const fn selector_signal_count(&self) -> usize {
        self.core
            .selector_signal_count()
            .saturating_add(self.forced_unfreeze_hints.len())
    }
}

/// Reason a selector expanded a neighborhood.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NeighborhoodExpansionReason {
    /// Expansion followed a forced-unfreeze hint.
    ForcedUnfreezeHint,
    /// Expansion followed a coarse infeasible-core explanation.
    InfeasibleCore,
    /// Expansion followed a domain-conflict explanation.
    DomainConflict,
    /// Expansion came from selector policy rather than a failure explanation.
    SelectorPolicy,
    /// Expansion reason is not known yet.
    Unknown,
}

/// Typed evidence that a neighborhood grew from a previous scope.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct NeighborhoodExpansion {
    /// Why this expansion happened.
    pub reason: NeighborhoodExpansionReason,
    /// Explanation source that motivated the expansion.
    pub source: FailureExplanationSource,
    /// Entities newly added to the repair scope.
    pub added_entities: Vec<EntityId>,
    /// Source streams that motivated this expansion.
    pub source_labels: Vec<CoreSourceLabel>,
}

impl NeighborhoodExpansion {
    /// Records a selector expansion from a forced-unfreeze hint.
    #[must_use]
    pub fn from_hint(hint: &ForcedUnfreezeHint, added_entities: Vec<EntityId>) -> Self {
        Self::new(
            NeighborhoodExpansionReason::ForcedUnfreezeHint,
            hint.source,
            added_entities,
        )
        .with_source_labels(hint.source_labels.clone())
    }

    /// Records a neighborhood expansion.
    #[must_use]
    pub fn new(
        reason: NeighborhoodExpansionReason,
        source: FailureExplanationSource,
        mut added_entities: Vec<EntityId>,
    ) -> Self {
        added_entities.sort();
        added_entities.dedup();
        Self {
            reason,
            source,
            added_entities,
            source_labels: Vec::new(),
        }
    }

    /// Adds source labels to this expansion record.
    #[must_use]
    pub fn with_source_labels(mut self, mut source_labels: Vec<CoreSourceLabel>) -> Self {
        self.source_labels.append(&mut source_labels);
        sort_dedup(&mut self.source_labels);
        self
    }
}

fn sort_dedup<T: Ord>(values: &mut Vec<T>) {
    values.sort();
    values.dedup();
}

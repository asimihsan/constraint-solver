// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent search termination and retained logical contradiction facts.

use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};

#[path = "termination/mismatch.rs"]
mod mismatch;
pub use mismatch::CandidateSelectionStructuralMismatch;
use mismatch::structural_mismatch;

use super::{
    CandidateConflict, CandidateRef, CandidateSelectionProblem,
    backend_index::CandidateSelectionIndex,
};
use crate::EntityId;

#[path = "termination/replay.rs"]
mod replay;
use replay::ContradictionReplay;

#[path = "termination/retention.rs"]
mod retention;
pub use retention::{
    CandidateSelectionContradictionRetention, CandidateSelectionRetainedContradiction,
    RetainedChain,
};

/// Why a supported candidate-selection traversal stopped.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CandidateSelectionSearchTermination {
    /// The complete search frontier was exhausted.
    FrontierExhausted,
    /// The canonical goal was proved without traversing the remaining frontier.
    GoalSatisfied,
    /// The deterministic complete-assignment budget was exhausted.
    AssignmentBudgetExhausted {
        /// Accepted complete-assignment limit.
        limit: NonZeroU64,
    },
    /// The deterministic search-cycle budget was exhausted.
    SearchCycleBudgetExhausted {
        /// Which of the accepted limits ran out, and its value.
        exhausted: ExhaustedSearchCycleLimit,
    },
    /// The wall-clock budget was exhausted.
    ///
    /// Added because its absence was being covered by `FrontierExhausted`: a
    /// backend that supports a time limit and returns `Feasible` had no way to
    /// say why it stopped, so it said the frontier was exhausted — reporting a
    /// run that was cut short as one that finished.
    TimeBudgetExhausted {
        /// Accepted wall-clock limit.
        limit: std::time::Duration,
    },
}

/// Which search-cycle limit a truncated run exhausted.
///
/// Carried from the engine rather than re-derived at the report boundary from
/// the budget family. Re-deriving works only while there is one limit to
/// choose from; with two it would have to guess, and a guess about which
/// budget stopped a run is exactly the fact a reader of `Truncated` needs.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum ExhaustedSearchCycleLimit {
    /// The single bound over both kinds of cycle together.
    Total(NonZeroU64),
    /// The branching half of a split bound.
    Branching(NonZeroU64),
    /// The propagation half of a split bound.
    Propagation(NonZeroU64),
}

impl ExhaustedSearchCycleLimit {
    /// Returns the limit's value, whichever limit it was.
    #[must_use]
    pub const fn limit(self) -> NonZeroU64 {
        match self {
            Self::Total(limit) | Self::Branching(limit) | Self::Propagation(limit) => limit,
        }
    }
}

/// Search-start lifecycle stored independently from terminal status.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CandidateSelectionTerminationDisposition {
    /// Search never started because the typed terminal cause rejected the request.
    NotStarted,
    /// Traversal began but a typed backend failure prevented a supported termination claim.
    BackendFailed,
    /// Search started and reached one supported termination boundary.
    Terminated(CandidateSelectionSearchTermination),
}

impl CandidateSelectionTerminationDisposition {
    /// Checks whether this stop can justify the given solve status family.
    #[must_use]
    pub const fn supports_status(&self, status: crate::StatusFamily) -> bool {
        use crate::StatusFamily::{Feasible, Infeasible, Optimal, Unknown, Unsupported};
        use CandidateSelectionSearchTermination::{
            AssignmentBudgetExhausted, FrontierExhausted, GoalSatisfied,
            SearchCycleBudgetExhausted, TimeBudgetExhausted,
        };
        matches!(
            (self, status),
            (Self::NotStarted, Unsupported)
                | (Self::BackendFailed, Unknown)
                | (Self::Terminated(FrontierExhausted), Optimal | Infeasible)
                | (Self::Terminated(GoalSatisfied), Optimal)
                | (
                    Self::Terminated(
                        AssignmentBudgetExhausted { .. }
                            | SearchCycleBudgetExhausted { .. }
                            | TimeBudgetExhausted { .. }
                    ),
                    Feasible | Unknown,
                )
        )
    }
}

/// One replayable logical transition; backend faults are deliberately absent.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CandidateSelectionLogicalTransition {
    /// Choosing one exact-one value begins a branch.
    Decision {
        /// Candidate selected for the branch.
        selected: CandidateRef,
    },
    /// Choosing one value removes another value from the same exact-one item.
    ExactOneElimination {
        /// Candidate selected in the exact-one item.
        selected: CandidateRef,
        /// Sibling candidate removed by exact-one semantics.
        removed: CandidateRef,
    },
    /// A declared pair conflict removes the incompatible value.
    PairConflictElimination {
        /// Candidate selected on the active path.
        selected: CandidateRef,
        /// Declared incompatible candidate removed by propagation.
        removed: CandidateRef,
    },
    /// A candidate lost every support in a neighboring item domain.
    NoSupportElimination {
        /// Candidate removed because no compatible neighbor value remained.
        removed: CandidateRef,
        /// Neighbor item whose live domain supplied the failed support set.
        support_item: EntityId,
    },
}

/// One sealed, non-empty logical contradiction chain.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct CandidateSelectionContradiction {
    /// Complete typed inventory against which this proof was produced.
    inventory: CandidateSelectionProblem,
    contradicted_item: EntityId,
    first_transition: CandidateSelectionLogicalTransition,
    remaining_transitions: Vec<CandidateSelectionLogicalTransition>,
}

#[bon::bon]
impl CandidateSelectionContradiction {
    /// Seals one non-empty contradiction from its first transition and tail.
    #[builder]
    pub fn new(
        inventory: CandidateSelectionProblem,
        contradicted_item: EntityId,
        first_transition: CandidateSelectionLogicalTransition,
        #[builder(default)] remaining_transitions: Vec<CandidateSelectionLogicalTransition>,
    ) -> Self {
        Self {
            inventory: canonical_inventory(inventory),
            contradicted_item,
            first_transition,
            remaining_transitions,
        }
    }

    /// Returns the complete typed inventory carried by this portable proof.
    #[must_use]
    pub const fn inventory(&self) -> &CandidateSelectionProblem {
        &self.inventory
    }

    /// Returns the item whose domain became empty.
    #[must_use]
    pub const fn contradicted_item(&self) -> &EntityId {
        &self.contradicted_item
    }

    /// Returns the non-empty canonical logical transition chain.
    pub fn transitions(&self) -> impl Iterator<Item = &CandidateSelectionLogicalTransition> {
        std::iter::once(&self.first_transition).chain(self.remaining_transitions.iter())
    }

    /// Binds this portable proof to one request-owned index.
    pub(super) fn bind_to<'index>(
        &'index self,
        index: &'index CandidateSelectionIndex,
    ) -> Result<
        CandidateSelectionLiveContradiction<'index>,
        CandidateSelectionContradictionReplayError,
    > {
        if let Some(mismatch) = structural_mismatch(index.problem(), &self.inventory) {
            return Err(
                CandidateSelectionContradictionReplayError::InventoryMismatch {
                    mismatch: Box::new(mismatch),
                },
            );
        }
        Ok(CandidateSelectionLiveContradiction { proof: self, index })
    }

    /// Checks this proof against a complete typed inventory without replaying
    /// its transition chain.
    pub fn validate_inventory(
        &self,
        inventory: &CandidateSelectionProblem,
    ) -> Result<(), CandidateSelectionStructuralMismatch> {
        structural_mismatch(inventory, &self.inventory).map_or(Ok(()), Err)
    }
}

/// Nonportable request-bound contradiction witness.
///
/// The lifetime ties replay to the exact validated index that accepted the
/// consuming request. It deliberately has no clone, serde, or public
/// constructor, so it cannot be rebound or transported as evidence.
#[derive(Debug)]
pub(super) struct CandidateSelectionLiveContradiction<'index> {
    proof: &'index CandidateSelectionContradiction,
    index: &'index CandidateSelectionIndex,
}

impl CandidateSelectionLiveContradiction<'_> {
    pub(super) fn replay(self) -> Result<(), CandidateSelectionContradictionReplayError> {
        let CandidateSelectionLiveContradiction { proof, index } = self;
        let contradicted_item =
            index
                .item_key_by_str(&proof.contradicted_item)
                .ok_or_else(|| CandidateSelectionContradictionReplayError::MissingItem {
                    item: proof.contradicted_item.clone(),
                })?;
        let mut replay = ContradictionReplay::new(index)?;
        for transition in proof.transitions() {
            transition.replay(&mut replay)?;
        }
        match replay.wiped_item() {
            Some(wiped) if wiped.item() == contradicted_item => Ok(()),
            Some(wiped) => Err(
                CandidateSelectionContradictionReplayError::UnexpectedWipeout {
                    expected: proof.contradicted_item.clone(),
                    observed: index.item_id(wiped.item()).clone(),
                },
            ),
            None if replay.item_has_active_candidates(contradicted_item.index()) => Err(
                CandidateSelectionContradictionReplayError::ContradictionNotReproduced {
                    item: proof.contradicted_item.clone(),
                },
            ),
            None => Err(
                CandidateSelectionContradictionReplayError::PrematureWipeout {
                    item: proof.contradicted_item.clone(),
                },
            ),
        }
    }
}

fn canonical_inventory(mut inventory: CandidateSelectionProblem) -> CandidateSelectionProblem {
    inventory.items.sort();
    for item in &mut inventory.items {
        item.candidates.sort();
    }
    canonicalize_conflicts(&mut inventory.conflicts);
    for cost in &mut inventory.costs {
        cost.sources.sort();
    }
    inventory.costs.sort();
    for tuple in &mut inventory.tuple_costs {
        tuple.candidates.sort();
        tuple.sources.sort();
    }
    inventory.tuple_costs.sort();
    inventory
}

fn canonicalize_conflicts(conflicts: &mut [CandidateConflict]) {
    for conflict in &mut *conflicts {
        if conflict.right < conflict.left {
            std::mem::swap(&mut conflict.left, &mut conflict.right);
        }
    }
    conflicts.sort();
}

/// Typed reason a retained contradiction cannot replay against its request.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum CandidateSelectionContradictionReplayError {
    /// The proof inventory differs from the request-owned typed inventory.
    #[error("contradiction inventory mismatch: {mismatch}")]
    InventoryMismatch {
        /// First actionable structural difference.
        #[source]
        mismatch: Box<CandidateSelectionStructuralMismatch>,
    },
    /// A public item operand is absent from the validated model.
    #[error("contradiction references missing item {item}")]
    MissingItem {
        /// Missing public item identity.
        item: EntityId,
    },
    /// A dense item slot vanished from an already-validated index.
    #[error("validated candidate-selection index is missing dense item {ordinal}")]
    MissingDenseItem {
        /// Expected dense item ordinal.
        ordinal: usize,
    },
    /// A public candidate operand is absent from the validated model.
    #[error("contradiction references missing candidate {candidate:?}")]
    MissingCandidate {
        /// Missing public candidate reference.
        candidate: CandidateRef,
    },
    /// A decision selected a candidate already absent from its root domain.
    #[error("contradiction decides absent candidate {candidate:?}")]
    DecisionCandidateAbsent {
        /// Candidate that was absent when selected.
        candidate: CandidateRef,
    },
    /// A second decision was attempted for one exact-one item.
    #[error("contradiction decides both {selected:?} and {attempted:?} for one item")]
    ItemAlreadyDecided {
        /// Previously selected candidate.
        selected: CandidateRef,
        /// Later, incompatible decision.
        attempted: CandidateRef,
    },
    /// A transition is neither exact-one elimination nor a declared conflict.
    #[error("contradiction transition is not a declared logical antecedent")]
    InvalidAntecedent {
        /// Candidate claimed as the active source.
        selected: CandidateRef,
        /// Candidate claimed as logically removed.
        removed: CandidateRef,
    },
    /// A no-support transition did not have the declared structural cause.
    #[error("candidate {removed:?} still has support in item {support_item}")]
    NoSupportAntecedent {
        /// Candidate claimed as unsupported.
        removed: CandidateRef,
        /// Neighbor item claimed as the failed support set.
        support_item: EntityId,
    },
    /// The same candidate is removed twice by the serialized chain.
    #[error("contradiction removes candidate {candidate:?} more than once")]
    CandidateAlreadyRemoved {
        /// Candidate whose domain bit was already absent.
        candidate: CandidateRef,
    },
    /// A serialized chain tried to continue after a domain had already emptied.
    #[error("contradiction continues after item {item} was wiped out")]
    UnexpectedTransitionAfterWipeout {
        /// Item whose domain was emptied first.
        item: EntityId,
    },
    /// A serialized chain emptied an item other than its declared target.
    #[error("contradiction expected item {expected} to empty, but item {observed} emptied")]
    UnexpectedWipeout {
        /// Declared contradiction target.
        expected: EntityId,
        /// Actual first wiped-out item.
        observed: EntityId,
    },
    /// A chain named a target that is empty only because its terminal fact was incomplete.
    #[error("contradiction target {item} was empty before replay reached a terminal transition")]
    PrematureWipeout {
        /// Item named by the contradiction.
        item: EntityId,
    },
    /// Replaying every transition did not empty the named item.
    #[error("contradiction did not empty item {item}")]
    ContradictionNotReproduced {
        /// Item that should have become contradictory.
        item: EntityId,
    },
}

/// Why an outcome does not carry a replayable contradiction.
///
/// The reason is a claim about what the solve observed, so it is *derived*
/// from the published work counters rather than chosen by a caller. See
/// [`crate::CandidateSelectionCommonEvidence::terminated_with_work`], the only
/// constructor that can name [`Self::NotObserved`] or
/// [`Self::InferenceNotRetained`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CandidateSelectionContradictionAbsence {
    /// No logical contradiction was observed on the traversed path.
    ///
    /// Reportable only when the counters agree: a traversal whose
    /// `empty_domain_prunes` is non-zero observed one, and saying otherwise
    /// would state the opposite of what happened.
    NotObserved,
    /// A logical contradiction was observed and its derivation was not
    /// retained, so the chain cannot be replayed.
    InferenceNotRetained,
    /// The backend published no work counters, so whether a contradiction was
    /// observed is not a fact this report carries either way.
    CountersUnavailable,
    /// Search did not start, so no logical contradiction could be retained.
    SearchNotStarted,
}

impl CandidateSelectionContradictionAbsence {
    /// Names why a completed traversal retained no chain, from its counters.
    ///
    /// This is the single place the distinction is decided; every completed
    /// terminal routes through it, so no call site can default the answer.
    #[must_use]
    pub const fn from_observed_work(work: &crate::CandidateSelectionSearchWork) -> Self {
        if work.empty_domain_prunes == 0 {
            Self::NotObserved
        } else {
            Self::InferenceNotRetained
        }
    }
}

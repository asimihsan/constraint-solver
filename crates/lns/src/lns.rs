// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Large neighborhood search as an operator, not a new lifecycle.
//!
//! LNS (Shaw 1998; Pisinger & Ropke 2010, "Large Neighborhood Search",
//! *Handbook of Metaheuristics*) improves a state by destroying part of it and
//! repairing the hole, so one move can cross valleys that single-element moves
//! must climb through. In this library that is a richer way of proposing a
//! candidate — [`LnsProposer`] implements [`crate::Propose`], and the engine's
//! acceptance, budgets, events, and terminals apply unchanged.
//!
//! # Who owns what at this layer
//!
//! States here are opaque ([`Problem::State`] is any `Clone` type), so the
//! library cannot itself remove elements from one. The split is therefore:
//!
//! - **Library-owned:** the degree of destruction — [`DestroySize`], chosen
//!   each iteration by a [`DestroySchedule`] — plus the RNG stream and the
//!   whole search lifecycle. Pisinger & Ropke treat the degree of destruction
//!   as an algorithm-level parameter, not a problem property; that is why the
//!   schedule lives here and not in user code.
//! - **User-owned:** selection, dependency realization, repair construction,
//!   backend execution, and materialization inside [`Repair`]. Each phase
//!   reports exact work or a typed failure/precondition, and successful
//!   materialization returns both the candidate state and its changed facts.
//!
//! Library-executed destroy — where the library itself frees variables and
//! hands the repair a partial state — requires states whose structure is
//! declared, and belongs to the declared finite-domain layer above this one.

use std::num::{NonZeroU32, NonZeroU64, NonZeroU128, NonZeroUsize};

use crate::event::{AcceptanceOutcome, LifecycleEvent, PassCause, PolicyState, TransactionOutcome};
use crate::search::Problem;

mod proposer;
mod relation_builders;
mod repair;

pub use proposer::LnsProposer;
pub use relation_builders::{
    CompleteRealizationError, CompleteRealizationResult, RejectedChanges, RelateChangesError,
    RelatedChanges, RelatedChangesResult, bind_complete_realization, relate_changes,
};
pub use repair::{
    AttemptedRepair, ChangedToRealized, ConstructedRepair, MaterializationFacts, ProducerPhase,
    RealizationFacts, RealizedRepair, Repair, RepairContext, RepairResult, RepairSelection,
    SelectionContext,
};

/// The degree of destruction: how many elements of the current state a
/// [`Repair`] must free and rebuild in one move.
///
/// Non-zero by construction: destroying nothing would propose the current
/// state back to the engine, which is a wasted iteration rather than a
/// neighborhood. The library cannot see inside a state, so it also cannot cap
/// this at the state's element count — a repair receiving a size larger than
/// its element count treats it as destroy-everything.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct DestroySize(NonZeroUsize);

impl DestroySize {
    /// Wraps an element count.
    #[must_use]
    pub const fn new(elements: NonZeroUsize) -> Self {
        Self(elements)
    }

    /// The number of elements to destroy.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0.get()
    }
}

/// A reactive destroy policy: grow the neighborhood when the search
/// stalls, come home when it succeeds.
///
/// The rule is the one the LNS literature converged on independently
/// (Shaw's neighbourhood-size control; Hojabri's grow-on-failure;
/// local branching's radius adaptation): after `grow_after` consecutive
/// decided non-best transactions or executed phase failures, the size steps up
/// by one element, capped at `ceiling`. Deliberate phase passes and unavailable
/// preconditions leave the schedule unchanged, because growing after an
/// inadmissible exact-`k` root can create an absorbing state. A new best resets the
/// size to `initial` and the stall count to zero. Only a new best
/// resets: an accepted sideways or worsening move is not success, and
/// treating it as such starves the growth the rule exists to provide.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReactiveDestroy {
    /// The size a run starts at and returns to on every new best.
    pub initial: DestroySize,
    /// The largest size stalling can grow to.
    pub ceiling: DestroySize,
    /// Consecutive charged iterations without a new best before one
    /// growth step.
    pub grow_after: NonZeroU64,
}

/// The library-owned policy choosing a [`DestroySize`] each iteration.
///
/// Fixed size, a caller-scaled fraction, or the reactive growth rule
/// ([`ReactiveDestroy`]) fed through engine-owned policy observation. Further
/// schedules (such as random bands) are introduced deliberately, with
/// evidence, the same way acceptance policies beyond greedy are.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DestroySchedule {
    kind: ScheduleKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ScheduleKind {
    Fixed(DestroySize),
    Fraction(DestroySize),
    Reactive {
        config: ReactiveDestroy,
        size: DestroySize,
        stalled: u64,
    },
}

impl DestroySchedule {
    /// The same degree of destruction every iteration.
    #[must_use]
    pub const fn fixed(size: DestroySize) -> Self {
        Self {
            kind: ScheduleKind::Fixed(size),
        }
    }

    /// A fixed fraction of a caller-owned non-zero element count.
    ///
    /// The exact degree is
    /// `min(elements, max(1, ceil(elements * numerator / denominator)))`.
    /// Integer arithmetic keeps native and WebAssembly runs identical;
    /// fractions above one destroy the whole declared element set.
    ///
    /// The element count is supplied here because [`Problem::State`] is
    /// deliberately opaque. The kernel cannot derive a length from an
    /// arbitrary state, and the count is invariant for this schedule's run.
    #[must_use]
    pub fn fraction(
        numerator: NonZeroU32,
        denominator: NonZeroU32,
        elements: NonZeroUsize,
    ) -> Self {
        let element_count = u128::try_from(elements.get()).unwrap_or(u128::MAX);
        let scaled = element_count * u128::from(numerator.get());
        let denominator_u128 = NonZeroU128::from(denominator);
        let rounded = scaled.div_ceil(denominator_u128.get());
        let clamped = rounded.clamp(1, element_count);
        let clamped_usize = usize::try_from(clamped).unwrap_or_else(|_| elements.get());
        let size = NonZeroUsize::new(clamped_usize).unwrap_or(NonZeroUsize::MIN);
        Self {
            kind: ScheduleKind::Fraction(DestroySize::new(size)),
        }
    }

    /// The reactive growth rule, starting at its initial size.
    ///
    /// # Panics
    ///
    /// Panics when the ceiling is below the initial size — a schedule
    /// that could never hold its own starting size is a declaration
    /// error, not a search state.
    #[must_use]
    pub fn reactive(config: ReactiveDestroy) -> Self {
        assert!(
            config.initial <= config.ceiling,
            "a reactive destroy ceiling must be at least the initial size"
        );
        Self {
            kind: ScheduleKind::Reactive {
                size: config.initial,
                stalled: 0,
                config,
            },
        }
    }

    /// The size the next destroy/repair attempt will receive.
    ///
    /// Public so an operator embedding a schedule of its own — or a
    /// reader replaying a recorded event stream through a fresh copy of
    /// a run's schedule — can see the size each iteration used.
    #[must_use]
    pub const fn next_size(&self) -> DestroySize {
        match self.kind {
            ScheduleKind::Fixed(size)
            | ScheduleKind::Fraction(size)
            | ScheduleKind::Reactive { size, .. } => size,
        }
    }

    /// Applies one already-filtered reactive observation. A fixed schedule
    /// ignores it; a reactive one resets on a new best and otherwise advances
    /// the stall counter. Callers should invoke this only for decided
    /// transactions and executed phase failures.
    ///
    /// The engine-owned [`PolicyState`] implementation calls this after each
    /// charged transaction; it remains public for replaying a recorded event
    /// stream.
    pub fn record(&mut self, new_best: bool) {
        let ScheduleKind::Reactive {
            config,
            size,
            stalled,
        } = &mut self.kind
        else {
            return;
        };
        if new_best {
            *size = config.initial;
            *stalled = 0;
            return;
        }
        *stalled += 1;
        if *stalled >= config.grow_after.get() {
            *stalled = 0;
            let grown = size.get().saturating_add(1).min(config.ceiling.get());
            if let Some(nonzero_grown) = NonZeroUsize::new(grown) {
                *size = DestroySize::new(nonzero_grown);
            }
        }
    }
}

impl crate::event::ReadOnlyPolicy for DestroySchedule {
    type View = DestroySize;

    fn view(&self) -> &Self::View {
        match &self.kind {
            ScheduleKind::Fixed(size)
            | ScheduleKind::Fraction(size)
            | ScheduleKind::Reactive { size, .. } => size,
        }
    }
}

impl<Configuration, P> PolicyState<Configuration, P> for DestroySchedule
where
    P: DestroyActionProblem,
{
    fn observe(&mut self, event: &LifecycleEvent<Configuration, P>) {
        let LifecycleEvent::Transaction(transaction) = event else {
            return;
        };
        match &transaction.outcome {
            TransactionOutcome::Decided(decided) => {
                self.record(decided.acceptance == AcceptanceOutcome::NewBest);
            }
            TransactionOutcome::Passed(pass) => {
                if pass.cause() == PassCause::PhaseFailed {
                    self.record(false);
                }
            }
            TransactionOutcome::Exhausted(_) => {}
        }
    }
}

/// Problem capability mapping readable legal actions to destroy sizes.
pub trait DestroyActionProblem: Problem {
    /// Degree of destruction represented by one sealed menu action.
    fn destroy_size(&self, action: &Self::ActionEvidence) -> DestroySize;
}

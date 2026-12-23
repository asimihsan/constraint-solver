// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Selection-specific work composition.

use std::fmt;

use super::{CountedSelection, CountedWork, PhaseSpec, SelectionSlot};

/// The typed failure from composing portfolio and member selection work.
///
/// The portfolio operation runs first, followed by the selected member. A
/// failed composition retains both exact values, so an overflow cannot be
/// mistaken for a saturated or otherwise reconstructed amount of work.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SelectionCompositionError<ArbitrationUsed, MemberUsed, Cause> {
    /// Work spent arbitrating the portfolio before member selection.
    pub arbitration: ArbitrationUsed,
    /// Work spent by the selected member.
    pub member: MemberUsed,
    /// The typed reason composition could not produce the member's phase work.
    pub cause: Cause,
}

impl<ArbitrationUsed, MemberUsed, Cause> fmt::Display
    for SelectionCompositionError<ArbitrationUsed, MemberUsed, Cause>
where
    ArbitrationUsed: fmt::Debug,
    MemberUsed: fmt::Debug,
    Cause: fmt::Debug,
{
    #[expect(
        clippy::use_debug,
        reason = "the generic error retains domain work operands without imposing a scalar display contract"
    )]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "selection work composition failed: arbitration {:?}, member {:?}, cause {:?}",
            self.arbitration, self.member, self.cause
        )
    }
}

impl<ArbitrationUsed, MemberUsed, Cause> std::error::Error
    for SelectionCompositionError<ArbitrationUsed, MemberUsed, Cause>
where
    ArbitrationUsed: fmt::Debug,
    MemberUsed: fmt::Debug,
    Cause: fmt::Debug + std::error::Error + 'static,
{
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}

/// Contract for selection work used by an operator portfolio.
///
/// A portfolio's arbitration and its selected member are one semantic
/// `Selection` phase. Arbitration has its own associated work shape, so a
/// structured phase cannot accidentally count a member's phase-start unit
/// twice. The implementation owns the componentwise operation because only
/// the problem knows the shape and units of its selection work. It returns the
/// same `Used` shape expected by [`PhaseSpec::checked_remaining`] and retains
/// both inputs plus a typed cause on failure.
pub trait SelectionSpec: PhaseSpec<SelectionSlot> {
    /// Work spent by portfolio arbitration before a member is selected.
    type ArbitrationUsed: Clone + Eq + fmt::Debug;

    /// Typed reason from composing arbitration and member work.
    type CompositionCause: Clone + Eq + fmt::Debug;

    /// Neutral arbitration value used when a singleton bypasses policy.
    fn singleton_arbitration() -> Self::ArbitrationUsed;

    /// Projects arbitration-only work when no member work value exists.
    fn arbitration_only(arbitration: Self::ArbitrationUsed) -> Self::Used;

    /// Composes portfolio arbitration followed by member-selection work.
    fn compose(
        arbitration: Self::ArbitrationUsed,
        member: Self::Used,
    ) -> SelectionCompositionResult<Self>;
}

/// Result shape required from every selection-work composition.
pub type SelectionCompositionResult<S> = Result<
    <S as PhaseSpec<SelectionSlot>>::Used,
    SelectionCompositionError<
        <S as SelectionSpec>::ArbitrationUsed,
        <S as PhaseSpec<SelectionSlot>>::Used,
        <S as SelectionSpec>::CompositionCause,
    >,
>;

/// Descriptive alias for [`SelectionSpec`].
pub use SelectionSpec as SelectionWorkSpec;

/// Work spent inspecting or arbitrating counted selection entries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CountedSelectionArbitration(pub u64);

/// Typed reason for counted selection composition failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("counted selection work overflow")]
pub struct CountedSelectionCompositionCause;

/// Exact operands and cause for counted selection composition.
pub type CountedSelectionCompositionError = SelectionCompositionError<
    CountedSelectionArbitration,
    CountedWork,
    CountedSelectionCompositionCause,
>;

impl SelectionSpec for CountedSelection {
    type ArbitrationUsed = CountedSelectionArbitration;
    type CompositionCause = CountedSelectionCompositionCause;

    fn singleton_arbitration() -> Self::ArbitrationUsed {
        CountedSelectionArbitration(0)
    }

    fn arbitration_only(arbitration: Self::ArbitrationUsed) -> Self::Used {
        CountedWork(arbitration.0)
    }

    fn compose(
        arbitration: Self::ArbitrationUsed,
        member: Self::Used,
    ) -> SelectionCompositionResult<Self> {
        arbitration
            .0
            .checked_add(member.0)
            .map(CountedWork)
            .ok_or(SelectionCompositionError {
                arbitration,
                member,
                cause: CountedSelectionCompositionCause,
            })
    }
}

// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://www.mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! State-bound legal-variable domains and validated selector composition.
//!
//! [`SelectFreed`](crate::SelectFreed) receives an immutable legal domain and
//! fills an empty selected-output buffer. This module turns that convention
//! into one reusable repair boundary. It enumerates the exact evaluated
//! state's legal domain, validates selector output before repair work, and
//! invokes repair work while a short-lived [`SelectedVariables`] still carries
//! that exact state. Repairs are trusted to derive their candidate from that
//! carried state: copied dense identifiers and slots are handles, not sealed
//! state capabilities.

use deterministic_rng::DeterministicRng;

use crate::{DestroySize, EvaluatedState, Problem, SelectFreed, VariableId};

mod scored;
mod validation;

use validation::{DomainPosition, DomainSlot, validate_domain, validate_selected};

pub use scored::{
    LegalDomainTooSmall, NonFiniteScoreClass, ReadyScorer, ScoreFreed, ScoredAbstainedWork,
    ScoredFailedWork, ScoredRealizationDisposition, ScoredRealizationEvidence,
    ScoredRealizationWork, ScoredResolverWork, ScoredSelectedWork, ScoredSelectionError,
    ScoredSelectionFailure, ScoredSelectionOutcome, ScoredSelectionWorkspace, ScorerInvocation,
    ScorerInvocationFor, ScorerPreflight, ScorerRuntimeIncompatibility, ScoringContext,
    VariableScoreRow, with_scored_variables,
};

/// Optional capability exposing the legal dense variables of one evaluated
/// state.
///
/// The returned `usize` is the exclusive upper bound of the state's
/// [`VariableId`] vocabulary. Implementations append every variable that may
/// legally be selected in deterministic order, never clear `out`, and append
/// each identifier at most once. A legal set may be narrower than the bound;
/// the shared validator distinguishes an in-range forged member from an
/// out-of-range identifier.
///
/// Every problem whose state is `Vec<V>` receives the ordinary full-domain
/// implementation: state slots `0..state.len()`. A problem needing a
/// state-dependent subset should express that semantic distinction in a state
/// newtype and implement this capability explicitly.
pub trait VariableSelectionDomain: Problem {
    /// Appends the legal variables for `current` and returns their exclusive
    /// dense vocabulary bound.
    fn legal_variables(&self, current: &EvaluatedState<Self>, out: &mut Vec<VariableId>) -> usize;
}

impl<P, V> VariableSelectionDomain for P
where
    P: Problem<State = Vec<V>>,
{
    fn legal_variables(&self, current: &EvaluatedState<Self>, out: &mut Vec<VariableId>) -> usize {
        let bound = current.state().len();
        out.reserve(bound);
        for slot in 0..bound {
            let converted = u32::try_from(slot);
            assert!(
                converted.is_ok(),
                "state slot {slot} is beyond VariableId range for state length {bound}"
            );
            if let Ok(id) = converted {
                out.push(VariableId(id));
            }
        }
        bound
    }
}

/// Reusable execution workspace for one state's legal-domain selection.
///
/// The buffers have deliberately separate ownership and meaning: `legal` is
/// the ordered authority passed to a selector, `selected` is replacement-style
/// selector output, and the other buffers provide private membership indexes.
/// All semantic contents are cleared by
/// [`with_selected_variables`] before a new selection; capacities are retained
/// so a repair can warm this storage once and reuse it on later iterations.
///
/// This type carries execution workspace only. Outcome-dependent policy or
/// history belongs in [`SelectFreed::observe`](crate::SelectFreed::observe).
#[derive(Clone, Debug)]
pub struct VariableSelectionWorkspace<S = ()> {
    selector: S,
    legal: Vec<VariableId>,
    selected: Vec<VariableId>,
    domain_slots: Vec<DomainSlot>,
    sorted_legal: Vec<DomainPosition>,
    sorted_selected: Vec<VariableId>,
}

impl<S> VariableSelectionWorkspace<S> {
    /// Creates a selection workspace around selector-owned execution state.
    #[must_use]
    pub const fn new(selector: S) -> Self {
        Self {
            selector,
            legal: Vec::new(),
            selected: Vec::new(),
            domain_slots: Vec::new(),
            sorted_legal: Vec::new(),
            sorted_selected: Vec::new(),
        }
    }
}

impl<S: Default> Default for VariableSelectionWorkspace<S> {
    fn default() -> Self {
        Self::new(S::default())
    }
}

/// Immutable, ordered legal-variable authority for one selection.
///
/// Iteration preserves the problem-declared order. [`Self::contains`] uses the
/// validator's reusable membership index when the domain is large, so policy
/// implementations do not need to choose between correct filtering and
/// accidental quadratic scans.
#[derive(Clone, Copy)]
pub struct LegalVariables<'domain> {
    ids: &'domain [VariableId],
    membership: LegalMembership<'domain>,
}

impl<'domain> LegalVariables<'domain> {
    /// Variables in the problem-declared selection order.
    #[must_use]
    pub const fn as_slice(self) -> &'domain [VariableId] {
        self.ids
    }

    /// Number of legal variables.
    #[must_use]
    pub const fn len(self) -> usize {
        self.ids.len()
    }

    /// Whether no variable is legal for this selection.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.ids.is_empty()
    }

    /// Variables in deterministic problem-declared order.
    pub fn iter(self) -> impl ExactSizeIterator<Item = VariableId> + DoubleEndedIterator + 'domain {
        self.ids.iter().copied()
    }

    /// Whether `variable` belongs to this exact state-bound legal domain.
    #[must_use]
    pub fn contains(self, variable: &VariableId) -> bool {
        self.position(*variable).is_some()
    }

    pub(super) fn position(self, variable: VariableId) -> Option<usize> {
        match self.membership {
            LegalMembership::Scan => self.ids.iter().position(|candidate| *candidate == variable),
            LegalMembership::Indexed(slots) => {
                let slot = variable.slot_within(slots.len())?;
                match slots[slot] {
                    DomainSlot::Illegal => None,
                    DomainSlot::Legal(position) | DomainSlot::Selected(position) => Some(position),
                }
            }
            LegalMembership::Sorted(sorted) => sorted
                .binary_search_by_key(&variable, |entry| entry.variable())
                .ok()
                .map(|index| sorted[index].position()),
        }
    }
}

impl<'domain> IntoIterator for LegalVariables<'domain> {
    type Item = VariableId;
    type IntoIter = std::iter::Copied<std::slice::Iter<'domain, VariableId>>;

    fn into_iter(self) -> Self::IntoIter {
        self.ids.iter().copied()
    }
}

#[derive(Clone, Copy)]
enum LegalMembership<'domain> {
    Scan,
    Indexed(&'domain [DomainSlot]),
    Sorted(&'domain [DomainPosition]),
}

/// One validated, ordered selection bound to the evaluated state it came
/// from.
///
/// Construction is private and the value borrows private buffers created by
/// [`with_selected_variables`]. The operation's higher-ranked callback means
/// this value cannot escape that call. It is not `Clone` or `Copy`: repair
/// consumes one short-lived view rather than retaining a reusable receipt.
pub struct SelectedVariables<'selection, P: Problem> {
    current: &'selection EvaluatedState<P>,
    ids: &'selection [VariableId],
    bound: usize,
}

impl<'selection, P: Problem> SelectedVariables<'selection, P> {
    /// The exact evaluated state whose legal domain validated this selection.
    #[must_use]
    pub const fn current(&self) -> &'selection EvaluatedState<P> {
        self.current
    }

    /// Whether the selector selected no legal variables.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Number of selected variables after validation.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.ids.len()
    }

    /// Selected identifiers in the selector's repair order.
    pub fn ids(&self) -> impl ExactSizeIterator<Item = VariableId> + DoubleEndedIterator + '_ {
        self.ids.iter().copied()
    }

    /// Dense slots corresponding one-for-one with [`Self::ids`], in the same
    /// repair order.
    pub fn slots(&self) -> impl ExactSizeIterator<Item = usize> + DoubleEndedIterator + '_ {
        let bound = self.bound;
        self.ids.iter().copied().map(move |variable| {
            let maybe_slot = variable.slot_within(bound);
            assert!(
                maybe_slot.is_some(),
                "validated variable id no longer fits its domain bound"
            );
            maybe_slot.unwrap_or_default()
        })
    }

    pub(super) const fn from_scored_resolution(
        current: &'selection EvaluatedState<P>,
        ids: &'selection [VariableId],
        bound: usize,
    ) -> Self {
        Self {
            current,
            ids,
            bound,
        }
    }
}

/// Selects, validates, and consumes one state-bound freed-variable set.
///
/// Validation happens after selector RNG use but before `consume` can mutate a
/// candidate or spend repair work. The selected output must contain at most
/// `min(destroy, legal-domain length)` distinct identifiers, each inside the
/// returned vocabulary bound and present in the legal domain. Identifier and
/// slot order is exactly selector output order.
///
/// `consume` also receives the re-lent RNG. Capturing the outer `&mut` RNG in
/// the callback would create two mutable borrows; taking it as an argument
/// makes continued repair draws explicit and borrow-checker friendly.
///
/// The selected value cannot escape its callback:
///
/// ```compile_fail
/// use constraint_solver_lns::{
///     DestroySize, DeterministicRng, EvaluatedState, SelectFreed,
///     SelectedVariables, VariableSelectionDomain, VariableSelectionWorkspace,
///     with_selected_variables,
/// };
///
/// fn escape<P, S>(
///     problem: &P,
///     current: &EvaluatedState<P>,
///     selector: &S,
///     destroy: DestroySize,
///     rng: &mut DeterministicRng,
/// ) -> SelectedVariables<'static, P>
/// where
///     P: VariableSelectionDomain,
///     S: SelectFreed<P>,
/// {
///     let mut workspace = VariableSelectionWorkspace::new(selector.new_workspace());
///     with_selected_variables(
///         problem,
///         current,
///         selector,
///         destroy,
///         &mut workspace,
///         rng,
///         |selection, _rng| selection,
///     )
/// }
/// ```
#[expect(
    clippy::too_many_arguments,
    reason = "the boundary explicitly carries the problem, evaluated state, selector, destroy size, reusable workspace, RNG, and higher-ranked consumer"
)]
pub fn with_selected_variables<P, S, T>(
    problem: &P,
    current: &EvaluatedState<P>,
    selector: &S,
    destroy: DestroySize,
    workspace: &mut VariableSelectionWorkspace<S::Workspace>,
    rng: &mut DeterministicRng,
    consume: impl for<'selection> FnOnce(SelectedVariables<'selection, P>, &mut DeterministicRng) -> T,
) -> T
where
    P: VariableSelectionDomain,
    S: SelectFreed<P>,
{
    workspace.legal.clear();
    workspace.selected.clear();
    workspace.domain_slots.clear();
    workspace.sorted_legal.clear();
    workspace.sorted_selected.clear();
    let bound = problem.legal_variables(current, &mut workspace.legal);
    let mut validation = validate_domain(
        &workspace.legal,
        bound,
        &mut workspace.domain_slots,
        &mut workspace.sorted_legal,
    );
    selector.select(
        problem,
        current,
        validation.legal_variables(&workspace.legal),
        destroy,
        rng,
        &mut workspace.selector,
        &mut workspace.selected,
    );
    validate_selected(
        &workspace.selected,
        &workspace.legal,
        &mut validation,
        &mut workspace.sorted_selected,
        bound,
        destroy,
    );

    consume(
        SelectedVariables {
            current,
            ids: &workspace.selected,
            bound,
        },
        rng,
    )
}

// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Sealed direct-or-portfolio proposal authority.
//!
//! The engine installs exactly one direct or portfolio authority. A portfolio
//! selects from a transaction-bound capability menu, dispatches exactly one
//! heterogeneous member, composes arbitration with member selection work, and
//! returns engine-owned attribution on every post-selection terminal.
//! Heterogeneous member erasure remains private to `OperatorPortfolio`.

use std::{fmt, marker::PhantomData};

use deterministic_rng::{DeterministicRng, ReproducibleRng as _};
use thiserror::Error;

use super::{
    DeclaredPortfolio, OperatorDescriptor, OperatorEntry, OperatorMenu, PortfolioSelectionPolicy,
};
use crate::{
    event::ReadOnlyPolicy,
    proposal::{ProposalContext, ProposalData, ProposalMenu},
    search::{Problem, Propose},
    search_policy::SearchPolicyView,
};

/// A direct proposal source retains one typed proposer without portfolio
/// arbitration.
///
/// The wrapper makes the direct source explicit at the source boundary and
/// leaves the wrapped proposer owned by the library.
pub struct DirectProposalSource<O> {
    operator: O,
}

impl<O> DirectProposalSource<O> {
    /// Wraps one proposer as the direct source.
    pub const fn new(operator: O) -> Self {
        Self { operator }
    }

    /// Recovers the typed proposer when assembling an engine.
    pub fn into_inner(self) -> O {
        self.operator
    }
}

/// A validated heterogeneous operator portfolio.
///
/// Role projection is library-owned: entries adapt only from the destroy
/// child, while the selector receives only the portfolio child.
///
/// A selector cannot substitute the destroy view when the two children are
/// distinct:
///
/// ```compile_fail
/// # use constraint_solver_lns::{OperatorPortfolio, PolicyState, PortfolioSelectionPolicy, Problem, ProposalSource, Propose, ReadOnlyPolicy};
/// fn forbidden<P, D, O, S>(portfolio: OperatorPortfolio<P, D, O, S>)
/// where
///     P: Problem + 'static,
///     D: ReadOnlyPolicy<View = u8> + 'static,
///     O: ReadOnlyPolicy<View = u16> + 'static,
///     S: PortfolioSelectionPolicy<
///         P,
///         PolicyView = u8,
///         ArbitrationUsed = <<P::Work as constraint_solver_lns::work::WorkSpec>::Selection as constraint_solver_lns::work::SelectionSpec>::ArbitrationUsed,
///     >,
/// {
///     fn require_proposer<P: Problem, T: Propose<P>>(_value: T) {}
///     require_proposer(ProposalSource::portfolio(portfolio));
/// }
/// ```
///
/// A member entry constructed for the composite root cannot be installed
/// where the portfolio requires an entry adapted from only the destroy view:
///
/// ```compile_fail
/// # use constraint_solver_lns::{OperatorEntry, OperatorPortfolio, PortfolioSelectionPolicy, Problem, ReadOnlyPolicy, SearchPolicyView};
/// fn forbidden<P, D, O, S>(
///     entry: OperatorEntry<P, SearchPolicyView<D, O>>,
///     selector: S,
/// ) where
///     P: Problem + 'static,
///     D: ReadOnlyPolicy<View = u8> + 'static,
///     O: ReadOnlyPolicy<View = u16> + 'static,
///     S: PortfolioSelectionPolicy<P, PolicyView = u16>,
/// {
///     let _ = OperatorPortfolio::<P, D, O, S>::builder()
///         .entries(vec![entry])
///         .selector(selector);
/// }
/// ```
pub struct OperatorPortfolio<P, Destroy, Portfolio, Selector>
where
    P: Problem + 'static,
    Destroy: ReadOnlyPolicy + 'static,
    Destroy::View: 'static,
    Portfolio: ReadOnlyPolicy + 'static,
{
    declaration: DeclaredPortfolio<P>,
    entries: Vec<OperatorEntry<P, Destroy::View>>,
    selector: Selector,
    selection_rng: Option<DeterministicRng>,
    destroy: PhantomData<fn() -> Destroy>,
    portfolio: PhantomData<fn() -> Portfolio>,
}

impl<P, Destroy, Portfolio, Selector> fmt::Debug
    for OperatorPortfolio<P, Destroy, Portfolio, Selector>
where
    P: Problem,
    Destroy: ReadOnlyPolicy + 'static,
    Destroy::View: 'static,
    Portfolio: ReadOnlyPolicy + 'static,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OperatorPortfolio")
            .field("declaration", &self.declaration)
            .finish_non_exhaustive()
    }
}

#[bon::bon]
impl<P, Destroy, Portfolio, Selector> OperatorPortfolio<P, Destroy, Portfolio, Selector>
where
    P: Problem + 'static,
    Destroy: ReadOnlyPolicy + 'static,
    Destroy::View: 'static,
    Portfolio: ReadOnlyPolicy + 'static,
{
    /// Builds a portfolio from its entries and derives the sole declaration
    /// from those same entries. A separate declaration argument is impossible,
    /// so names cannot drift from dispatch members.
    #[builder(
        start_fn(name = builder, vis = "pub", doc {
            /// Starts a fallible operator-portfolio builder.
        }),
        builder_type(vis = "pub"),
        finish_fn = try_build
    )]
    fn from_entries(
        entries: Vec<OperatorEntry<P, Destroy::View>>,
        selector: Selector,
    ) -> Result<Self, PortfolioBuilderError> {
        let descriptors = entries
            .iter()
            .map(|entry| entry.descriptor().clone())
            .collect::<Vec<_>>();
        let declaration =
            DeclaredPortfolio::new(descriptors).map_err(PortfolioBuilderError::Declaration)?;
        Ok(Self {
            declaration,
            entries,
            selector,
            selection_rng: None,
            destroy: PhantomData,
            portfolio: PhantomData,
        })
    }

    /// The declaration borrowed by capabilities and readable configuration.
    pub const fn declaration(&self) -> &DeclaredPortfolio<P> {
        &self.declaration
    }

    /// Number of members in stable declaration order.
    pub const fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether this portfolio has no members. Construction rejects this state;
    /// the method is useful for generic bounds and future diagnostics.
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Borrows the readable declaration without exposing erased members.
    pub fn operators(&self) -> &[OperatorDescriptor] {
        self.declaration.operators()
    }
}

impl<P, Destroy, Portfolio, Selector> OperatorPortfolio<P, Destroy, Portfolio, Selector>
where
    P: Problem + 'static,
    Destroy: ReadOnlyPolicy + 'static,
    Destroy::View: 'static,
    Portfolio: ReadOnlyPolicy + 'static,
    Selector: PortfolioSelectionPolicy<
        P,
        PolicyView = Portfolio::View,
        ArbitrationUsed = <<P::Work as crate::work::WorkSpec>::Selection as crate::work::SelectionSpec>::ArbitrationUsed,
    >,
{
    fn propose_bound<'menu>(
        &mut self,
        context: ProposalContext<'_, P, SearchPolicyView<Destroy, Portfolio>>,
        proposal_menu: ProposalMenu<'menu, P>,
    ) -> ProposalData<'menu, P> {
        if proposal_menu.is_portfolio_bound() {
            return proposal_menu
                .protocol_rejected(crate::work::ProtocolRejection::NestedOperatorPortfolio)
                .finish_empty();
        }
        let (problem, current, policy, proposal_rng, transaction) = context.into_parts();
        let menu_scope = super::menu::MenuScopeToken::new();
        let transaction_scope = super::menu::TransactionScopeToken::new();
        let run = std::ptr::from_ref(proposal_menu.binding).cast();
        let mut operator_menu = OperatorMenu::bind(
            run,
            proposal_menu.binding.run(),
            &self.declaration,
            &menu_scope,
            &transaction_scope,
            transaction,
        );
        let (selection_result, selection_rng_evidence) = if self.entries.len() == 1 {
            let Some(capability) = operator_menu.next_capability() else {
                return proposal_menu
                    .protocol_rejected(crate::work::ProtocolRejection::InvalidOperatorCapability)
                    .finish_empty();
            };
            (operator_menu.select(
                capability,
                <<P::Work as crate::work::WorkSpec>::Selection as crate::work::SelectionSpec>::singleton_arbitration(),
            ), None)
        } else {
            let selection_rng = self
                .selection_rng
                .get_or_insert_with(|| proposal_rng.fork("portfolio-selection"));
            let policy_result = self
                .selector
                .select(operator_menu, policy.portfolio(), selection_rng);
            (policy_result, Some(selection_rng.evidence()))
        };
        let selected_operator = match selection_result {
            Ok(operator) => operator,
            Err(rejection) => {
                return proposal_menu
                    .operator_selection_rejected(
                        rejection.into_evidence(selection_rng_evidence),
                    )
                    .finish_empty();
            }
        };
        let (index, arbitration, evidence) =
            selected_operator.into_parts(selection_rng_evidence);
        let member_menu = proposal_menu.with_portfolio_arbitration(arbitration);
        let data = self.entries[index].propose(
            ProposalContext {
                problem,
                current,
                policy: policy.destroy(),
                rng: proposal_rng,
                transaction,
            },
            member_menu,
        );
        data.with_selected_operator(evidence)
    }
}

/// Why a portfolio's derived declaration was rejected.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PortfolioBuilderError {
    /// The sole declaration derived from entries was invalid.
    #[error("invalid operator portfolio declaration: {0}")]
    Declaration(#[source] super::PortfolioDeclarationError),
}

/// One sealed proposal authority owned by the engine.
///
/// The authority remains typed at this boundary. Direct sources retain their
/// concrete proposer; only `OperatorPortfolio` owns a heterogeneous erased
/// member collection.
pub struct ProposalSource<Authority> {
    authority: Authority,
}

impl<Authority> fmt::Debug for ProposalSource<Authority> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProposalSource").finish_non_exhaustive()
    }
}

impl<Authority> ProposalSource<Authority> {
    /// Recovers the sealed authority when assembling an engine.
    pub fn into_inner(self) -> Authority {
        self.authority
    }
}

/// Readable source kind, without exposing source internals or member labels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProposalSourceKind {
    /// One direct proposer; portfolio policy is bypassed.
    Direct,
    /// One validated heterogeneous portfolio.
    Portfolio,
}

impl<O> ProposalSource<DirectProposalSource<O>> {
    /// Seals a direct proposer as the engine's sole proposal authority.
    pub const fn direct(source: DirectProposalSource<O>) -> Self {
        Self { authority: source }
    }

    /// Returns the authority kind for readable configuration and tests.
    pub const fn kind(&self) -> ProposalSourceKind {
        ProposalSourceKind::Direct
    }
}

impl<P, O> Propose<P> for ProposalSource<DirectProposalSource<O>>
where
    P: Problem,
    O: Propose<P>,
{
    type PolicyView = O::PolicyView;

    fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, P, Self::PolicyView>,
        menu: ProposalMenu<'menu, P>,
    ) -> ProposalData<'menu, P> {
        self.authority.operator.propose(context, menu)
    }
}

impl<P, Destroy, Portfolio, Selector>
    ProposalSource<OperatorPortfolio<P, Destroy, Portfolio, Selector>>
where
    P: Problem,
    Destroy: ReadOnlyPolicy + 'static,
    Destroy::View: 'static,
    Portfolio: ReadOnlyPolicy + 'static,
{
    /// Seals one validated portfolio as the engine's sole proposal authority.
    pub const fn portfolio(portfolio: OperatorPortfolio<P, Destroy, Portfolio, Selector>) -> Self {
        Self {
            authority: portfolio,
        }
    }

    /// Returns the authority kind for readable configuration and tests.
    pub const fn kind(&self) -> ProposalSourceKind {
        ProposalSourceKind::Portfolio
    }
}

impl<P, Destroy, Portfolio, Selector> Propose<P>
    for ProposalSource<OperatorPortfolio<P, Destroy, Portfolio, Selector>>
where
    P: Problem + 'static,
    Destroy: ReadOnlyPolicy + 'static,
    Destroy::View: 'static,
    Portfolio: ReadOnlyPolicy + 'static,
    Selector: PortfolioSelectionPolicy<
        P,
        PolicyView = Portfolio::View,
        ArbitrationUsed = <<P::Work as crate::work::WorkSpec>::Selection as crate::work::SelectionSpec>::ArbitrationUsed,
    >,
{
    type PolicyView = SearchPolicyView<Destroy, Portfolio>;

    fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, P, Self::PolicyView>,
        menu: ProposalMenu<'menu, P>,
    ) -> ProposalData<'menu, P> {
        self.authority.propose_bound(context, menu)
    }
}

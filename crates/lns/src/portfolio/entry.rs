// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Typed portfolio entries and destroy-view adaptation.

use std::{fmt, marker::PhantomData};

use crate::{
    proposal::{ProposalContext, ProposalData, ProposalMenu},
    search::{Problem, Propose},
};

use super::OperatorDescriptor;

/// Adapts the destroy-policy view to one operator's narrower policy view.
pub trait PolicyViewAdapter<RootView: ?Sized>: 'static {
    /// The typed policy view consumed by the adapted operator.
    type MemberView: ?Sized;

    /// Borrows the member view from the destroy-policy view.
    fn adapt<'view>(&self, root: &'view RootView) -> &'view Self::MemberView;
}

/// Identity adapter for operators that consume the destroy view directly.
#[derive(Clone, Copy, Debug, Default)]
pub struct IdentityPolicyView;

impl<RootView: ?Sized> PolicyViewAdapter<RootView> for IdentityPolicyView {
    type MemberView = RootView;

    fn adapt<'view>(&self, root: &'view RootView) -> &'view Self::MemberView {
        root
    }
}

/// One named, typed portfolio member before private erasure.
pub struct OperatorEntry<P: Problem, View: ?Sized + 'static> {
    descriptor: OperatorDescriptor,
    operator: Box<dyn ErasedOperator<P, View>>,
}

impl<P: Problem, View: ?Sized + 'static> fmt::Debug for OperatorEntry<P, View> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OperatorEntry")
            .field("descriptor", &self.descriptor)
            .finish_non_exhaustive()
    }
}

impl<P: Problem + 'static, View: ?Sized + 'static> OperatorEntry<P, View> {
    /// Creates an entry; its name participates in portfolio validation.
    pub fn new<O>(name: impl Into<String>, operator: O) -> Self
    where
        O: Propose<P, PolicyView = View> + 'static,
    {
        Self::new_with_adapter(name, operator, IdentityPolicyView)
    }

    /// Creates an entry adapted from the destroy-policy view.
    pub fn new_with_adapter<O, Adapter>(
        name: impl Into<String>,
        operator: O,
        adapter: Adapter,
    ) -> Self
    where
        O: Propose<P> + 'static,
        Adapter: PolicyViewAdapter<View, MemberView = O::PolicyView> + 'static,
    {
        Self {
            descriptor: OperatorDescriptor::new(name),
            operator: Box::new(AdaptedOperator {
                operator,
                adapter,
                root_view: PhantomData,
            }),
        }
    }

    /// Returns the readable descriptor used by the derived declaration.
    pub const fn descriptor(&self) -> &OperatorDescriptor {
        &self.descriptor
    }

    pub(super) fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, P, View>,
        menu: ProposalMenu<'menu, P>,
    ) -> ProposalData<'menu, P> {
        self.operator.propose(context, menu)
    }
}

struct AdaptedOperator<O, Adapter, RootView: ?Sized> {
    operator: O,
    adapter: Adapter,
    root_view: PhantomData<fn() -> RootView>,
}

impl<P, O, Adapter, RootView> Propose<P> for AdaptedOperator<O, Adapter, RootView>
where
    P: Problem + 'static,
    RootView: ?Sized,
    O: Propose<P>,
    Adapter: PolicyViewAdapter<RootView, MemberView = O::PolicyView>,
{
    type PolicyView = RootView;

    fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, P, RootView>,
        menu: ProposalMenu<'menu, P>,
    ) -> ProposalData<'menu, P> {
        let (problem, current, root_view, rng, transaction) = context.into_parts();
        self.operator.propose(
            ProposalContext {
                problem,
                current,
                policy: self.adapter.adapt(root_view),
                rng,
                transaction,
            },
            menu,
        )
    }
}

trait ErasedOperator<P: Problem, View: ?Sized>: 'static {
    fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, P, View>,
        menu: ProposalMenu<'menu, P>,
    ) -> ProposalData<'menu, P>;
}

impl<P, View, O> ErasedOperator<P, View> for O
where
    P: Problem + 'static,
    View: ?Sized,
    O: Propose<P, PolicyView = View> + 'static,
{
    fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, P, View>,
        menu: ProposalMenu<'menu, P>,
    ) -> ProposalData<'menu, P> {
        Propose::propose(self, context, menu)
    }
}

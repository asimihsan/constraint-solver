// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Engine-owned composition of destroy and portfolio policy state.

use crate::{
    event::{LifecycleEventFor, PolicyState, ReadOnlyPolicy},
    search::Problem,
};

/// Engine-owned destroy and portfolio policy state.
pub struct SearchPolicyState<Destroy, Portfolio> {
    view: SearchPolicyView<Destroy, Portfolio>,
}

/// Read-only root view with structurally distinct child projections.
///
/// The child states are private. Ordinary proposal code can borrow only the
/// views exposed by [`Self::destroy`] and [`Self::portfolio`].
pub struct SearchPolicyView<Destroy, Portfolio> {
    destroy: Destroy,
    portfolio: Portfolio,
}

impl<Destroy, Portfolio> SearchPolicyState<Destroy, Portfolio> {
    /// Composes the two policy states in their observation order.
    pub const fn new(destroy: Destroy, portfolio: Portfolio) -> Self {
        Self {
            view: SearchPolicyView { destroy, portfolio },
        }
    }

    /// Recovers both child states after terminal.
    pub fn into_parts(self) -> (Destroy, Portfolio) {
        (self.view.destroy, self.view.portfolio)
    }
}

impl<Destroy, Portfolio> SearchPolicyView<Destroy, Portfolio>
where
    Destroy: ReadOnlyPolicy,
    Portfolio: ReadOnlyPolicy,
{
    /// Borrows only the destroy-policy view.
    pub fn destroy(&self) -> &Destroy::View {
        self.destroy.view()
    }

    /// Borrows only the portfolio-policy view.
    pub fn portfolio(&self) -> &Portfolio::View {
        self.portfolio.view()
    }
}

impl<Destroy, Portfolio> ReadOnlyPolicy for SearchPolicyState<Destroy, Portfolio>
where
    Destroy: ReadOnlyPolicy,
    Portfolio: ReadOnlyPolicy,
{
    type View = SearchPolicyView<Destroy, Portfolio>;

    fn view(&self) -> &Self::View {
        &self.view
    }
}

impl<Configuration, P, Destroy, Portfolio> PolicyState<Configuration, P>
    for SearchPolicyState<Destroy, Portfolio>
where
    P: Problem,
    Destroy: PolicyState<Configuration, P>,
    Portfolio: PolicyState<Configuration, P>,
{
    fn observe(&mut self, event: &LifecycleEventFor<Configuration, P>) {
        self.view.destroy.observe(event);
        self.view.portfolio.observe(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ValuePolicy<T>(T);

    impl<T> ReadOnlyPolicy for ValuePolicy<T> {
        type View = T;

        fn view(&self) -> &Self::View {
            &self.0
        }
    }

    #[test]
    fn root_view_projects_exact_children_and_state_recovers_them() {
        let state = SearchPolicyState::new(ValuePolicy(7_u16), ValuePolicy("portfolio"));
        assert_eq!(*state.view().destroy(), 7);
        assert_eq!(*state.view().portfolio(), "portfolio");

        let (destroy, portfolio) = state.into_parts();
        assert_eq!(destroy.0, 7);
        assert_eq!(portfolio.0, "portfolio");
    }
}

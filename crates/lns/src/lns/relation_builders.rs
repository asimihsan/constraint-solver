// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Validating builders for the relation shapes shared by LNS producers.

use std::{error::Error, fmt};

use crate::relation::{
    ChangedValue, OrderedValues, RelationEdge, RelationEdges, RelationEdgesError,
};
use crate::search::Problem;

use super::repair::RealizationFacts;

#[cfg(test)]
mod tests;

/// A complete-realization relation rejected with its recoverable owned domain.
///
/// This authority is deliberately not cloneable. Consuming [`Self::into_parts`]
/// returns the realized values that reached validation and the exact structural
/// cause; the authoritative requested domain remains borrowed by the caller.
///
/// ```compile_fail
/// use constraint_solver_lns::CompleteRealizationError;
/// fn cannot_clone(error: CompleteRealizationError<u8, u8>) {
///     let _copy = error.clone();
/// }
/// ```
#[derive(Debug, PartialEq, Eq)]
pub struct CompleteRealizationError<Req, Real> {
    realized: OrderedValues<Real>,
    cause: RelationEdgesError<Req, Real>,
}

impl<Req, Real> CompleteRealizationError<Req, Real> {
    /// Borrows the realized domain that reached relation validation.
    pub const fn realized(&self) -> &OrderedValues<Real> {
        &self.realized
    }

    /// Borrows the exact relation validation cause.
    pub const fn relation_error(&self) -> &RelationEdgesError<Req, Real> {
        &self.cause
    }

    /// Recovers the owned realized domain and exact cause.
    pub fn into_parts(self) -> (OrderedValues<Real>, RelationEdgesError<Req, Real>) {
        (self.realized, self.cause)
    }
}

impl<Req: fmt::Debug, Real: fmt::Debug> fmt::Display for CompleteRealizationError<Req, Real> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}

/// Result of building a complete requested-by-realized relation.
pub type CompleteRealizationResult<P> = Result<
    RealizationFacts<P>,
    CompleteRealizationError<<P as Problem>::RequestAtom, <P as Problem>::RealizedAtom>,
>;

impl<Req: fmt::Debug + 'static, Real: fmt::Debug + 'static> Error
    for CompleteRealizationError<Req, Real>
{
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.cause)
    }
}

/// Builds the complete requested-by-realized relation in requested-major order.
///
/// The caller owns the semantic request and realization domains. This helper
/// only assembles and validates the mechanical complete relation: for each
/// requested value in caller order, every realized value appears in caller
/// order. It neither reports phase work nor creates failures or permits.
pub fn bind_complete_realization<P: Problem>(
    requested: &OrderedValues<P::RequestAtom>,
    realized: OrderedValues<P::RealizedAtom>,
) -> CompleteRealizationResult<P> {
    build_complete_realization_with(
        requested,
        realized,
        |requested_values: &OrderedValues<P::RequestAtom>,
         realized_values: &OrderedValues<P::RealizedAtom>| {
            requested_values
                .iter()
                .flat_map(|request| {
                    realized_values
                        .iter()
                        .map(move |value| RelationEdge::new(request.clone(), value.clone()))
                })
                .collect()
        },
    )
}

fn build_complete_realization_with<P: Problem>(
    requested: &OrderedValues<P::RequestAtom>,
    realized: OrderedValues<P::RealizedAtom>,
    edges: impl FnOnce(
        &OrderedValues<P::RequestAtom>,
        &OrderedValues<P::RealizedAtom>,
    ) -> Vec<RelationEdge<P::RequestAtom, P::RealizedAtom>>,
) -> CompleteRealizationResult<P> {
    let submitted = edges(requested, &realized);
    match RelationEdges::try_new(submitted, requested, &realized) {
        Ok(requested_to_realized) => Ok(RealizationFacts {
            realized,
            requested_to_realized,
        }),
        Err(cause) => Err(CompleteRealizationError { realized, cause }),
    }
}

/// Valid changed values plus their exact mapping into a realized domain.
pub type RelatedChanges<Dec, Val, Real> = (
    OrderedValues<ChangedValue<Dec, Val>>,
    RelationEdges<ChangedValue<Dec, Val>, Real>,
);

/// Owned changed values recovered with their exact relation validation error.
pub type RejectedChanges<Dec, Val, Real> = (
    OrderedValues<ChangedValue<Dec, Val>>,
    RelationEdgesError<ChangedValue<Dec, Val>, Real>,
);

/// Result of relating changed values to one realized value each.
pub type RelatedChangesResult<Dec, Val, Real> =
    Result<RelatedChanges<Dec, Val, Real>, RelateChangesError<Dec, Val, Real>>;

/// A changed relation rejected with its recoverable owned changed domain.
///
/// The exact realized domain remains borrowed by the caller. This error is
/// deliberately not cloneable so recovery transfers, rather than duplicates,
/// the submitted changed-value authority.
///
/// ```compile_fail
/// use constraint_solver_lns::RelateChangesError;
/// fn cannot_clone(error: RelateChangesError<u8, u8, u8>) {
///     let _copy = error.clone();
/// }
/// ```
#[derive(Debug, PartialEq, Eq)]
pub struct RelateChangesError<Dec, Val, Real> {
    changed: OrderedValues<ChangedValue<Dec, Val>>,
    cause: RelationEdgesError<ChangedValue<Dec, Val>, Real>,
}

impl<Dec, Val, Real> RelateChangesError<Dec, Val, Real> {
    /// Borrows the changed domain that reached relation validation.
    pub const fn changed(&self) -> &OrderedValues<ChangedValue<Dec, Val>> {
        &self.changed
    }

    /// Borrows the exact relation validation cause.
    pub const fn relation_error(&self) -> &RelationEdgesError<ChangedValue<Dec, Val>, Real> {
        &self.cause
    }

    /// Recovers the owned changed domain and exact cause.
    pub fn into_parts(self) -> RejectedChanges<Dec, Val, Real> {
        (self.changed, self.cause)
    }
}

impl<Dec: fmt::Debug, Val: fmt::Debug, Real: fmt::Debug> fmt::Display
    for RelateChangesError<Dec, Val, Real>
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}

impl<Dec: fmt::Debug + 'static, Val: fmt::Debug + 'static, Real: fmt::Debug + 'static> Error
    for RelateChangesError<Dec, Val, Real>
{
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.cause)
    }
}

/// Relates every changed value, in retained order, to one realized value.
///
/// `realized_for` is the domain-owned semantic mapping. The helper owns only
/// mechanical edge construction and validation; it does not infer decision
/// identity, inspect state, report work, or assemble a receipt.
pub fn relate_changes<Dec, Val, Real>(
    changed: OrderedValues<ChangedValue<Dec, Val>>,
    realized: &OrderedValues<Real>,
    mut realized_for: impl FnMut(&ChangedValue<Dec, Val>) -> Real,
) -> RelatedChangesResult<Dec, Val, Real>
where
    Dec: Eq + Clone,
    Val: Eq + Clone,
    Real: Eq + Clone,
{
    let edges = changed
        .iter()
        .cloned()
        .map(|change| {
            let realized_value = realized_for(&change);
            RelationEdge::new(change, realized_value)
        })
        .collect();
    match RelationEdges::try_new(edges, &changed, realized) {
        Ok(changed_to_realized) => Ok((changed, changed_to_realized)),
        Err(cause) => Err(RelateChangesError { changed, cause }),
    }
}

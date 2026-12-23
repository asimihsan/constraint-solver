// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::fmt;

use super::{CandidateRelations, ChangedValue, OrderedValues, RelationEdges, RelationEdgesError};

/// The consumed relation prefix between a request and its realization.
///
/// A prefix is the live owner produced after realization. It retains each
/// requested value, realized value, and requested-to-realized edge exactly
/// once. It is deliberately not cloneable: completing it transfers those
/// domains into the resulting [`CandidateRelations`] rather than creating a
/// second authority.
///
/// Use [`Self::try_new`] at the realization boundary, then consume the prefix
/// with [`Self::complete`] after materialization has produced changed values.
/// The latter validates the changed relation and moves all prefix fields into
/// the completed aggregate.
///
/// ```compile_fail
/// # use constraint_solver_lns::{CandidateRelationsPrefix, ChangedValue, OrderedValues, RelationEdge, RelationEdges};
/// let requested = OrderedValues::try_new(vec![1_u8]).unwrap();
/// let realized = OrderedValues::try_new(vec![2_u8]).unwrap();
/// let edges = RelationEdges::try_new(
///     vec![RelationEdge::new(1_u8, 2_u8)],
///     &requested,
///     &realized,
/// ).unwrap();
/// let changed: OrderedValues<ChangedValue<u8, u8>> = OrderedValues::try_new(Vec::new()).unwrap();
/// let changed_edges: RelationEdges<ChangedValue<u8, u8>, u8> = RelationEdges::try_new(Vec::new(), &changed, &realized).unwrap();
/// let changed_again: OrderedValues<ChangedValue<u8, u8>> = OrderedValues::try_new(Vec::new()).unwrap();
/// let changed_edges_again: RelationEdges<ChangedValue<u8, u8>, u8> = RelationEdges::try_new(Vec::new(), &changed_again, &realized).unwrap();
/// let prefix = CandidateRelationsPrefix::try_new(requested, realized, edges).unwrap();
/// let _ = prefix.complete(changed, changed_edges);
/// let _ = prefix.complete(changed_again, changed_edges_again);
/// ```
///
/// ```compile_fail
/// use constraint_solver_lns::CandidateRelationsPrefix;
/// fn cannot_clone(prefix: CandidateRelationsPrefix<u8, u8>) {
///     let _ = prefix.clone();
/// }
/// ```
#[derive(Debug, PartialEq, Eq)]
pub struct CandidateRelationsPrefix<Req, Real> {
    requested: OrderedValues<Req>,
    realized: OrderedValues<Real>,
    requested_to_realized: RelationEdges<Req, Real>,
}

/// Result of consuming a live relation prefix at materialization.
///
/// Failed completion is boxed because it returns every reached domain and
/// submitted relation rather than discarding or duplicating those values.
pub type CandidateRelationsCompletionResult<Req, Real, Dec, Val> = Result<
    CandidateRelations<Req, Real, Dec, Val>,
    Box<CandidateRelationsCompletionError<Req, Real, Dec, Val>>,
>;

impl<Req: Eq + Clone, Real: Eq + Clone> CandidateRelationsPrefix<Req, Real> {
    /// Validates and owns the request-to-realization prefix.
    ///
    /// The ordered domains have already rejected duplicates at their own
    /// construction boundary. This method validates the exact edge operands
    /// against these domains and retains their caller-provided order.
    pub fn try_new(
        requested: OrderedValues<Req>,
        realized: OrderedValues<Real>,
        requested_to_realized: RelationEdges<Req, Real>,
    ) -> Result<Self, CandidateRelationsPrefixError<Req, Real>> {
        if let Err(cause) = requested_to_realized.validate_against(&requested, &realized) {
            return Err(CandidateRelationsPrefixError::RequestedRelation {
                requested,
                realized,
                requested_to_realized,
                cause,
            });
        }
        Ok(Self {
            requested,
            realized,
            requested_to_realized,
        })
    }

    /// Completes this prefix by consuming it at materialization.
    ///
    /// Changed values are retained in their supplied semantic order. Their
    /// exact edges are validated against the changed and realized domains;
    /// the already validated prefix domains are then moved, not copied, into
    /// the completed relation aggregate.
    pub fn complete<Dec: Eq + Clone, Val: Eq + Clone>(
        self,
        changed: OrderedValues<ChangedValue<Dec, Val>>,
        changed_to_realized: RelationEdges<ChangedValue<Dec, Val>, Real>,
    ) -> CandidateRelationsCompletionResult<Req, Real, Dec, Val> {
        if let Err(cause) = changed_to_realized.validate_against(&changed, &self.realized) {
            return Err(Box::new(
                CandidateRelationsCompletionError::ChangedRelation {
                    prefix: self,
                    changed,
                    changed_to_realized,
                    cause,
                },
            ));
        }
        let Self {
            requested,
            realized,
            requested_to_realized,
        } = self;
        Ok(CandidateRelations::from_validated_parts(
            requested,
            realized,
            changed,
            requested_to_realized,
            changed_to_realized,
        ))
    }

    /// Borrows the requested domain in semantic order.
    pub fn requested(&self) -> &OrderedValues<Req> {
        &self.requested
    }

    /// Borrows the realized domain in semantic order.
    pub fn realized(&self) -> &OrderedValues<Real> {
        &self.realized
    }

    /// Borrows the validated request-to-realization edges in semantic order.
    pub fn requested_to_realized(&self) -> &RelationEdges<Req, Real> {
        &self.requested_to_realized
    }

    /// Consumes the sole live prefix into its exact retained components.
    pub(crate) fn into_parts(
        self,
    ) -> (
        OrderedValues<Req>,
        OrderedValues<Real>,
        RelationEdges<Req, Real>,
    ) {
        (self.requested, self.realized, self.requested_to_realized)
    }
}

/// A malformed requested-to-realized prefix relation.
///
/// ```compile_fail
/// use constraint_solver_lns::CandidateRelationsPrefixError;
/// fn cannot_clone(error: CandidateRelationsPrefixError<u8, u8>) {
///     let _ = error.clone();
/// }
/// ```
#[derive(Debug, PartialEq, Eq)]
pub enum CandidateRelationsPrefixError<Req, Real> {
    /// A requested-to-realized edge has an invalid endpoint or is duplicated.
    RequestedRelation {
        /// The requested domain reached the validation boundary.
        requested: OrderedValues<Req>,
        /// The realized domain reached the validation boundary.
        realized: OrderedValues<Real>,
        /// The submitted requested-to-realized relation.
        requested_to_realized: RelationEdges<Req, Real>,
        /// The exact validation cause.
        cause: RelationEdgesError<Req, Real>,
    },
}

impl<Req: fmt::Debug, Real: fmt::Debug> fmt::Display for CandidateRelationsPrefixError<Req, Real> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RequestedRelation { cause, .. } => cause.fmt(f),
        }
    }
}

/// A changed relation rejected while completing a relation prefix.
///
/// The failed completion returns every reached input, including the original
/// non-cloneable prefix. Callers can inspect or correct the submitted relation
/// and retry completion without reconstructing the earlier realization.
///
/// ```compile_fail
/// use constraint_solver_lns::CandidateRelationsCompletionError;
/// fn cannot_clone(error: CandidateRelationsCompletionError<u8, u8, u8, u8>) {
///     let _ = error.clone();
/// }
/// ```
#[derive(Debug, PartialEq, Eq)]
pub enum CandidateRelationsCompletionError<Req, Real, Dec, Val> {
    /// The changed-to-realized endpoint set is malformed.
    ChangedRelation {
        /// The still-owned request/realization prefix.
        prefix: CandidateRelationsPrefix<Req, Real>,
        /// The changed domain submitted for completion.
        changed: OrderedValues<ChangedValue<Dec, Val>>,
        /// The submitted changed-to-realized relation.
        changed_to_realized: RelationEdges<ChangedValue<Dec, Val>, Real>,
        /// The exact validation cause.
        cause: RelationEdgesError<ChangedValue<Dec, Val>, Real>,
    },
}

impl<Req: fmt::Debug, Real: fmt::Debug, Dec: fmt::Debug, Val: fmt::Debug> fmt::Display
    for CandidateRelationsCompletionError<Req, Real, Dec, Val>
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ChangedRelation { cause, .. } => cause.fmt(f),
        }
    }
}

impl<
    Req: fmt::Debug + 'static,
    Real: fmt::Debug + 'static,
    Dec: fmt::Debug + 'static,
    Val: fmt::Debug + 'static,
> std::error::Error for CandidateRelationsCompletionError<Req, Real, Dec, Val>
{
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ChangedRelation { cause, .. } => Some(cause),
        }
    }
}

impl<Req: fmt::Debug + 'static, Real: fmt::Debug + 'static> std::error::Error
    for CandidateRelationsPrefixError<Req, Real>
{
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::RequestedRelation { cause, .. } => Some(cause),
        }
    }
}

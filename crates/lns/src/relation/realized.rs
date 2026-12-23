// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::fmt;

use super::{ChangedValue, OrderedValues, RelationEdges, RelationEdgesError};

/// The one owner of requested, realized, changed, and their endpoint edges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateRelations<Req, Real, Dec, Val> {
    requested: OrderedValues<Req>,
    realized: OrderedValues<Real>,
    changed: OrderedValues<ChangedValue<Dec, Val>>,
    requested_to_realized: RelationEdges<Req, Real>,
    changed_to_realized: RelationEdges<ChangedValue<Dec, Val>, Real>,
}

impl<Req: Eq + Clone, Real: Eq + Clone, Dec: Eq + Clone, Val: Eq + Clone>
    CandidateRelations<Req, Real, Dec, Val>
{
    /// Validates all domains and exact endpoint relations once.
    pub fn try_new(
        requested: OrderedValues<Req>,
        realized: OrderedValues<Real>,
        changed: OrderedValues<ChangedValue<Dec, Val>>,
        requested_to_realized: RelationEdges<Req, Real>,
        changed_to_realized: RelationEdges<ChangedValue<Dec, Val>, Real>,
    ) -> Result<Self, CandidateRelationsError<Req, Real, Dec, Val>> {
        requested_to_realized
            .validate_against(&requested, &realized)
            .map_err(CandidateRelationsError::RequestedRelation)?;
        changed_to_realized
            .validate_against(&changed, &realized)
            .map_err(CandidateRelationsError::ChangedRelation)?;
        Ok(Self::from_validated_parts(
            requested,
            realized,
            changed,
            requested_to_realized,
            changed_to_realized,
        ))
    }

    pub(super) fn from_validated_parts(
        requested: OrderedValues<Req>,
        realized: OrderedValues<Real>,
        changed: OrderedValues<ChangedValue<Dec, Val>>,
        requested_to_realized: RelationEdges<Req, Real>,
        changed_to_realized: RelationEdges<ChangedValue<Dec, Val>, Real>,
    ) -> Self {
        Self {
            requested,
            realized,
            changed,
            requested_to_realized,
            changed_to_realized,
        }
    }

    /// Borrows the requested domain.
    pub fn requested(&self) -> &OrderedValues<Req> {
        &self.requested
    }

    /// Borrows the realized domain.
    pub fn realized(&self) -> &OrderedValues<Real> {
        &self.realized
    }

    /// Borrows the changed domain.
    pub fn changed(&self) -> &OrderedValues<ChangedValue<Dec, Val>> {
        &self.changed
    }

    /// Borrows requested-to-realized edges.
    pub fn requested_to_realized(&self) -> &RelationEdges<Req, Real> {
        &self.requested_to_realized
    }

    /// Borrows changed-to-realized edges.
    pub fn changed_to_realized(&self) -> &RelationEdges<ChangedValue<Dec, Val>, Real> {
        &self.changed_to_realized
    }
}

/// A relation validation failure, retained with the exact relation operand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CandidateRelationsError<Req, Real, Dec, Val> {
    /// The requested-to-realized endpoint set is malformed.
    RequestedRelation(RelationEdgesError<Req, Real>),
    /// The changed-to-realized relation has a malformed endpoint set.
    ChangedRelation(RelationEdgesError<ChangedValue<Dec, Val>, Real>),
}

impl<Req: fmt::Debug, Real: fmt::Debug, Dec: fmt::Debug, Val: fmt::Debug> fmt::Display
    for CandidateRelationsError<Req, Real, Dec, Val>
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RequestedRelation(error) => error.fmt(f),
            Self::ChangedRelation(error) => error.fmt(f),
        }
    }
}

impl<
    Req: fmt::Debug + 'static,
    Real: fmt::Debug + 'static,
    Dec: fmt::Debug + 'static,
    Val: fmt::Debug + 'static,
> std::error::Error for CandidateRelationsError<Req, Real, Dec, Val>
{
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::RequestedRelation(error) => Some(error),
            Self::ChangedRelation(error) => Some(error),
        }
    }
}

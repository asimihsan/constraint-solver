// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Selector policy dispatch for registered conflict-bearing workloads.
//!
//! The command descriptor names a policy, while this module owns the concrete
//! generic dispatch required by the LNS kernel. Keeping the dispatch here
//! prevents the workload executor from acquiring one branch per policy and
//! keeps every policy's algorithm in the LNS crate.

use std::num::NonZeroU64;

use constraint_solver_lns::{
    ConflictEvaluation, ConflictWalk, ConflictWalkWorkspace, ConflictedK, DestroySize,
    DeterministicRng, EvaluatedState, IncidenceWeighted, IncidenceWeightedWorkspace,
    LegalVariables, RandomK, RelatedVariables, RelatedWalk, RelatedWalkWorkspace, SelectFreed,
    VariableId,
};
use serde::{Deserialize, Serialize};

use super::WorkloadError;

/// A registered destroy policy for conflict-bearing related-variable problems.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum LnsSelector {
    /// Uniform sampling over all legal variables.
    RandomK,
    /// Uniform sampling over currently conflicted variables.
    ConflictedK,
    /// Incidence-weighted sampling with the MAPF-LNS2 floor of one.
    IncidenceWeighted,
    /// A walk over the current violated-conflict graph.
    ConflictWalk,
    /// A hybrid walk over static related-variable structure.
    RelatedWalk,
}

impl LnsSelector {
    /// Stable command-line and manifest name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::RandomK => "random-k",
            Self::ConflictedK => "conflicted-k",
            Self::IncidenceWeighted => "incidence-weighted",
            Self::ConflictWalk => "conflict-walk",
            Self::RelatedWalk => "related-walk",
        }
    }

    /// Parses a registered selector name.
    pub fn parse(value: &str) -> Result<Self, WorkloadError> {
        match value {
            "random-k" => Ok(Self::RandomK),
            "conflicted-k" => Ok(Self::ConflictedK),
            "incidence-weighted" => Ok(Self::IncidenceWeighted),
            "conflict-walk" => Ok(Self::ConflictWalk),
            "related-walk" => Ok(Self::RelatedWalk),
            _ => Err(WorkloadError::InvalidArgument {
                name: "selector",
                value: value.to_owned(),
            }),
        }
    }
}

/// Run-local storage for every registered policy.
///
/// The superset is deliberately a struct rather than an untyped scratch bag:
/// each dispatch arm can only borrow the workspace belonging to its policy.
#[derive(Debug, Default)]
pub struct LnsSelectorWorkspace {
    random_k: (),
    conflicted_k: (),
    incidence_weighted: IncidenceWeightedWorkspace,
    conflict_walk: ConflictWalkWorkspace,
    related_walk: RelatedWalkWorkspace,
}

const fn incidence_weighted() -> IncidenceWeighted {
    IncidenceWeighted::with_floor(NonZeroU64::MIN)
}

impl<P, V, Q> SelectFreed<P> for LnsSelector
where
    P: RelatedVariables<State = Vec<V>, Evaluation = ConflictEvaluation<Q>, Quality = Q>,
    Q: Copy + Ord,
{
    type Workspace = LnsSelectorWorkspace;

    fn select(
        &self,
        problem: &P,
        current: &EvaluatedState<P>,
        legal: LegalVariables<'_>,
        destroy: DestroySize,
        rng: &mut DeterministicRng,
        workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        match self {
            Self::RandomK => RandomK.select(
                problem,
                current,
                legal,
                destroy,
                rng,
                &mut workspace.random_k,
                selected,
            ),
            Self::ConflictedK => ConflictedK.select(
                problem,
                current,
                legal,
                destroy,
                rng,
                &mut workspace.conflicted_k,
                selected,
            ),
            Self::IncidenceWeighted => incidence_weighted().select(
                problem,
                current,
                legal,
                destroy,
                rng,
                &mut workspace.incidence_weighted,
                selected,
            ),
            Self::ConflictWalk => ConflictWalk.select(
                problem,
                current,
                legal,
                destroy,
                rng,
                &mut workspace.conflict_walk,
                selected,
            ),
            Self::RelatedWalk => RelatedWalk.select(
                problem,
                current,
                legal,
                destroy,
                rng,
                &mut workspace.related_walk,
                selected,
            ),
        }
    }
}

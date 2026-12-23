// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Serializable freed-variable policies and their private runtime dispatch.

use std::num::NonZeroU64;

use constraint_solver_lns::{
    ConflictWalk, ConflictWalkWorkspace, CspProblem, DestroySize, DeterministicRng, EvaluatedState,
    IncidenceWeighted, IncidenceWeightedWorkspace, LegalVariables, RelatedWalk,
    RelatedWalkWorkspace, SelectFreed, VariableId,
};
use serde::{Deserialize, Serialize};

/// The freed-variable rule as readable, serializable data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum FreedConfig {
    /// A uniform sample over every declared variable.
    RandomK,
    /// A uniform sample over the currently conflicted variables.
    ConflictedK,
    /// Samples every variable with mass `conflict incidence + floor`.
    IncidenceWeighted {
        /// Positive mass carried by every variable, including unconflicted ones.
        floor: NonZeroU64,
    },
    /// Walks one connected component of the current violated-conflict graph.
    ConflictWalk,
    /// Mixes uniform exploration with arity-discounted static relationships.
    RelatedWalk,
}

impl FreedConfig {
    pub(crate) const fn to_selection(self) -> ConfiguredSelection {
        match self {
            Self::RandomK => {
                ConfiguredSelection::IncidenceWeighted(IncidenceWeighted::random_k_corner())
            }
            Self::ConflictedK => {
                ConfiguredSelection::IncidenceWeighted(IncidenceWeighted::conflicted_k_corner())
            }
            Self::IncidenceWeighted { floor } => {
                ConfiguredSelection::IncidenceWeighted(IncidenceWeighted::with_floor(floor))
            }
            Self::ConflictWalk => ConfiguredSelection::ConflictWalk(ConflictWalk),
            Self::RelatedWalk => ConfiguredSelection::RelatedWalk(RelatedWalk),
        }
    }
}

#[expect(
    clippy::redundant_pub_crate,
    reason = "the parent module receives this private-module runtime selector"
)]
pub(crate) enum ConfiguredSelection {
    IncidenceWeighted(IncidenceWeighted),
    ConflictWalk(ConflictWalk),
    RelatedWalk(RelatedWalk),
}

impl<V: Copy + Eq, Q: Copy + Ord> SelectFreed<CspProblem<V, Q>> for ConfiguredSelection {
    type Workspace = ConfiguredSelectionWorkspace;

    fn new_workspace(&self) -> Self::Workspace {
        match self {
            Self::IncidenceWeighted(_) => ConfiguredSelectionWorkspace::IncidenceWeighted(
                IncidenceWeightedWorkspace::default(),
            ),
            Self::ConflictWalk(_) => {
                ConfiguredSelectionWorkspace::ConflictWalk(ConflictWalkWorkspace::default())
            }
            Self::RelatedWalk(_) => {
                ConfiguredSelectionWorkspace::RelatedWalk(RelatedWalkWorkspace::default())
            }
        }
    }

    fn select(
        &self,
        problem: &CspProblem<V, Q>,
        current: &EvaluatedState<CspProblem<V, Q>>,
        legal: LegalVariables<'_>,
        destroy: DestroySize,
        rng: &mut DeterministicRng,
        workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        assert!(
            self.workspace_matches(workspace),
            "configured selector and its private workspace must stay paired"
        );
        match (self, workspace) {
            (
                Self::IncidenceWeighted(selector),
                ConfiguredSelectionWorkspace::IncidenceWeighted(incidence_workspace),
            ) => {
                selector.select(
                    problem,
                    current,
                    legal,
                    destroy,
                    rng,
                    incidence_workspace,
                    selected,
                );
            }
            (
                Self::ConflictWalk(selector),
                ConfiguredSelectionWorkspace::ConflictWalk(conflict_workspace),
            ) => {
                selector.select(
                    problem,
                    current,
                    legal,
                    destroy,
                    rng,
                    conflict_workspace,
                    selected,
                );
            }
            (
                Self::RelatedWalk(selector),
                ConfiguredSelectionWorkspace::RelatedWalk(related_workspace),
            ) => {
                selector.select(
                    problem,
                    current,
                    legal,
                    destroy,
                    rng,
                    related_workspace,
                    selected,
                );
            }
            _ => (),
        }
    }
}

impl ConfiguredSelection {
    fn workspace_matches(&self, workspace: &ConfiguredSelectionWorkspace) -> bool {
        matches!(
            (self, workspace),
            (
                Self::IncidenceWeighted(_),
                ConfiguredSelectionWorkspace::IncidenceWeighted(_)
            ) | (
                Self::ConflictWalk(_),
                ConfiguredSelectionWorkspace::ConflictWalk(_)
            ) | (
                Self::RelatedWalk(_),
                ConfiguredSelectionWorkspace::RelatedWalk(_)
            )
        )
    }
}

#[derive(Debug)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "the crate-visible runtime selector exposes its associated workspace to the parent module"
)]
pub(crate) enum ConfiguredSelectionWorkspace {
    IncidenceWeighted(IncidenceWeightedWorkspace),
    ConflictWalk(ConflictWalkWorkspace),
    RelatedWalk(RelatedWalkWorkspace),
}

impl Default for ConfiguredSelectionWorkspace {
    fn default() -> Self {
        Self::IncidenceWeighted(IncidenceWeightedWorkspace::default())
    }
}

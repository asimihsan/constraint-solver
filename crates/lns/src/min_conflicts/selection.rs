// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://www.mozilla.org/MPL/.
//
// SPDX-License-Identifier: MPL-2.0

//! Variable-selection policies for min-conflicts destroy/repair moves.

mod conflict_walk;
mod incidence_weighted;
mod related_walk;

pub use conflict_walk::ConflictWalk;
pub use conflict_walk::ConflictWalkWorkspace;
pub use incidence_weighted::IncidenceWeighted;
pub use incidence_weighted::IncidenceWeightedWorkspace;
pub use related_walk::RelatedWalk;
pub use related_walk::RelatedWalkWorkspace;

use deterministic_rng::{DeterministicRng, ReservoirSampleExt as _};

use crate::conflict::{ConflictEvaluation, VariableId};
use crate::lns::DestroySize;
use crate::search::{EvaluatedState, Problem};
use crate::variable_selection::LegalVariables;

/// Selects the variables a min-conflicts repair frees before reassignment.
///
/// Implementations fill the empty `selected` buffer with identifiers in repair
/// order, using the immutable `legal` view as the authoritative domain. They
/// add no more than `min(destroy, legal.len())` identifiers, and every
/// identifier must be distinct and address the current state. The repair
/// validates that contract before it mutates a candidate state or performs a
/// counting probe. Run-local buffers and cursors belong in
/// [`SelectFreed::Workspace`]. A selector that needs adaptive execution state
/// keeps it in that explicit workspace; selection otherwise mutates only the
/// supplied RNG stream, workspace, and output buffer.
pub trait SelectFreed<P: Problem> {
    /// Run-local execution state reused across selections.
    type Workspace: Default;

    /// Creates one selector execution workspace. Composite selectors override
    /// this factory when their nested workspace is configuration-dependent.
    fn new_workspace(&self) -> Self::Workspace {
        Self::Workspace::default()
    }

    /// Fills this move's freed variables in repair order.
    #[expect(
        clippy::too_many_arguments,
        reason = "selection explicitly carries the problem, evaluated state, immutable legal authority, destroy size, RNG, and reusable output"
    )]
    fn select(
        &self,
        problem: &P,
        current: &EvaluatedState<P>,
        legal: LegalVariables<'_>,
        destroy: DestroySize,
        rng: &mut DeterministicRng,
        workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    );
}

/// Uniformly samples up to `destroy` variables from the current state.
///
/// It uses the repository's reusable reservoir operation; sample output order
/// and RNG consumption are part of its replay contract.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RandomK;

impl<P: Problem> SelectFreed<P> for RandomK {
    type Workspace = ();

    fn select(
        &self,
        _problem: &P,
        _current: &EvaluatedState<P>,
        legal: LegalVariables<'_>,
        destroy: DestroySize,
        rng: &mut DeterministicRng,
        _workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        let amount = destroy.get().min(legal.len());
        legal.iter().reservoir_sample_into(rng, amount, selected);
    }
}

/// Uniformly samples up to `destroy` variables currently named by conflicts.
///
/// The conflicted pool is produced in ascending variable-id order. On a
/// conflict-free state this selects nothing; the repair reports a transient
/// pass because another draw may encounter conflicts. Pool order, sample
/// output order, and RNG consumption are part of its replay contract.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ConflictedK;

impl<P> SelectFreed<P> for ConflictedK
where
    P: Problem<Evaluation = ConflictEvaluation<<P as Problem>::Quality>>,
{
    type Workspace = ();

    fn select(
        &self,
        _problem: &P,
        current: &EvaluatedState<P>,
        legal: LegalVariables<'_>,
        destroy: DestroySize,
        rng: &mut DeterministicRng,
        _workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        let amount = destroy.get();
        current
            .evaluation()
            .conflicts()
            .variables_in_conflict()
            .filter(|variable| legal.contains(variable))
            .reservoir_sample_into(rng, amount, selected);
    }
}

// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Resumable canonical traversal for the component prefix study.

use std::num::NonZeroUsize;

use constraint_solver_model::{
    CandidateSelectionContradictionRetention, CandidateSelectionPoolPolicy,
    CandidateSelectionSearchWork,
};

use super::super::{Propagation, SearchWorkspace, prepare_workspace};
use super::{SearchFailure, SearchTerminal, TraversalMode, TraversalStep};
use crate::{
    InferencePolicy, LearnedNogoodPolicy, PrepareOutcome, PreparedConflictGraph,
    engine::{AdmittedBudget, SearchOptions},
};

pub(crate) struct ComponentCursor {
    graph: PreparedConflictGraph,
    workspace: SearchWorkspace,
    next: Option<TraversalMode>,
}

impl ComponentCursor {
    pub(crate) fn new(prepared: PrepareOutcome) -> Result<Self, SearchTerminal> {
        let (graph, admitted) = match prepared {
            PrepareOutcome::Ready(graph) => (graph, true),
            PrepareOutcome::Infeasible(graph) => (graph, false),
        };
        let options = SearchOptions::new(
            AdmittedBudget::Unbounded,
            NonZeroUsize::MIN,
            InferencePolicy::SingletonClosure,
            LearnedNogoodPolicy::DEFAULT,
            CandidateSelectionContradictionRetention::FirstObserved,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        );
        let mut workspace = prepare_workspace(&graph, options);
        let next = if admitted {
            match workspace
                .propagate(&graph, None)
                .map_err(SearchTerminal::Failed)?
            {
                Propagation::Feasible => Some(TraversalMode::DescendFrom(0)),
                Propagation::Infeasible => None,
                Propagation::Stop(terminal) => return Err(terminal),
            }
        } else {
            None
        };
        Ok(Self {
            graph,
            workspace,
            next,
        })
    }

    pub(crate) fn next_leaf(&mut self) -> Result<Option<Vec<usize>>, SearchTerminal> {
        while let Some(mode) = self.next.take() {
            let step = match mode {
                TraversalMode::DescendFrom(start) => {
                    let Some(decision) = self
                        .workspace
                        .descend_to_decision(&self.graph, start)
                        .map_err(SearchTerminal::Failed)?
                    else {
                        let leaf = self
                            .workspace
                            .visited_selection(&self.graph)
                            .map_err(SearchTerminal::Failed)?;
                        self.next = Some(TraversalMode::Advance);
                        let ranks = leaf
                            .into_iter()
                            .map(|candidate| {
                                self.workspace.stable_candidate_rank[candidate.global_index()]
                            })
                            .collect();
                        return Ok(Some(ranks));
                    };
                    TraversalStep::Continue(decision)
                }
                TraversalMode::Advance => self
                    .workspace
                    .advance(&self.graph)
                    .map_err(SearchTerminal::Failed)?,
            };
            match step {
                TraversalStep::Continue(next) => self.next = Some(next),
                TraversalStep::Terminal(SearchTerminal::Exhausted) => return Ok(None),
                TraversalStep::Terminal(terminal) => return Err(terminal),
            }
        }
        Ok(None)
    }

    pub(crate) fn finish(mut self) -> Result<CandidateSelectionSearchWork, SearchFailure> {
        self.workspace.restore_branches()?;
        Ok(self.workspace.state.work)
    }
}

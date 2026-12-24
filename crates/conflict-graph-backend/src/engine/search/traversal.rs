// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Explicit depth-first traversal frames for conflict-graph search.

use constraint_solver_model::{
    CandidateSelectionSearchWorkCounter, SearchCycleKind,
    candidate_selection::backend_index::{CandidateKey, ItemKey},
};

use super::super::SearchInvariant;
use super::ranking::{RankedSelection, stable_assignment_key};
use super::{CanonicalGoal, SearchFailure, SearchTerminal, SearchWorkspace};
#[cfg(feature = "search-study")]
#[path = "traversal/component_cursor.rs"]
mod component_cursor;
#[cfg(feature = "search-study")]
pub(crate) use component_cursor::ComponentCursor;

use crate::{
    preparation::PreparedConflictGraph,
    state::{DomainState, DomainStateKind, StateMark},
};

#[derive(Debug)]
pub(super) struct DecisionFrame {
    item: ItemKey,
    candidates: Vec<CandidateKey>,
    next_candidate: usize,
    next_depth: usize,
    branch: BranchLifecycle,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BranchLifecycle {
    Ready { state_mark: StateMark },
    Active { state_mark: StateMark },
}

impl BranchLifecycle {
    const fn activate(self) -> Self {
        match self {
            Self::Ready { state_mark } | Self::Active { state_mark } => Self::Active { state_mark },
        }
    }

    const fn active_mark(self) -> Option<StateMark> {
        match self {
            Self::Ready { .. } => None,
            Self::Active { state_mark } => Some(state_mark),
        }
    }

    const fn close(self) -> Self {
        match self {
            Self::Ready { state_mark } | Self::Active { state_mark } => Self::Ready { state_mark },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TraversalMode {
    DescendFrom(usize),
    Advance,
}

pub(super) enum TraversalStep {
    Continue(TraversalMode),
    Terminal(SearchTerminal),
}

impl SearchWorkspace {
    pub(super) fn run(&mut self, graph: &PreparedConflictGraph) -> SearchTerminal {
        let mut mode = TraversalMode::DescendFrom(0);
        loop {
            let step = match mode {
                TraversalMode::DescendFrom(start) => self.descend(graph, start),
                TraversalMode::Advance => self.advance(graph),
            };
            match step {
                Ok(TraversalStep::Continue(next)) => mode = next,
                Ok(TraversalStep::Terminal(terminal)) => return self.finish(terminal),
                Err(failure) => return self.finish(SearchTerminal::Failed(failure)),
            }
        }
    }

    fn descend(
        &mut self,
        graph: &PreparedConflictGraph,
        start: usize,
    ) -> Result<TraversalStep, SearchFailure> {
        self.descend_to_decision(graph, start)?.map_or_else(
            || self.visit_leaf(graph),
            |mode| Ok(TraversalStep::Continue(mode)),
        )
    }

    fn descend_to_decision(
        &mut self,
        graph: &PreparedConflictGraph,
        start: usize,
    ) -> Result<Option<TraversalMode>, SearchFailure> {
        #[cfg(feature = "search-study")]
        let next = if let Some(study) = self.branching_study.as_mut()
            && study.is_dynamic()
        {
            // Dynamic choices can leave earlier canonical items open.
            study.select(graph, &self.state)
        } else {
            self.next_canonical_decision(graph, start)
        };
        #[cfg(not(feature = "search-study"))]
        let next = self.next_canonical_decision(graph, start);
        let Some((position, item)) = next else {
            return Ok(None);
        };
        #[cfg(feature = "search-study")]
        if self.prune_by_rank_bound(graph)? {
            return Ok(Some(TraversalMode::Advance));
        }
        #[cfg(all(test, feature = "search-study"))]
        if let Some(study) = self.branching_study.as_mut() {
            study.record_decision(graph, item);
        }
        self.add_work(CandidateSelectionSearchWorkCounter::Decisions, 1)?;
        self.frames.push(DecisionFrame {
            item,
            candidates: graph.index.canonical_candidate_keys_for_item(item).to_vec(),
            next_candidate: 0,
            next_depth: position + 1,
            branch: BranchLifecycle::Ready {
                state_mark: self
                    .state
                    .mark()
                    .map_err(SearchFailure::RestorationFailure)?,
            },
        });
        Ok(Some(TraversalMode::Advance))
    }

    fn next_canonical_decision(
        &self,
        graph: &PreparedConflictGraph,
        start: usize,
    ) -> Option<(usize, ItemKey)> {
        graph
            .item_order
            .iter()
            .copied()
            .enumerate()
            .skip(start)
            .find(|(_position, item)| {
                self.state.domain(item.index()).kind() == DomainStateKind::Open
            })
    }

    fn advance(&mut self, graph: &PreparedConflictGraph) -> Result<TraversalStep, SearchFailure> {
        let Some(frame_index) = self.frames.len().checked_sub(1) else {
            return Ok(TraversalStep::Terminal(SearchTerminal::Exhausted));
        };
        self.close_active_branch(frame_index)?;
        let Some((item, candidate, next_depth)) = self.next_candidate(frame_index)? else {
            self.frames.pop();
            return Ok(TraversalStep::Continue(TraversalMode::Advance));
        };
        if let Some(stop) = self.poll_cycle(SearchCycleKind::Branching)? {
            return Ok(TraversalStep::Terminal(SearchTerminal::BudgetExhausted(
                stop,
            )));
        }
        self.add_work(CandidateSelectionSearchWorkCounter::CandidateTrials, 1)?;
        let ordinal = candidate.index();
        let siblings = graph.index.candidate_keys_for_item(item).iter().copied();
        self.state.begin_decision(candidate, siblings);
        if let Some(change) = self
            .state
            .replace_domain(item.index(), DomainState::pending(ordinal))
        {
            self.state.schedule_singleton(&change);
        }
        self.frames[frame_index].branch = self.frames[frame_index].branch.activate();
        match self.propagate(graph, Some(item))? {
            super::Propagation::Feasible => Ok(TraversalStep::Continue(
                TraversalMode::DescendFrom(next_depth),
            )),
            super::Propagation::Infeasible => {
                #[cfg(feature = "search-study")]
                if let Some(study) = self.branching_study.as_mut() {
                    study.record_failed_trial(self.stable_item_rank[item.index()]);
                }
                Ok(TraversalStep::Continue(TraversalMode::Advance))
            }
            super::Propagation::Stop(terminal) => Ok(TraversalStep::Terminal(terminal)),
        }
    }

    /// Yields the next candidate this frame should try.
    ///
    /// A candidate is skipped when the domain no longer holds it and — this
    /// is where a learned clause is applied — when a retained clause refutes
    /// it under the current partial assignment. The filter deletes only
    /// provably solution-free branches, mutates no domain, and appends
    /// nothing to the logical trail, so the sealed contradiction chain stays
    /// a derivation over authored transitions alone.
    fn next_candidate(
        &mut self,
        frame_index: usize,
    ) -> Result<Option<(ItemKey, CandidateKey, usize)>, SearchFailure> {
        loop {
            let frame = &mut self.frames[frame_index];
            let Some(candidate) = frame.candidates.get(frame.next_candidate).copied() else {
                return Ok(None);
            };
            frame.next_candidate = frame.next_candidate.checked_add(1).ok_or_else(|| {
                SearchFailure::CounterOverflow(
                    constraint_solver_model::CandidateSelectionSearchWorkError {
                        counter: CandidateSelectionSearchWorkCounter::CandidateTrials,
                        current: u64::try_from(frame.next_candidate).unwrap_or(u64::MAX),
                        increment: 1,
                    },
                )
            })?;
            let item = frame.item;
            let next_depth = frame.next_depth;
            if !self
                .state
                .domain(item.index())
                .mask()
                .contains(candidate.index())
            {
                continue;
            }
            if self.learning.refutes(candidate, self.state.domains()) {
                self.learning.observe_prune();
                continue;
            }
            return Ok(Some((item, candidate, next_depth)));
        }
    }

    fn close_active_branch(&mut self, frame_index: usize) -> Result<(), SearchFailure> {
        if let Some(mark) = self.frames[frame_index].branch.active_mark() {
            self.state
                .restore(mark)
                .map_err(SearchFailure::RestorationFailure)?;
            self.frames[frame_index].branch = self.frames[frame_index].branch.close();
            self.add_work(CandidateSelectionSearchWorkCounter::Backtracks, 1)?;
        }
        Ok(())
    }

    fn finish(&mut self, terminal: SearchTerminal) -> SearchTerminal {
        match self.restore_branches() {
            Ok(()) => terminal,
            Err(failure) => SearchTerminal::Failed(failure),
        }
    }

    fn restore_branches(&mut self) -> Result<(), SearchFailure> {
        for frame_index in (0..self.frames.len()).rev() {
            self.close_active_branch(frame_index)?;
        }
        Ok(())
    }

    fn visit_leaf(
        &mut self,
        graph: &PreparedConflictGraph,
    ) -> Result<TraversalStep, SearchFailure> {
        if let Some(stop) = self
            .budget
            .completed_assignment_stop(self.state.work.completed_assignments)
        {
            return Ok(TraversalStep::Terminal(SearchTerminal::BudgetExhausted(
                stop,
            )));
        }
        let selected = self.visited_selection(graph)?;
        self.observed_solutions = self.observed_solutions.checked_add(1).ok_or_else(|| {
            SearchFailure::CounterOverflow(
                constraint_solver_model::CandidateSelectionSearchWorkError {
                    counter: CandidateSelectionSearchWorkCounter::CompletedAssignments,
                    current: u64::try_from(self.observed_solutions).unwrap_or(u64::MAX),
                    increment: 1,
                },
            )
        })?;
        let evaluation = graph
            .index
            .dense_objective_score(
                &selected,
                &mut self.selected_membership,
                &mut self.membership_generation,
                &mut self.active_tuple_indices,
            )
            .map_err(|error| SearchFailure::ScoreValidation(error.validation_cause().clone()))?;
        #[cfg(feature = "search-study")]
        if self.observed_solutions == 1
            && let Some(study) = self.branching_study.as_mut()
        {
            study.record_first_leaf(graph, &evaluation, &self.state.work);
        }
        #[cfg(all(test, feature = "search-study"))]
        if let Some(study) = self.branching_study.as_mut() {
            study.record_leaf(graph, &evaluation);
        }
        let stable_key = stable_assignment_key(
            &selected,
            &self.stable_item_rank,
            &self.stable_candidate_rank,
        );
        self.selected_choices.clear();
        self.selected_choices.extend(
            selected
                .iter()
                .map(|candidate| (candidate.item().index(), candidate.index())),
        );
        self.ranked
            .offer_lazy(RankedSelection::lazy(
                evaluation,
                stable_key,
                &self.selected_choices,
            ))
            .map_err(SearchFailure::PoolRetention)?;
        let step = match self.canonical_goal {
            Some(CanonicalGoal::First) => TraversalStep::Terminal(SearchTerminal::GoalSatisfied),
            Some(CanonicalGoal::PrefixWithRemainder(retain))
                if self.observed_solutions > retain.get() =>
            {
                TraversalStep::Terminal(SearchTerminal::MoreSolutionsExist)
            }
            Some(CanonicalGoal::PrefixWithRemainder(_)) | None => {
                TraversalStep::Continue(TraversalMode::Advance)
            }
        };
        Ok(step)
    }

    fn visited_selection(
        &mut self,
        graph: &PreparedConflictGraph,
    ) -> Result<Vec<CandidateKey>, SearchFailure> {
        let mut selected = Vec::with_capacity(graph.item_order.len());
        for item in graph.item_order.iter().copied() {
            let ordinal = self.state.domain(item.index()).singleton().ok_or_else(|| {
                SearchFailure::InvariantViolation(SearchInvariant::MissingSingleton {
                    item: item.index(),
                })
            })?;
            let candidate = graph.index.candidate_key_at(item, ordinal).ok_or_else(|| {
                SearchFailure::InvariantViolation(SearchInvariant::MissingCandidate {
                    item: item.index(),
                    ordinal,
                })
            })?;
            selected.push(candidate);
        }
        self.add_work(CandidateSelectionSearchWorkCounter::CompletedAssignments, 1)?;
        Ok(selected)
    }
}

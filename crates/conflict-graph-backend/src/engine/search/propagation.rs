// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Singleton propagation over the prepared directed conflict arcs.

use std::collections::VecDeque;

use constraint_solver_model::{
    CandidateSelectionSearchWorkCounter, SearchCycleKind,
    candidate_selection::backend_index::{CandidateKey, ItemKey},
};

use super::super::SearchInvariant;
use super::{Propagation, SearchFailure, SearchWorkspace};
use crate::{
    backend::InferencePolicy,
    domain_mask::DomainMask,
    preparation::{NeighborMask, PreparedConflictGraph},
    state::{DomainState, DomainStateKind},
};

pub(super) struct ArcAgenda {
    queue: VecDeque<usize>,
    queued: Vec<bool>,
}

impl ArcAgenda {
    pub(super) fn new(arc_count: usize) -> Self {
        Self {
            queue: VecDeque::new(),
            queued: vec![false; arc_count],
        }
    }

    pub(super) fn enqueue(
        &mut self,
        search: &mut SearchWorkspace,
        arc: usize,
    ) -> Result<(), SearchFailure> {
        let Some(is_queued) = self.queued.get_mut(arc) else {
            return Err(SearchFailure::InvariantViolation(
                SearchInvariant::MissingArc { arc },
            ));
        };
        if *is_queued {
            return Ok(());
        }
        *is_queued = true;
        self.queue.push_back(arc);
        search.add_work(CandidateSelectionSearchWorkCounter::ArcQueueInsertions, 1)?;
        search
            .state
            .work
            .observe_maximum_queue_depth(u64::try_from(self.queue.len()).unwrap_or(u64::MAX));
        Ok(())
    }

    fn pop(&mut self) -> Option<usize> {
        let arc = self.queue.pop_front()?;
        self.queued[arc] = false;
        Some(arc)
    }
}

impl SearchWorkspace {
    pub(super) fn propagate(
        &mut self,
        graph: &PreparedConflictGraph,
        changed_item: Option<ItemKey>,
    ) -> Result<Propagation, SearchFailure> {
        if self.inference == InferencePolicy::MaintainingArcConsistency {
            let mut arcs = ArcAgenda::new(graph.arcs.len());
            if let Some(item) = changed_item {
                for &arc in graph.incoming_arcs(item) {
                    arcs.enqueue(self, arc)?;
                }
            } else {
                for arc in 0..graph.arcs.len() {
                    arcs.enqueue(self, arc)?;
                }
            }
            self.propagate_with_arcs(graph, &mut arcs)
        } else {
            self.propagate_singletons(graph, None)
        }
    }

    pub(super) fn propagate_with_arcs(
        &mut self,
        graph: &PreparedConflictGraph,
        arcs: &mut ArcAgenda,
    ) -> Result<Propagation, SearchFailure> {
        loop {
            if self.state.has_pending_queue() {
                match self.propagate_singletons(graph, Some(arcs))? {
                    Propagation::Feasible => {}
                    Propagation::Infeasible => return Ok(Propagation::Infeasible),
                    Propagation::Stop(terminal) => return Ok(Propagation::Stop(terminal)),
                }
                if self.state.has_empty_domain() {
                    return Ok(Propagation::Infeasible);
                }
                continue;
            }
            let Some(arc) = arcs.pop() else {
                break;
            };
            if let Some(stop) = self.poll_cycle(SearchCycleKind::Propagation)? {
                return Ok(Propagation::Stop(super::SearchTerminal::BudgetExhausted(
                    stop,
                )));
            }
            // The arc itself has already been removed from the FIFO. A later
            // domain change may enqueue it again, so the exact revision below
            // always observes the current support domain.
            self.revise_arc(graph, arcs, arc)?;
            if self.state.has_empty_domain() {
                return Ok(Propagation::Infeasible);
            }
        }
        if self.state.has_empty_domain() {
            Ok(Propagation::Infeasible)
        } else {
            Ok(Propagation::Feasible)
        }
    }

    fn propagate_singletons(
        &mut self,
        graph: &PreparedConflictGraph,
        mut arcs: Option<&mut ArcAgenda>,
    ) -> Result<Propagation, SearchFailure> {
        while self.state.has_pending_queue() {
            if let Some(stop) = self.poll_cycle(SearchCycleKind::Propagation)? {
                return Ok(Propagation::Stop(super::SearchTerminal::BudgetExhausted(
                    stop,
                )));
            }
            let Some(source) = self.state.pop_front() else {
                return Err(SearchFailure::InvariantViolation(
                    SearchInvariant::MissingSingleton { item: usize::MAX },
                ));
            };
            let Some(ordinal) = self.state.domain(source).singleton() else {
                return Err(SearchFailure::InvariantViolation(
                    SearchInvariant::MissingSingleton { item: source },
                ));
            };
            let source_item =
                graph
                    .index
                    .item_key_at(source)
                    .ok_or(SearchFailure::InvariantViolation(
                        SearchInvariant::MissingCandidate {
                            item: source,
                            ordinal,
                        },
                    ))?;
            let selected = graph.index.candidate_key_at(source_item, ordinal).ok_or(
                SearchFailure::InvariantViolation(SearchInvariant::MissingCandidate {
                    item: source,
                    ordinal,
                }),
            )?;
            if self.state.domain(source).kind() != DomainStateKind::SingletonPending {
                continue;
            }
            let masks = graph
                .masks
                .get(source)
                .and_then(|source_masks| source_masks.get(ordinal))
                .ok_or(SearchFailure::InvariantViolation(
                    SearchInvariant::MissingNeighborMask {
                        item: source,
                        ordinal,
                    },
                ))?;
            let _change = self
                .state
                .replace_domain(source, DomainState::propagated(ordinal));
            self.add_work(
                CandidateSelectionSearchWorkCounter::SingletonPropagations,
                1,
            )?;
            for neighbor in masks {
                let (contradictory, changed) = self.apply_neighbor(graph, selected, neighbor)?;
                if changed && let Some(agenda) = arcs.as_deref_mut() {
                    self.enqueue_incoming(graph, agenda, neighbor.item)?;
                }
                if contradictory {
                    return Ok(Propagation::Infeasible);
                }
            }
        }
        if self.state.has_empty_domain() {
            Ok(Propagation::Infeasible)
        } else {
            Ok(Propagation::Feasible)
        }
    }

    fn apply_neighbor(
        &mut self,
        graph: &PreparedConflictGraph,
        selected: CandidateKey,
        neighbor: &NeighborMask,
    ) -> Result<(bool, bool), SearchFailure> {
        let target = neighbor.item.index();
        // Asked before anything is built. Most applications remove nothing, and
        // the previous order materialized two owned masks first and discarded
        // both.
        let removed = self
            .state
            .domain(target)
            .intersection_count(&neighbor.candidates);
        if removed == 0 {
            return Ok((false, false));
        }
        let had_support = self
            .state
            .domain(target)
            .support_scan(&neighbor.candidates)
            .supported;
        let old = self.state.domain(target).mask();
        let mut next = old.clone();
        next.remove_words(&neighbor.candidates);
        self.add_work(
            CandidateSelectionSearchWorkCounter::ConflictMaskApplications,
            1,
        )?;
        self.add_work(CandidateSelectionSearchWorkCounter::RemovedValues, removed)?;
        self.record_pair_conflicts(graph, selected, neighbor.item, &old, &next);
        let next_state = DomainState::from_mask(next).ok_or(SearchFailure::InvariantViolation(
            SearchInvariant::EmptyDomain { item: target },
        ))?;
        let contradictory = !had_support;
        let domain_change = self.state.replace_domain(target, next_state);
        if let Some(change_ref) = &domain_change {
            self.state.schedule_singleton(change_ref);
        }
        if contradictory {
            self.add_work(CandidateSelectionSearchWorkCounter::EmptyDomainPrunes, 1)?;
            #[cfg(feature = "search-study")]
            if !self.frames.is_empty()
                && let Some(study) = self.branching_study.as_mut()
            {
                // This pair emptied the domain and propagation ends this trial.
                // Root propagation has no frame and cannot train branch weights.
                study.record_pair_wipeout(selected.item(), neighbor.item);
            }
            self.analyze_conflict(graph, target);
            self.retain_contradiction(target);
            self.state.clear_queue();
        }
        Ok((contradictory, true))
    }

    fn revise_arc(
        &mut self,
        graph: &PreparedConflictGraph,
        arcs: &mut ArcAgenda,
        arc_index: usize,
    ) -> Result<(), SearchFailure> {
        self.add_work(CandidateSelectionSearchWorkCounter::ArcRevisions, 1)?;
        let arc = graph
            .arcs
            .get(arc_index)
            .ok_or(SearchFailure::InvariantViolation(
                SearchInvariant::MissingArc { arc: arc_index },
            ))?;
        let source = arc.source.index();
        let target = arc.target.index();
        let ordinal = arc.source_ordinal;
        // Both questions are answered against borrowed domains. Almost every
        // revision is supported and prunes nothing; the previous formulation
        // heap-allocated three vectors before knowing that, and n-queens-12
        // performs 35,377 revisions per solve.
        if !self.state.domain(source).contains(ordinal) {
            #[cfg(feature = "search-study")]
            if let Some(shadow) = &mut self.mac_support {
                shadow.note_inactive_source();
            }
            return Ok(());
        }
        let target_domain = self.state.domain(target);
        #[cfg(feature = "search-study")]
        let scan = self.mac_support.as_mut().map_or_else(
            || target_domain.support_scan(&arc.forbidden),
            |shadow| shadow.scan(arc_index, target_domain, &arc.forbidden),
        );
        #[cfg(not(feature = "search-study"))]
        let scan = target_domain.support_scan(&arc.forbidden);
        self.add_work(
            CandidateSelectionSearchWorkCounter::SupportWordsExamined,
            scan.words_examined,
        )?;
        if scan.supported {
            return Ok(());
        }
        // Only now, on the pruning path, is a mask built.
        let mut next = self.state.domain(source).mask();
        next.remove(ordinal);
        let removed_key = graph.index.candidate_key_at(arc.source, ordinal).ok_or(
            SearchFailure::InvariantViolation(SearchInvariant::MissingCandidate {
                item: source,
                ordinal,
            }),
        )?;
        self.state.record_no_support(removed_key, arc.target);
        // Exactly the one value just removed: `next` differs from the source
        // domain in that bit alone.
        self.add_work(CandidateSelectionSearchWorkCounter::RemovedValues, 1)?;
        let next_state = DomainState::from_mask(next).ok_or(SearchFailure::InvariantViolation(
            SearchInvariant::EmptyDomain { item: source },
        ))?;
        let change = self.state.replace_domain(source, next_state);
        if let Some(domain_change) = &change {
            self.state.schedule_singleton(domain_change);
        }
        if change
            .as_ref()
            .is_some_and(|domain_change| domain_change.transitions.is_empty)
        {
            self.add_work(CandidateSelectionSearchWorkCounter::EmptyDomainPrunes, 1)?;
            self.analyze_conflict(graph, source);
            self.retain_contradiction(source);
            self.state.clear_queue();
            return Ok(());
        }
        self.enqueue_incoming(graph, arcs, arc.source)?;
        Ok(())
    }

    fn enqueue_incoming(
        &mut self,
        graph: &PreparedConflictGraph,
        agenda: &mut ArcAgenda,
        item: ItemKey,
    ) -> Result<(), SearchFailure> {
        for &arc in graph.incoming_arcs(item) {
            agenda.enqueue(self, arc)?;
        }
        Ok(())
    }

    fn record_pair_conflicts(
        &mut self,
        graph: &PreparedConflictGraph,
        selected: CandidateKey,
        target: ItemKey,
        old: &DomainMask,
        next: &DomainMask,
    ) {
        let mut removed_count = 0;
        for removed in graph
            .index
            .canonical_candidate_keys_for_item(target)
            .iter()
            .copied()
        {
            let ordinal = removed.index();
            if old.contains(ordinal) && !next.contains(ordinal) {
                removed_count += 1;
                self.state.record_pair_conflict(selected, removed);
            }
        }
        debug_assert_eq!(
            removed_count,
            old.set_bits()
                .filter(|ordinal| !next.contains(*ordinal))
                .count(),
            "canonical removal accounting must cover every set bit"
        );
    }
}

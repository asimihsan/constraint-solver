// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Benchmark-only decomposition of cost-free canonical pools.

use std::{cmp::Reverse, collections::BinaryHeap, num::NonZeroUsize};

use constraint_solver_model::{
    BackendEvidence, CandidateSelectionAssignment, CandidateSelectionBackendFailurePhase,
    CandidateSelectionPoolPolicy, CandidateSelectionProblem, CandidateSelectionSearchTermination,
    CandidateSelectionSearchWork, CandidateSelectionSolveRequest,
    CandidateSelectionValidationError, CpSolveBudget, DenseComponentError,
    candidate_selection::backend_index::CandidateSelectionIndex,
};
use serde::Serialize;
use thiserror::Error;

use crate::{
    PrepareError, PreparedConflictGraph,
    engine::{ComponentCursor, SearchFailure, SearchTerminal},
    report,
};

/// Why the experimental product enumeration stopped.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentPrefixStop {
    /// All feasible assignments were visited, or a component was infeasible.
    Exhausted,
    /// The first canonical assignment satisfied a single-solution request.
    FirstAssignment,
    /// A feasible assignment was witnessed beyond the retained prefix.
    OmittedAssignment,
}

/// Work spent merging the component streams.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct ComponentMergeWork {
    /// Distinct global assignments popped from the heap, including the extra witness.
    pub heap_pops: u64,
    /// Global product coordinates successfully placed on the heap.
    pub heap_pushes: u64,
    /// Candidate successor coordinates examined, including exhausted streams.
    pub successor_requests: u64,
    /// Maximum number of pending heap entries.
    pub peak_heap_entries: u64,
}

/// Benchmark evidence for one experimental run.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ComponentPrefixMeasurement {
    /// The retained whole-model assignments in canonical order.
    pub assignments: Vec<CandidateSelectionAssignment>,
    /// The experimental stop cause.
    pub stop: ComponentPrefixStop,
    /// Local traversal work per component, ordered by its first canonical item.
    pub local_work: Vec<CandidateSelectionSearchWork>,
    /// Product-merge work, separate from local complete assignments.
    pub merge_work: ComponentMergeWork,
}

/// Rejection or invariant failure from the component study.
#[derive(Debug, Error)]
#[expect(
    missing_docs,
    reason = "typed study error operands describe the rejected request or failed invariant"
)]
pub enum ComponentPrefixError {
    /// Requests must be unbounded.
    #[error("component prefix study requires unbounded search, got {budget:?}")]
    Budget { budget: CpSolveBudget },
    /// Requests must use canonical retention.
    #[error("component prefix study requires canonical retention, got {policy:?}")]
    Policy {
        policy: CandidateSelectionPoolPolicy,
    },
    /// Objective terms may invalidate independence or canonical stream order.
    #[error(
        "component prefix study requires no objective terms, got {unary} unary and {tuples} tuple terms"
    )]
    Objective { unary: usize, tuples: usize },
    /// The carried partition rejected a source ordinal.
    #[error(transparent)]
    Partition(#[from] DenseComponentError),
    /// Projection into a local model failed validation.
    #[error(transparent)]
    LocalModel(#[from] CandidateSelectionValidationError),
    /// The local graph could not be prepared.
    #[error(transparent)]
    LocalPrepare(#[from] PrepareError),
    /// The local solver produced typed failure evidence.
    #[error("component {component} traversal failed: {evidence:?}")]
    LocalSearch {
        component: u64,
        evidence: Box<BackendEvidence>,
    },
    /// A local cursor cannot stop early in a study with unbounded search.
    #[error("component {component} stopped before exhaustion: {stop:?}")]
    LocalStop {
        component: u64,
        stop: CandidateSelectionSearchTermination,
    },
    /// The merge requested a skipped local coordinate.
    #[error(
        "component {component} requested local rank {requested} beyond generated prefix of length {generated}"
    )]
    SkippedLocalRank {
        component: u64,
        requested: usize,
        generated: usize,
    },
    /// A local leaf did not cover the cursor's item positions.
    #[error("component {component} visited {visited} positions, expected {expected}")]
    LocalWidth {
        component: u64,
        visited: usize,
        expected: usize,
    },
    /// A reconstructed global rank did not resolve in its original index.
    #[error("item {item} lacks canonical candidate rank {rank}")]
    CandidateRank { item: u32, rank: usize },
    /// A coordinate cannot be advanced on this target.
    #[error("component {component} local rank {rank} cannot advance")]
    RankOverflow { component: u64, rank: usize },
}

/// Solves one unbounded cost-free canonical request by merging independent
/// canonical component streams. This experimental entry does not publish a
/// solver outcome or take part in backend dispatch.
///
/// # Errors
///
/// Returns a typed refusal for an unsupported study request or a checked local
/// traversal, partition, or merge failure.
pub fn solve_component_prefix_for_study(
    request: CandidateSelectionSolveRequest,
) -> Result<ComponentPrefixMeasurement, ComponentPrefixError> {
    if request.budget() != CpSolveBudget::Unbounded {
        return Err(ComponentPrefixError::Budget {
            budget: request.budget(),
        });
    }
    if request.pool_policy() != CandidateSelectionPoolPolicy::CanonicalAssignmentOrder {
        return Err(ComponentPrefixError::Policy {
            policy: request.pool_policy(),
        });
    }
    let capacity = request.requested_solutions();
    let index = request.into_model().into_index();
    if !index.costs().is_empty() || !index.tuple_costs().is_empty() {
        return Err(ComponentPrefixError::Objective {
            unary: index.costs().len(),
            tuples: index.tuple_costs().len(),
        });
    }

    let streams = partition_streams(&index)?;
    ComponentMerge::new(streams).solve(&index, capacity)
}

fn partition_streams(
    index: &CandidateSelectionIndex,
) -> Result<Vec<LocalStream>, ComponentPrefixError> {
    let source = index.problem();
    let partition = index.component_partition();
    let canonical_positions = canonical_positions(index);
    let mut models = partition
        .components()
        .map(|items| {
            CandidateSelectionProblem::new(&source.name).with_items(
                items
                    .iter()
                    .map(|&item| source.items[dense_slot(item)].clone()),
            )
        })
        .collect::<Vec<_>>();
    for (conflict, indexed) in source.conflicts.iter().zip(index.conflicts()) {
        let component = partition.component_of(indexed.left().item().ordinal())?;
        models[dense_slot(component)]
            .conflicts
            .push(conflict.clone());
    }
    let mut plans = models
        .into_iter()
        .zip(partition.components())
        .map(|(model, items)| {
            let mut positions = items
                .iter()
                .map(|&item| canonical_positions[dense_slot(item)])
                .collect::<Vec<_>>();
            positions.sort_unstable();
            (model, positions)
        })
        .collect::<Vec<_>>();
    plans.sort_unstable_by_key(|(_, positions)| positions.first().copied());
    plans
        .into_iter()
        .enumerate()
        .map(|(dimension, (model, positions))| {
            let component = portable_count(dimension);
            let prepared = PreparedConflictGraph::prepare(CandidateSelectionIndex::new(&model)?)?;
            let cursor = ComponentCursor::new(prepared)
                .map_err(|terminal| local_stop(component, terminal))?;
            Ok(LocalStream {
                component,
                positions,
                cursor,
                leaves: Vec::new(),
            })
        })
        .collect()
}

fn canonical_positions(index: &CandidateSelectionIndex) -> Vec<usize> {
    let mut positions = vec![0; index.item_count()];
    for (position, item) in index.canonical_item_keys().enumerate() {
        positions[item.index()] = position;
    }
    positions
}

#[expect(
    clippy::as_conversions,
    reason = "dense u32 slots are addressable on the supported 32-bit and 64-bit targets"
)]
const fn dense_slot(slot: u32) -> usize {
    slot as usize
}

#[expect(
    clippy::as_conversions,
    reason = "supported native64 and WASM32 cardinalities widen to u64"
)]
const fn portable_count(count: usize) -> u64 {
    count as u64
}

fn local_failure(component: u64, failure: SearchFailure) -> ComponentPrefixError {
    ComponentPrefixError::LocalSearch {
        component,
        evidence: Box::new(report::study_failure_evidence(
            CandidateSelectionBackendFailurePhase::Search,
            failure,
        )),
    }
}

fn local_stop(component: u64, terminal: SearchTerminal) -> ComponentPrefixError {
    match terminal {
        SearchTerminal::Failed(failure) => local_failure(component, failure),
        unexpected @ (SearchTerminal::Exhausted
        | SearchTerminal::GoalSatisfied
        | SearchTerminal::MoreSolutionsExist
        | SearchTerminal::BudgetExhausted(_)) => ComponentPrefixError::LocalStop {
            component,
            stop: report::study_search_termination(unexpected),
        },
    }
}

struct LocalStream {
    component: u64,
    positions: Vec<usize>,
    cursor: ComponentCursor,
    leaves: Vec<Vec<usize>>,
}

impl LocalStream {
    fn at(&mut self, rank: usize) -> Result<Option<LocalLeaf<'_>>, ComponentPrefixError> {
        if rank > self.leaves.len() {
            return Err(ComponentPrefixError::SkippedLocalRank {
                component: self.component,
                requested: rank,
                generated: self.leaves.len(),
            });
        }
        if rank == self.leaves.len() {
            let Some(next) = self
                .cursor
                .next_leaf()
                .map_err(|terminal| local_stop(self.component, terminal))?
            else {
                return Ok(None);
            };
            if next.len() != self.positions.len() {
                return Err(ComponentPrefixError::LocalWidth {
                    component: self.component,
                    visited: next.len(),
                    expected: self.positions.len(),
                });
            }
            self.leaves.push(next);
        }
        Ok(self.leaves.get(rank).map(|choices| LocalLeaf {
            positions: &self.positions,
            choices,
        }))
    }

    fn finish(self) -> Result<CandidateSelectionSearchWork, ComponentPrefixError> {
        self.cursor
            .finish()
            .map_err(|failure| local_failure(self.component, failure))
    }
}

struct LocalLeaf<'stream> {
    positions: &'stream [usize],
    choices: &'stream [usize],
}

impl LocalLeaf<'_> {
    fn splice_into(self, key: &mut [usize]) {
        for (&position, &choice) in self.positions.iter().zip(self.choices) {
            key[position] = choice;
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct ProductPoint {
    // Lexicographic comparison must follow original item IDs, not component order.
    key: Vec<usize>,
    local_ranks: Vec<usize>,
    first_child: usize,
}

struct ComponentMerge {
    streams: Vec<LocalStream>,
    heap: BinaryHeap<Reverse<ProductPoint>>,
    work: ComponentMergeWork,
}

impl ComponentMerge {
    fn new(streams: Vec<LocalStream>) -> Self {
        Self {
            streams,
            heap: BinaryHeap::new(),
            work: ComponentMergeWork::default(),
        }
    }

    fn solve(
        mut self,
        index: &CandidateSelectionIndex,
        capacity: NonZeroUsize,
    ) -> Result<ComponentPrefixMeasurement, ComponentPrefixError> {
        let mut assignments = Vec::new();
        if self.initialize(index.item_count())? {
            while let Some(Reverse(point)) = self.heap.pop() {
                self.work.heap_pops = self.work.heap_pops.saturating_add(1);
                if assignments.len() == capacity.get() {
                    return self.finish(assignments, ComponentPrefixStop::OmittedAssignment);
                }
                assignments.push(materialize(index, &point.key)?);
                if capacity == NonZeroUsize::MIN {
                    return self.finish(assignments, ComponentPrefixStop::FirstAssignment);
                }
                self.expand(&point)?;
            }
        }
        self.finish(assignments, ComponentPrefixStop::Exhausted)
    }

    fn initialize(&mut self, item_count: usize) -> Result<bool, ComponentPrefixError> {
        let mut key = vec![0; item_count];
        for stream in &mut self.streams {
            let Some(leaf) = stream.at(0)? else {
                return Ok(false);
            };
            leaf.splice_into(&mut key);
        }
        self.push(ProductPoint {
            key,
            local_ranks: vec![0; self.streams.len()],
            first_child: 0,
        });
        Ok(true)
    }

    fn expand(&mut self, point: &ProductPoint) -> Result<(), ComponentPrefixError> {
        // Advancing one stream strictly increases the global key even when
        // component items interleave. Decrementing the greatest nonzero
        // coordinate is the unique parent of every non-origin point.
        for dimension in point.first_child..self.streams.len() {
            self.work.successor_requests = self.work.successor_requests.saturating_add(1);
            let rank = point.local_ranks[dimension];
            let next = rank
                .checked_add(1)
                .ok_or(ComponentPrefixError::RankOverflow {
                    component: self.streams[dimension].component,
                    rank,
                })?;
            if let Some(leaf) = self.streams[dimension].at(next)? {
                let mut key = point.key.clone();
                leaf.splice_into(&mut key);
                let mut local_ranks = point.local_ranks.clone();
                local_ranks[dimension] = next;
                self.push(ProductPoint {
                    key,
                    local_ranks,
                    first_child: dimension,
                });
            }
        }
        Ok(())
    }

    fn push(&mut self, point: ProductPoint) {
        self.heap.push(Reverse(point));
        self.work.heap_pushes = self.work.heap_pushes.saturating_add(1);
        self.work.peak_heap_entries = self
            .work
            .peak_heap_entries
            .max(portable_count(self.heap.len()));
    }

    fn finish(
        self,
        assignments: Vec<CandidateSelectionAssignment>,
        stop: ComponentPrefixStop,
    ) -> Result<ComponentPrefixMeasurement, ComponentPrefixError> {
        let local_work = self
            .streams
            .into_iter()
            .map(LocalStream::finish)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ComponentPrefixMeasurement {
            assignments,
            stop,
            local_work,
            merge_work: self.work,
        })
    }
}

fn materialize(
    index: &CandidateSelectionIndex,
    key: &[usize],
) -> Result<CandidateSelectionAssignment, ComponentPrefixError> {
    let selected = index
        .canonical_item_keys()
        .zip(key)
        .map(|(item, &rank)| {
            index.canonical_candidate_key_at(item, rank).ok_or_else(|| {
                ComponentPrefixError::CandidateRank {
                    item: item.ordinal(),
                    rank,
                }
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(index.assignment_from_candidate_keys(&selected))
}

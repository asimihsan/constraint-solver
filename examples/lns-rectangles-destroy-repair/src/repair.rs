// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Typed rectangle relocation producers for the contrast pair.

use constraint_solver_example_lns_rectangles_hill_climbing::{
    Position, RectangleArrangement, RectangleMoveAction, RectangleMoveCandidate, doubled_center,
    pair_conflicts,
};
use constraint_solver_lns::{
    AttemptedRepair, ChangedValue, ConstructedRepair, CountedPrecondition, CountedWork,
    EvaluatedState, MaterializationFacts, OrderedValues, PhaseFailure, PhaseFailureCode, RandomK,
    RealizationFacts, RealizedRepair, RelationEdge, RelationEdges, Repair, RepairContext,
    RepairResult, RepairSelection, SelectFreed, SelectionContext, VariableSelectionWorkspace,
    with_selected_variables,
};

/// Frees random rectangles and greedily relocates them toward their partners.
#[derive(Clone, Debug, Default)]
pub struct RelocateTowardPartners<S = RandomK> {
    selector: S,
}

/// Reusable selection workspace shared by both contrast repairs.
#[derive(Debug)]
pub struct RelocateWorkspace<S> {
    selection: VariableSelectionWorkspace<S>,
    selected: Vec<usize>,
}

impl<S> RelocateWorkspace<S> {
    fn new(selector: S) -> Self {
        Self {
            selection: VariableSelectionWorkspace::new(selector),
            selected: Vec::new(),
        }
    }
}

impl<S: Default> Default for RelocateWorkspace<S> {
    fn default() -> Self {
        Self::new(S::default())
    }
}

impl<S> RelocateTowardPartners<S> {
    /// Creates the naïve repair with its destroy-set selector.
    #[must_use]
    pub const fn new(selector: S) -> Self {
        Self { selector }
    }
}

/// The robust contrast arm: a stuck repair materializes a charged no-op.
#[derive(Clone, Debug, Default)]
pub struct RelocateWithFallback<S = RandomK> {
    selector: S,
}

impl<S> RelocateWithFallback<S> {
    /// Creates the fallback repair with its destroy-set selector.
    #[must_use]
    pub const fn new(selector: S) -> Self {
        Self { selector }
    }
}

#[derive(Clone, Copy)]
enum StuckBehavior {
    Fail,
    Revert,
}

impl<S> Repair<RectangleArrangement> for RelocateTowardPartners<S>
where
    S: SelectFreed<RectangleArrangement>,
{
    type Workspace = RelocateWorkspace<S::Workspace>;

    fn new_workspace(&self) -> Self::Workspace {
        RelocateWorkspace::new(self.selector.new_workspace())
    }

    fn select<'menu>(
        &self,
        context: SelectionContext<'menu, '_, RectangleArrangement>,
        workspace: &mut Self::Workspace,
    ) -> RepairSelection<'menu, RectangleArrangement>
    where
        RectangleMoveAction: 'menu,
    {
        select_action(context, workspace, &self.selector)
    }

    fn repair(
        &self,
        context: RepairContext<'_, RectangleArrangement>,
        workspace: &mut Self::Workspace,
    ) -> RepairResult<RectangleArrangement> {
        repair_selected(
            context.problem,
            context.current,
            context.requested,
            workspace,
            StuckBehavior::Fail,
        )
    }
}

impl<S> Repair<RectangleArrangement> for RelocateWithFallback<S>
where
    S: SelectFreed<RectangleArrangement>,
{
    type Workspace = RelocateWorkspace<S::Workspace>;

    fn new_workspace(&self) -> Self::Workspace {
        RelocateWorkspace::new(self.selector.new_workspace())
    }

    fn select<'menu>(
        &self,
        context: SelectionContext<'menu, '_, RectangleArrangement>,
        workspace: &mut Self::Workspace,
    ) -> RepairSelection<'menu, RectangleArrangement>
    where
        RectangleMoveAction: 'menu,
    {
        select_action(context, workspace, &self.selector)
    }

    fn repair(
        &self,
        context: RepairContext<'_, RectangleArrangement>,
        workspace: &mut Self::Workspace,
    ) -> RepairResult<RectangleArrangement> {
        repair_selected(
            context.problem,
            context.current,
            context.requested,
            workspace,
            StuckBehavior::Revert,
        )
    }
}

fn select_action<'menu, S>(
    context: SelectionContext<'menu, '_, RectangleArrangement>,
    workspace: &mut RelocateWorkspace<S::Workspace>,
    selector: &S,
) -> RepairSelection<'menu, RectangleArrangement>
where
    S: SelectFreed<RectangleArrangement>,
{
    let SelectionContext {
        problem,
        current,
        destroy,
        mut actions,
        rng,
    } = context;
    if actions.len() == 0 {
        return RepairSelection::Unavailable {
            cause: CountedPrecondition(u64_count(destroy.get())),
        };
    }
    workspace.selected = with_selected_variables(
        problem,
        current,
        selector,
        destroy,
        &mut workspace.selection,
        rng,
        |selected, _rng| selected.slots().collect(),
    );
    let mut selected_set = workspace.selected.clone();
    selected_set.sort_unstable();
    let mut inspected = 0_usize;
    for action in &mut actions {
        inspected = inspected.saturating_add(1);
        let mut action_set = action.evidence().slots().to_vec();
        action_set.sort_unstable();
        if action_set == selected_set {
            return RepairSelection::Selected {
                action,
                used: CountedWork(u64_count(problem.sizes().len().saturating_add(inspected))),
            };
        }
    }
    RepairSelection::Failed {
        used: CountedWork(u64_count(problem.sizes().len().saturating_add(inspected))),
        failure: PhaseFailure::new(PhaseFailureCode::ProducerRejected, u64_count(destroy.get())),
    }
}

fn repair_selected<S>(
    problem: &RectangleArrangement,
    current: &EvaluatedState<RectangleArrangement>,
    requested: &OrderedValues<usize>,
    workspace: &mut RelocateWorkspace<S>,
    stuck: StuckBehavior,
) -> RepairResult<RectangleArrangement> {
    let repaired = if workspace.selected.is_empty() {
        requested.iter().copied().collect()
    } else {
        std::mem::take(&mut workspace.selected)
    };
    let used = CountedWork(u64_count(repaired.len()));
    let mut repaired_set = repaired.clone();
    repaired_set.sort_unstable();
    let mut requested_set: Vec<_> = requested.iter().copied().collect();
    requested_set.sort_unstable();
    if repaired_set != requested_set {
        return realization_failed(used);
    }
    let realized_domain = match OrderedValues::try_new(repaired.clone()) {
        Ok(realized) => realized,
        Err(_cause) => return realization_failed(used),
    };
    let edges = requested
        .iter()
        .copied()
        .map(|slot| RelationEdge::new(slot, slot))
        .collect();
    let requested_to_realized = match RelationEdges::try_new(edges, requested, &realized_domain) {
        Ok(relation) => relation,
        Err(_cause) => return realization_failed(used),
    };
    let realized = RealizedRepair {
        facts: RealizationFacts {
            realized: realized_domain,
            requested_to_realized,
        },
        used,
    };
    let constructed = ConstructedRepair { realized, used };
    relocate(problem, current, repaired, constructed, stuck)
}

fn realization_failed(used: CountedWork) -> RepairResult<RectangleArrangement> {
    RepairResult::RealizationFailed {
        used,
        failure: PhaseFailure::new(PhaseFailureCode::OutputRejected, 0),
    }
}

fn relocate(
    problem: &RectangleArrangement,
    current: &EvaluatedState<RectangleArrangement>,
    repaired: Vec<usize>,
    constructed: ConstructedRepair<RectangleArrangement>,
    stuck: StuckBehavior,
) -> RepairResult<RectangleArrangement> {
    let mut placed = mark_freed(current, repaired.iter().copied());
    let mut probes = 0_u64;
    for &rect in &repaired {
        let anchor = anchor_for(problem, &placed, rect);
        let search = best_position(problem, &placed, rect, anchor);
        probes = probes.saturating_add(search.probes);
        let Some(position) = search.position else {
            return match stuck {
                StuckBehavior::Fail => RepairResult::BackendFailed {
                    constructed,
                    used: CountedWork(probes),
                    failure: PhaseFailure::new(PhaseFailureCode::BackendRejected, u64_count(rect)),
                },
                StuckBehavior::Revert => attempted_candidate(
                    current,
                    current.state().clone(),
                    repaired,
                    constructed,
                    probes,
                ),
            };
        };
        placed[rect] = Some(position);
    }
    let Some(state) = placed.into_iter().collect::<Option<Vec<Position>>>() else {
        return RepairResult::BackendFailed {
            constructed,
            used: CountedWork(probes),
            failure: PhaseFailure::new(PhaseFailureCode::OutputRejected, 0),
        };
    };
    attempted_candidate(current, state, repaired, constructed, probes)
}

fn attempted_candidate(
    current: &EvaluatedState<RectangleArrangement>,
    state: Vec<Position>,
    repaired: Vec<usize>,
    constructed: ConstructedRepair<RectangleArrangement>,
    probes: u64,
) -> RepairResult<RectangleArrangement> {
    let evidence = RectangleMoveCandidate {
        assignments: repaired.iter().map(|slot| (*slot, state[*slot])).collect(),
    };
    let attempted = AttemptedRepair {
        constructed,
        evidence,
        used: CountedWork(probes),
    };
    materialize(current, state, repaired, attempted)
}

fn materialize(
    current: &EvaluatedState<RectangleArrangement>,
    state: Vec<Position>,
    repaired: Vec<usize>,
    attempted: AttemptedRepair<RectangleArrangement>,
) -> RepairResult<RectangleArrangement> {
    let used = CountedWork(u64_count(repaired.len()));
    let mut changes = Vec::new();
    for &slot in &repaired {
        let (Some(before), Some(after)) = (current.state().get(slot), state.get(slot)) else {
            return RepairResult::MaterializationFailed {
                attempted,
                used,
                failure: PhaseFailure::new(PhaseFailureCode::OutputRejected, u64_count(slot)),
            };
        };
        if before == after {
            continue;
        }
        let Ok(change) = ChangedValue::try_new(slot, *before, *after) else {
            return RepairResult::MaterializationFailed {
                attempted,
                used,
                failure: PhaseFailure::new(PhaseFailureCode::OutputRejected, u64_count(slot)),
            };
        };
        changes.push(change);
    }
    let changed = match OrderedValues::try_new(changes) {
        Ok(changed) => changed,
        Err(_cause) => {
            return RepairResult::MaterializationFailed {
                attempted,
                used,
                failure: PhaseFailure::new(PhaseFailureCode::OutputRejected, 0),
            };
        }
    };
    let realized_domain = attempted.constructed.realized.facts.realized.clone();
    let edges = changed
        .iter()
        .cloned()
        .map(|change| {
            let slot = *change.decision();
            RelationEdge::new(change, slot)
        })
        .collect();
    let changed_to_realized = match RelationEdges::try_new(edges, &changed, &realized_domain) {
        Ok(relation) => relation,
        Err(_cause) => {
            return RepairResult::MaterializationFailed {
                attempted,
                used,
                failure: PhaseFailure::new(PhaseFailureCode::OutputRejected, 0),
            };
        }
    };
    RepairResult::Candidate {
        attempted,
        materialized: MaterializationFacts {
            state,
            changed,
            changed_to_realized,
        },
        used,
    }
}

struct PositionSearch {
    position: Option<Position>,
    probes: u64,
}

fn best_position(
    problem: &RectangleArrangement,
    placed: &[Option<Position>],
    rect: usize,
    anchor: (u64, u64),
) -> PositionSearch {
    let size = problem.sizes()[rect];
    let (Some(max_x), Some(max_y)) = (
        problem.grid().width.checked_sub(size.width),
        problem.grid().height.checked_sub(size.height),
    ) else {
        return PositionSearch {
            position: None,
            probes: 0,
        };
    };
    let mut probes = 0_u64;
    let mut best: Option<(u64, Position)> = None;
    for y in 0..=max_y {
        for x in 0..=max_x {
            probes = probes.saturating_add(1);
            let candidate = Position { x, y };
            let conflicts = placed
                .iter()
                .zip(problem.sizes())
                .any(|(other, other_size)| {
                    other.is_some_and(|other_pos| {
                        pair_conflicts(
                            (candidate, size),
                            (other_pos, *other_size),
                            problem.min_gap(),
                        )
                    })
                });
            if conflicts {
                continue;
            }
            let (cx, cy) = doubled_center(candidate, size);
            let distance = cx.abs_diff(anchor.0) + cy.abs_diff(anchor.1);
            if best.is_none_or(|(best_distance, _)| distance < best_distance) {
                best = Some((distance, candidate));
            }
        }
    }
    PositionSearch {
        position: best.map(|(_distance, position)| position),
        probes,
    }
}

fn anchor_for(
    problem: &RectangleArrangement,
    placed: &[Option<Position>],
    rect: usize,
) -> (u64, u64) {
    let mut sum_x = 0_u64;
    let mut sum_y = 0_u64;
    let mut count = 0_u64;
    for &(source, target) in problem.connections() {
        let partner = match (source == rect, target == rect) {
            (true, false) => target,
            (false, true) => source,
            _ => continue,
        };
        if let Some(position) = placed[partner] {
            let (x, y) = doubled_center(position, problem.sizes()[partner]);
            sum_x = sum_x.saturating_add(x);
            sum_y = sum_y.saturating_add(y);
            count = count.saturating_add(1);
        }
    }
    match (sum_x.checked_div(count), sum_y.checked_div(count)) {
        (Some(x), Some(y)) => (x, y),
        _ => (
            u64::from(problem.grid().width),
            u64::from(problem.grid().height),
        ),
    }
}

fn mark_freed(
    current: &EvaluatedState<RectangleArrangement>,
    freed: impl IntoIterator<Item = usize>,
) -> Vec<Option<Position>> {
    let mut placed: Vec<Option<Position>> = current.state().iter().copied().map(Some).collect();
    for rect in freed {
        if let Some(slot) = placed.get_mut(rect) {
            *slot = None;
        }
    }
    placed
}

fn u64_count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Acceptance policies: how the engine decides whether a candidate replaces
//! the current state.
//!
//! Greedy acceptance (strict improvement only) is the default. Late
//! Acceptance Hill Climbing (Burke & Bykov) additionally accepts a candidate
//! that beats the score held `history` iterations ago: a circular fitness
//! array of length `L` stores earlier current scores, a candidate is
//! accepted when it is at least as good as the current score or strictly
//! better than the array slot for this iteration, and the slot is then
//! lowered to the post-decision current score whenever that improves it.
//! The policy is fully deterministic given the trajectory — no random
//! draws — so installing it changes no replay contract.
//!
//! The engine records each resulting classification in its owned lifecycle
//! stream, so evidence consumers can fold readable decisions without a
//! second acceptance authority.
//!
//! Acceptance is the seam where the current state and the best-so-far state
//! diverge: a policy that admits non-improving moves makes
//! [`Outcome::ImprovedCurrent`] and [`Outcome::AcceptedNonImproving`]
//! reachable, while best-so-far promotion remains reserved for candidates
//! that beat the best score.

use std::num::NonZeroUsize;

use constraint_solver_model::FeasibilityFirstScore;

use crate::event::AcceptanceOutcome as Outcome;

/// How the engine decides whether a candidate replaces the current state.
///
/// A policy is a description: the engine turns it into per-run state (the
/// late-acceptance fitness array) seeded with the initial score. The
/// variant set is closed; growth is a library decision.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AcceptancePolicy {
    kind: Kind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Kind {
    #[default]
    Greedy,
    LateAcceptance {
        history: NonZeroUsize,
    },
    DiversifiedLateAcceptance {
        history: NonZeroUsize,
    },
}

impl AcceptancePolicy {
    /// Strict-improvement acceptance: a candidate replaces the current
    /// state only when its score is strictly better. The default.
    #[must_use]
    pub const fn greedy() -> Self {
        Self { kind: Kind::Greedy }
    }

    /// Late Acceptance Hill Climbing with a fitness array of the given
    /// length.
    ///
    /// A candidate is accepted when it is at least as good as the current
    /// score (sideways moves included) or strictly better than the score
    /// recorded `history` iterations ago, so worsening moves can be
    /// accepted and the search can leave a local optimum. Larger histories
    /// accept worse candidates for longer; a history of one degenerates to
    /// sideways-accepting hill climbing (the array slot can never exceed
    /// the current score, so only the sideways clause decides).
    ///
    /// The engine allocates one score slot per history entry at run
    /// start; the magnitude is the caller's resource decision, and an
    /// unpayable one aborts at allocation. Configuration surfaces bound
    /// it at their parse boundary (the config crate's validated history
    /// length) rather than here, where a deliberate large study remains
    /// expressible.
    #[must_use]
    pub const fn late_acceptance(history: NonZeroUsize) -> Self {
        Self {
            kind: Kind::LateAcceptance { history },
        }
    }

    /// Diversified Late Acceptance Search with a fitness array of the
    /// given length (Namazi et al. 2018).
    ///
    /// A candidate is accepted when its score equals the current score
    /// (sideways moves) or beats the array *maximum* — improvements
    /// always qualify, since the maximum never drops below the current
    /// score. The replacement rules work both directions: a slot rises
    /// to a worse current score (keeping room for worsening moves) and
    /// falls only on a strictly improving move, which is what prevents
    /// the array saturating at the best score the way plain late
    /// acceptance measurably does. Small histories suffice where late
    /// acceptance needs large ones.
    ///
    /// The allocation note on [`AcceptancePolicy::late_acceptance`]
    /// applies equally here.
    #[must_use]
    pub const fn diversified_late_acceptance(history: NonZeroUsize) -> Self {
        Self {
            kind: Kind::DiversifiedLateAcceptance { history },
        }
    }

    /// Readable, allocation-free projection for evidence and configuration
    /// adapters owned outside the generic kernel.
    #[must_use]
    pub const fn view(&self) -> AcceptancePolicyView {
        match self.kind {
            Kind::Greedy => AcceptancePolicyView::Greedy,
            Kind::LateAcceptance { history } => AcceptancePolicyView::LateAcceptance { history },
            Kind::DiversifiedLateAcceptance { history } => {
                AcceptancePolicyView::DiversifiedLateAcceptance { history }
            }
        }
    }

    /// Converts the description into per-run state, seeding every fitness
    /// slot with the initial score.
    pub(crate) fn into_state<Q: Copy + Ord>(
        self,
        seed: FeasibilityFirstScore<Q>,
    ) -> AcceptanceState<Q> {
        let kind = match self.kind {
            Kind::Greedy => StateKind::Greedy,
            Kind::LateAcceptance { history } => {
                StateKind::LateAcceptance(LahcState::seeded(seed, history))
            }
            Kind::DiversifiedLateAcceptance { history } => {
                StateKind::DiversifiedLateAcceptance(LahcState::seeded(seed, history))
            }
        };
        AcceptanceState { kind }
    }
}

/// Readable borrowed-value projection of an [`AcceptancePolicy`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcceptancePolicyView {
    /// Strict improvement only.
    Greedy,
    /// Late acceptance with a nonzero history length.
    LateAcceptance {
        /// Fitness-array length.
        history: NonZeroUsize,
    },
    /// Diversified late acceptance with a nonzero history length.
    DiversifiedLateAcceptance {
        /// Fitness-array length.
        history: NonZeroUsize,
    },
}

/// Readable replay of the engine's acceptance state machine.
///
/// This is the same authority used by [`crate::Engine`]. Evidence consumers
/// feed decided candidate scores in lifecycle order and compare the returned
/// classification and post-decision scores with recorded evidence. Passes and
/// exhausted transactions are not acceptance decisions and must not be fed to
/// this replay.
pub struct AcceptanceReplay<Q> {
    state: AcceptanceState<Q>,
    current: FeasibilityFirstScore<Q>,
    best: FeasibilityFirstScore<Q>,
}

impl<Q: Copy + Ord> AcceptanceReplay<Q> {
    /// Seeds a replay from the run's declared policy and initial score.
    #[must_use]
    pub fn new(policy: &AcceptancePolicy, initial: FeasibilityFirstScore<Q>) -> Self {
        Self {
            state: policy.clone().into_state(initial),
            current: initial,
            best: initial,
        }
    }

    /// Observes one evaluated candidate and returns its acceptance outcome.
    pub fn observe(&mut self, candidate: FeasibilityFirstScore<Q>) -> Outcome {
        let outcome = self.state.decide(candidate, self.current, self.best);
        match outcome {
            Outcome::NewBest => {
                self.current = candidate;
                self.best = candidate;
            }
            Outcome::ImprovedCurrent | Outcome::AcceptedNonImproving => {
                self.current = candidate;
            }
            Outcome::Rejected => {}
        }
        outcome
    }

    /// Current score after all observed decisions.
    #[must_use]
    pub const fn current_score(&self) -> FeasibilityFirstScore<Q> {
        self.current
    }

    /// Best score after all observed decisions.
    #[must_use]
    pub const fn best_score(&self) -> FeasibilityFirstScore<Q> {
        self.best
    }
}

/// Per-run acceptance state owned by the engine.
pub(crate) struct AcceptanceState<Q> {
    kind: StateKind<Q>,
}

enum StateKind<Q> {
    Greedy,
    LateAcceptance(LahcState<Q>),
    DiversifiedLateAcceptance(LahcState<Q>),
}

/// The late-acceptance fitness array and its maximum bookkeeping.
///
/// Slots only ever decrease (a slot is replaced exactly when the
/// post-decision current score improves on it), so the array maximum only
/// ever decreases too; tracking the count of slots holding the maximum
/// makes its maintenance amortized constant, with a full rescan only when
/// the last maximal slot is replaced.
struct LahcState<Q> {
    ring: Vec<FeasibilityFirstScore<Q>>,
    /// The slot the next decision consults, advancing cyclically per
    /// decided iteration. Passes are not decisions and do not advance it.
    slot: usize,
    ring_max: FeasibilityFirstScore<Q>,
    slots_at_max: usize,
}

impl<Q: Copy + Ord> AcceptanceState<Q> {
    /// The single acceptance authority: classifies the candidate against
    /// the current and best scores and advances any policy state.
    ///
    /// `best` is the pre-promotion best-so-far; promotion itself stays the
    /// engine's, keyed off the returned [`Outcome`].
    pub(crate) fn decide(
        &mut self,
        candidate: FeasibilityFirstScore<Q>,
        current: FeasibilityFirstScore<Q>,
        best: FeasibilityFirstScore<Q>,
    ) -> Outcome {
        match &mut self.kind {
            // Greedy acceptance: strictly improving candidates only.
            //
            // `Outcome::AcceptedNonImproving` is never produced here; it is
            // the classification channel for policies that admit
            // non-improving moves. `Outcome::ImprovedCurrent` is likewise
            // unreachable under this policy — current and best stay equal
            // (only a new best updates either), so the second comparison
            // can never win alone; the branch is the specification for
            // policies where they diverge.
            StateKind::Greedy => {
                if candidate < best {
                    Outcome::NewBest
                } else if candidate < current {
                    Outcome::ImprovedCurrent
                } else {
                    Outcome::Rejected
                }
            }
            StateKind::LateAcceptance(state) => state.decide(candidate, current, best),
            StateKind::DiversifiedLateAcceptance(state) => {
                state.decide_diversified(candidate, current, best)
            }
        }
    }
}

impl<Q: Copy + Ord> LahcState<Q> {
    /// A fresh fitness array with every slot at the initial score.
    fn seeded(seed: FeasibilityFirstScore<Q>, history: NonZeroUsize) -> Self {
        Self {
            ring: vec![seed; history.get()],
            slot: 0,
            ring_max: seed,
            slots_at_max: history.get(),
        }
    }

    /// Labels an already-decided acceptance: the classification given
    /// `accepted` is common to both ring policies (each policy's
    /// specification is its `accepted` predicate and its replacement
    /// rule, which stay in the respective decide methods).
    fn classify(
        accepted: bool,
        candidate: FeasibilityFirstScore<Q>,
        current: FeasibilityFirstScore<Q>,
        best: FeasibilityFirstScore<Q>,
    ) -> Outcome {
        if !accepted {
            Outcome::Rejected
        } else if candidate < best {
            Outcome::NewBest
        } else if candidate < current {
            Outcome::ImprovedCurrent
        } else {
            Outcome::AcceptedNonImproving
        }
    }

    /// Lowers the current slot to `post`, retiring a maximal slot and
    /// rescanning when the last one goes. Callers guarantee
    /// `post < ring[slot]`.
    fn lower_slot(&mut self, post: FeasibilityFirstScore<Q>) {
        let replaced_a_max = self.ring[self.slot] == self.ring_max;
        self.ring[self.slot] = post;
        if replaced_a_max {
            assert!(
                self.slots_at_max > 0,
                "a maximal slot cannot fall while the maximum count is zero"
            );
            self.slots_at_max -= 1;
            if self.slots_at_max == 0 {
                self.rescan_max(post);
            }
        }
    }

    /// Advances the cursor cyclically; one step per decided iteration.
    fn advance_slot(&mut self) {
        self.slot += 1;
        if self.slot == self.ring.len() {
            self.slot = 0;
        }
    }

    fn decide(
        &mut self,
        candidate: FeasibilityFirstScore<Q>,
        current: FeasibilityFirstScore<Q>,
        best: FeasibilityFirstScore<Q>,
    ) -> Outcome {
        let accepted = candidate <= current || candidate < self.ring[self.slot];
        let outcome = Self::classify(accepted, candidate, current, best);

        // Replace the slot with the post-decision current score whenever
        // that improves it (Burke & Bykov's rule: fitness values only ever
        // decrease).
        let post = if accepted { candidate } else { current };
        if post < self.ring[self.slot] {
            self.lower_slot(post);
        }
        self.advance_slot();
        outcome
    }

    /// The diversified variant's decision (Namazi et al. 2018, Fig. 2),
    /// implemented faithfully to the pseudocode:
    ///
    /// - accept when the candidate *equals* the current score or beats
    ///   the array **maximum** (the maximum never drops below the
    ///   current score — a worse post-decision current raises its slot,
    ///   and every other path keeps the slot at or above it — so
    ///   improvements always qualify; the pseudocode's exact-equality
    ///   sideways clause is therefore equivalent to at-most, and neither
    ///   spelling is observably different);
    /// - a slot **rises** to a worse post-decision current (the
    ///   diversity mechanism: room for worsening moves survives a new
    ///   best), and **falls** only when the move strictly improved the
    ///   current score;
    /// - the maximum bookkeeping strengthens the pseudocode's terse
    ///   counter with one comparison: a slot rising exactly to the
    ///   maximum increments the count, keeping it exact where the
    ///   pseudocode lets it undercount. The strengthening is
    ///   behavior-invariant by construction — an undercount's only
    ///   effect is a premature rescan that recomputes the *same*
    ///   maximum — so no trajectory can distinguish the two and no law
    ///   pins the choice; it exists to avoid wasted full-array rescans
    ///   on plateau-heavy landscapes.
    fn decide_diversified(
        &mut self,
        candidate: FeasibilityFirstScore<Q>,
        current: FeasibilityFirstScore<Q>,
        best: FeasibilityFirstScore<Q>,
    ) -> Outcome {
        let accepted = candidate == current || candidate < self.ring_max;
        let outcome = Self::classify(accepted, candidate, current, best);

        let post = if accepted { candidate } else { current };
        // The load-bearing invariant, kept loud: the post-decision current
        // never exceeds the array maximum (accepts land strictly below it
        // or equal to the current, and rescans include the written value),
        // which is what makes the rise safe and the sideways spelling
        // equivalent. The reference proptests exercise this on every step.
        assert!(
            post <= self.ring_max,
            "the post-decision current must not exceed the fitness-array maximum"
        );
        match post.cmp(&self.ring[self.slot]) {
            std::cmp::Ordering::Greater => {
                // The rise: room for worsening moves survives a new best.
                if post == self.ring_max {
                    self.slots_at_max += 1;
                }
                self.ring[self.slot] = post;
            }
            // The fall is gated on a strictly improving move.
            std::cmp::Ordering::Less if post < current => self.lower_slot(post),
            std::cmp::Ordering::Less | std::cmp::Ordering::Equal => {}
        }
        self.advance_slot();
        outcome
    }

    /// Recomputes the array maximum after the last maximal slot was
    /// replaced. `seed` is the value just written, so it sits in the ring
    /// and the maximum exists without an emptiness proof.
    fn rescan_max(&mut self, seed: FeasibilityFirstScore<Q>) {
        let mut ring_max = seed;
        let mut slots_at_max = 0_usize;
        for score in &self.ring {
            match (*score).cmp(&ring_max) {
                std::cmp::Ordering::Greater => {
                    ring_max = *score;
                    slots_at_max = 1;
                }
                std::cmp::Ordering::Equal => slots_at_max += 1,
                std::cmp::Ordering::Less => {}
            }
        }
        self.ring_max = ring_max;
        self.slots_at_max = slots_at_max;
    }
}

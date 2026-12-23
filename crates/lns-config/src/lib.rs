// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Plain-old-data tuning configuration for the LNS kernel.
//!
//! The kernel stays serde-free; this crate holds the serializable
//! configuration tree a tuner sweeps — every knob of the declared solve
//! entry as data, nothing behavioral. The required [`PhaseWorkConfig`] node
//! keeps the seven deterministic LNS v2 allowances independent and named.
//! Construction follows one
//! discipline: `bon`-derived builders whose `#[builder(default = ...)]`
//! expressions are the single source of defaults, `serde` deserialization
//! that rejects unknown fields, and nonzero integer types at every
//! unit-bearing leaf so an invalid magnitude fails at the parse boundary
//! rather than inside a run (parse, don't validate).
//!
//! The mapping to runtime is a named function per solve entry —
//! [`solve_declared`] — never a conversion trait: an
//! engine is not constructible from data alone (the problem, initial
//! state, and RNG are runtime values), and the concrete entry keeps
//! missing-argument errors at compile time. [`Engine::builder`] remains the
//! assembly layer for compositions configuration cannot describe.
//!
//! [`Engine::builder`]: constraint_solver_lns::Engine::builder

use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};

use serde::{Deserialize, Serialize};

use constraint_solver_lns::{AcceptancePolicy, DestroySchedule, DestroySize};

mod freed;
mod phase_work;
mod solve;

pub use freed::FreedConfig;
pub use phase_work::{
    BackendAllowanceConfig, EvaluationAllowanceConfig, MaterializationAllowanceConfig,
    PhaseWorkConfig, RealizationAllowanceConfig, RepairConstructionAllowanceConfig,
    SelectionAllowanceConfig, ValidationAllowanceConfig,
};
pub use solve::{
    DeclaredAdvance, DeclaredRun, DeclaredTerminalResult, ResolvedDeclaredRunConfig, solve_declared,
};

/// Every knob of the min-conflicts solve entry, as plain data.
///
/// Required fields are the knobs with no principled default (a budget,
/// destroy size, or freed-set rule invented here would be a constant
/// masquerading as a decision). Termination defaults to the engine's ordinary
/// budget horizon, so a quality-bearing problem never silently stops at first
/// feasibility; `acceptance` likewise defaults to the engine's own policy, and
/// `stagnation` is genuinely optional.
///
/// Wire shape: serde's default external tagging with unknown fields
/// rejected, so a typo in a sweep definition fails the parse instead of
/// silently running the default it mistyped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, bon::Builder)]
#[serde(deny_unknown_fields)]
pub struct SearchConfig {
    /// The run's horizon, counted in whole iterations.
    pub budget_iterations: NonZeroU64,
    /// How the degree of destruction is chosen each iteration.
    pub destroy: DestroyConfig,
    /// Which variables each destroy frees.
    pub freed: FreedConfig,
    /// Required independent allowances for all seven LNS v2 phases.
    ///
    /// This node has no default: a configuration must state every phase's
    /// allowance explicitly so a missing limit cannot silently become an
    /// inferred or iteration-scaled value.
    pub phase_work: PhaseWorkConfig,
    /// Whether budget or first feasibility is the ordinary terminal horizon.
    ///
    /// Budget is the principled default: silently stopping a quality-bearing
    /// problem at its first feasible state would discard the caller's declared
    /// objective.
    #[serde(default)]
    #[builder(default)]
    pub termination: TerminationConfig,
    /// The acceptance policy; defaults to greedy, the engine's default.
    #[serde(default)]
    #[builder(default)]
    pub acceptance: AcceptanceConfig,
    /// Optional early stop: end the run once this many consecutive
    /// iterations pass without a new best assignment.
    ///
    /// Counts the same iterations a reactive destroy's stall bound
    /// counts, so a stagnation limit at or below
    /// [`ReactiveDestroyConfig::grow_after`] ends every run before a
    /// grown size reaches a single repair — the reactive schedule
    /// parses cleanly and replays a fixed schedule at its initial size
    /// exactly (the degenerate boundary the kernel's laws pin).
    #[serde(default)]
    pub stagnation: Option<NonZeroU64>,
}

/// Ordinary terminal horizon for a declared run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TerminationConfig {
    /// Spend the declared iteration horizon unless another explicit stop fires.
    #[default]
    Budget,
    /// Stop as soon as the best state has no hard-constraint violations.
    FirstFeasible,
}

/// The destroy schedule, mirroring
/// [`DestroySchedule`](constraint_solver_lns::DestroySchedule) as data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum DestroyConfig {
    /// The same degree of destruction every iteration.
    Fixed {
        /// How many variables each destroy frees (clamped to the pool).
        size: NonZeroUsize,
    },
    /// A fixed fraction of the configured problem's variable count.
    ///
    /// The count is intentionally absent from the wire node: the solve
    /// boundary derives it from [`CspProblem::variable_count`], so a document
    /// cannot carry a second count that drifts from the problem.
    Fraction {
        /// Fraction numerator; values above `denominator` are permitted and
        /// clamp the scheduled size to the problem's variable count.
        numerator: NonZeroU32,
        /// Fraction denominator.
        denominator: NonZeroU32,
    },
    /// Grow the neighborhood while the search stalls, come home on a new
    /// best assignment.
    Reactive(ReactiveDestroyConfig),
}

/// The reactive growth rule as validated data: the ceiling holds at
/// least the initial size by construction, on every path.
///
/// Both constructors funnel through the same check — [`Self::new`] for
/// values assembled in code, and a raw serde mirror for deserialized
/// documents (parse, don't validate; the [`HistoryLength`] precedent) —
/// so a schedule that could never hold its own starting size is
/// unrepresentable here rather than caught mid-run, and every value
/// this type serializes parses back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawReactiveDestroy", into = "RawReactiveDestroy")]
pub struct ReactiveDestroyConfig {
    initial: NonZeroUsize,
    ceiling: NonZeroUsize,
    grow_after: NonZeroU64,
}

impl ReactiveDestroyConfig {
    /// Validates a reactive growth rule.
    ///
    /// # Errors
    ///
    /// Rejects a ceiling below the initial size.
    pub fn new(
        initial: NonZeroUsize,
        ceiling: NonZeroUsize,
        grow_after: NonZeroU64,
    ) -> Result<Self, InvalidDestroyConfig> {
        if ceiling < initial {
            return Err(InvalidDestroyConfig::CeilingBelowInitial { initial, ceiling });
        }
        Ok(Self {
            initial,
            ceiling,
            grow_after,
        })
    }

    /// The size a run starts at and returns to on every new best.
    #[must_use]
    pub const fn initial(self) -> NonZeroUsize {
        self.initial
    }

    /// The largest size stalling can grow to; at least the initial size.
    #[must_use]
    pub const fn ceiling(self) -> NonZeroUsize {
        self.ceiling
    }

    /// Consecutive charged iterations without a new best before one
    /// growth step.
    ///
    /// Growth recorded on one iteration first reaches a repair on the
    /// next, so a run whose horizon ends at or before this bound — a
    /// budget or stagnation limit of at most `grow_after` iterations —
    /// terminates before any grown size is used and replays a fixed
    /// schedule at the initial size exactly.
    #[must_use]
    pub const fn grow_after(self) -> NonZeroU64 {
        self.grow_after
    }
}

/// The unvalidated wire shape behind [`ReactiveDestroyConfig`]: same
/// fields, no cross-field invariant, existing only so deserialization
/// funnels through [`TryFrom`].
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawReactiveDestroy {
    initial: NonZeroUsize,
    ceiling: NonZeroUsize,
    grow_after: NonZeroU64,
}

/// Why a destroy configuration could not be constructed or bound to a
/// runtime problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidDestroyConfig {
    /// A reactive ceiling below the initial size could never hold the
    /// schedule's own starting size.
    CeilingBelowInitial {
        /// The declared starting size.
        initial: NonZeroUsize,
        /// The rejected ceiling.
        ceiling: NonZeroUsize,
    },
    /// A fractional schedule has no meaningful size for a problem with no
    /// variables.
    FractionOfEmptyProblem,
}

impl std::fmt::Display for InvalidDestroyConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CeilingBelowInitial { initial, ceiling } => write!(
                f,
                "a reactive destroy ceiling of {ceiling} cannot hold the initial size {initial}"
            ),
            Self::FractionOfEmptyProblem => {
                write!(
                    f,
                    "a fractional destroy requires at least one problem variable"
                )
            }
        }
    }
}

impl std::error::Error for InvalidDestroyConfig {}

impl TryFrom<RawReactiveDestroy> for ReactiveDestroyConfig {
    type Error = InvalidDestroyConfig;

    fn try_from(raw: RawReactiveDestroy) -> Result<Self, Self::Error> {
        Self::new(raw.initial, raw.ceiling, raw.grow_after)
    }
}

impl From<ReactiveDestroyConfig> for RawReactiveDestroy {
    fn from(config: ReactiveDestroyConfig) -> Self {
        Self {
            initial: config.initial,
            ceiling: config.ceiling,
            grow_after: config.grow_after,
        }
    }
}

impl DestroyConfig {
    /// The runtime destroy schedule this configuration selects for a problem
    /// with `elements` variables.
    ///
    /// Fixed and reactive schedules do not consume the count. Fractional
    /// schedules derive their size from it, keeping the problem as the sole
    /// authority instead of serializing a second count that can drift.
    ///
    /// # Errors
    ///
    /// Rejects a fractional schedule for an empty problem.
    pub fn to_schedule(self, elements: usize) -> Result<DestroySchedule, InvalidDestroyConfig> {
        match self {
            Self::Fixed { size } => Ok(DestroySchedule::fixed(DestroySize::new(size))),
            Self::Fraction {
                numerator,
                denominator,
            } => NonZeroUsize::new(elements)
                .map(|nonzero_elements| {
                    DestroySchedule::fraction(numerator, denominator, nonzero_elements)
                })
                .ok_or(InvalidDestroyConfig::FractionOfEmptyProblem),
            Self::Reactive(reactive) => Ok(DestroySchedule::reactive(
                constraint_solver_lns::ReactiveDestroy {
                    initial: DestroySize::new(reactive.initial()),
                    ceiling: DestroySize::new(reactive.ceiling()),
                    grow_after: reactive.grow_after(),
                },
            )),
        }
    }
}

/// The acceptance policy, mirroring
/// [`AcceptancePolicy`](constraint_solver_lns::AcceptancePolicy) as data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AcceptanceConfig {
    /// Strict-improvement acceptance; the default.
    #[default]
    Greedy,
    /// Late Acceptance Hill Climbing with the given fitness-array length.
    LateAcceptance {
        /// The history length `L`.
        history: HistoryLength,
    },
    /// Diversified Late Acceptance Search with the given fitness-array
    /// length; small histories suffice where late acceptance needs
    /// large ones.
    DiversifiedLateAcceptance {
        /// The history length `L`.
        history: HistoryLength,
    },
}

/// A validated late-acceptance history length: nonzero and at most
/// [`HistoryLength::MAX`].
///
/// The engine allocates one score slot per history entry at run start,
/// so an unbounded magnitude from a tuning sweep's document would reach
/// an unfailable allocation and abort the process; the bound is a
/// resource guard at the parse boundary (parse, don't validate), not a
/// tuning limit — it sits at twenty times the largest history the
/// late-acceptance literature evaluates (L = 50,000).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "usize", into = "usize")]
pub struct HistoryLength(NonZeroUsize);

impl HistoryLength {
    /// The largest accepted history length (2^20 slots).
    pub const MAX: usize = 1 << 20;

    /// The validated length as the kernel's nonzero type.
    #[must_use]
    pub const fn get(self) -> NonZeroUsize {
        self.0
    }
}

/// Why a history length was rejected at the parse boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidHistoryLength {
    /// Zero slots cannot form a fitness array.
    Zero,
    /// The magnitude exceeds the resource guard.
    AboveMax {
        /// The rejected value.
        value: usize,
    },
}

impl std::fmt::Display for InvalidHistoryLength {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Zero => write!(f, "a history length must be nonzero"),
            Self::AboveMax { value } => write!(
                f,
                "a history length of {value} exceeds the resource guard of {}",
                HistoryLength::MAX
            ),
        }
    }
}

impl std::error::Error for InvalidHistoryLength {}

impl TryFrom<usize> for HistoryLength {
    type Error = InvalidHistoryLength;

    fn try_from(value: usize) -> Result<Self, Self::Error> {
        if value > Self::MAX {
            return Err(InvalidHistoryLength::AboveMax { value });
        }
        NonZeroUsize::new(value)
            .map(Self)
            .ok_or(InvalidHistoryLength::Zero)
    }
}

impl From<HistoryLength> for usize {
    fn from(history: HistoryLength) -> Self {
        history.0.get()
    }
}

impl AcceptanceConfig {
    /// The runtime acceptance policy this configuration selects.
    #[must_use]
    pub const fn to_policy(self) -> AcceptancePolicy {
        match self {
            Self::Greedy => AcceptancePolicy::greedy(),
            Self::LateAcceptance { history } => AcceptancePolicy::late_acceptance(history.get()),
            Self::DiversifiedLateAcceptance { history } => {
                AcceptancePolicy::diversified_late_acceptance(history.get())
            }
        }
    }
}

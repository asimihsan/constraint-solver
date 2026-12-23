// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Search result algebra.

use serde::{Deserialize, Serialize};

use crate::{EvaluatedScore, ViolationKey, problem::ViolationSummary, telemetry::TraceEvent};

/// Serialization version for search reports.
pub const SEARCH_REPORT_SCHEMA_VERSION: u32 = 1;

/// Terminal or best-known search outcome category.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SearchOutcome {
    /// The runner proved the optimum for the given search model.
    Optimal,
    /// The runner found a feasible or best-known candidate.
    BestKnown,
    /// The model or assumptions are infeasible.
    Infeasible,
    /// The model is infeasible under assumptions and can report a core.
    InfeasibleUnderAssumptions {
        /// Assumption keys that explain infeasibility.
        core: Vec<ViolationKey>,
    },
    /// The runner stopped without proof.
    Unknown,
    /// The caller stopped the run.
    Stopped,
}

/// Why a run stopped.
///
/// # Deliberately clock-free
///
/// Every variant names a *step- or effort-based* condition. There is no
/// "time limit" variant and adding one would be a design change, not a gap:
/// the core consumes a budget it is given so that runs stay deterministic and
/// replayable, while wall clock belongs to the driver that chooses the next
/// budget. A consumer asking this enum whether a run stopped on the clock is
/// asking the wrong layer, and it will always get "no".
///
/// A consumer shipped exactly that bug. It flattened this enum to a `String` and
/// tested `stop_reason.contains("time")` to choose between opposite pieces of
/// advice — "raise the iteration limit" versus "do not raise the ceiling". The
/// predicate was unreachable. A `match` could not have been written that way,
/// because there is no arm to put the answer in; the `String` is what let it
/// compile. Carry the enum.
///
/// `Copy` because it is fieldless: a consumer threading it into evidence should
/// not have to clone, and a `.clone()` on a plain discriminant reads as though
/// something were owned.
///
/// # What the `Operand` marker buys, and what it does not
///
/// `evidence_operand::Operand` is a marker with no methods. Implementing it asserts
/// exactly one thing: a field of this type in an `Evidence` payload is a **typed
/// operand rather than free text**. That is the whole claim.
///
/// It does **not** assert that nothing reachable through this type is a
/// `String`. It happens to be true here — every variant is a fieldless
/// discriminant, so there is nothing reachable at all — but that is a property
/// of this enum, not something the marker checked. Do not read a transitive
/// no-`String` guarantee out of an `Operand` impl on some other type.
///
/// Written by hand rather than derived, and depending on `evidence-operand` rather
/// than `evidence-schema`, for two reasons. This crate needs the contract and none
/// of the vocabulary, so pinning the facade meant re-pinning whenever `Symbol` or
/// `Digest` changed. And for a fieldless enum the derive emitted precisely the one
/// line below, so nothing is lost by writing it.
///
/// Measured effect on the lockfile: `evidence-derive`, `evidence-syntax` and
/// `evidence-schema` all drop to zero packages. `syn`, `quote` and `darling` remain,
/// because other dependencies pull them in regardless — so this removes an
/// evidence-shaped proc-macro dependency, not the proc-macro toolchain itself.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum StopReason {
    /// The iteration budget was exhausted.
    IterationLimit,
    /// The target score was reached.
    TargetScoreReached,
    /// No candidate move was accepted in an iteration.
    NoAcceptedMove,
    /// The caller requested a stop.
    CallerStopped,
    /// Repair or backend capabilities were unavailable.
    BackendUnavailable,
    /// The caller's completed-iteration checkpoint was reached before the
    /// scheduling horizon.
    CheckpointReached,
}

impl evidence_operand::Operand for StopReason {}

/// Conformance law: [`StopReason`] satisfies `evidence_operand::Operand`, and it
/// does so through *this* crate's `evidence-operand`.
///
/// A compile-time assertion is the honest form: the trait has no methods, so
/// there is no behaviour a runtime test could exercise. What can still break is
/// **reachability**, and that is what this catches. Two things would silently
/// remove the impl a consumer needs:
///
/// 1. The `impl Operand for StopReason` above being deleted.
/// 2. The workspace resolving a *second* `evidence-operand` package — most likely
///    two git dependencies on the same repository at different revisions, since
///    cargo unifies a git source only when both url and rev match. Cargo would
///    treat the two as distinct crates, `Operand` would be two distinct traits, and
///    an impl of one would not satisfy a bound on the other. The consumer's build
///    breaks; ours would not, because without this assertion nothing here names the
///    bound at all.
///
/// So this is not a restatement of the impl. It is the only place in this crate
/// that asserts the bound holds, which is the thing the consumer depends on and the
/// thing a dependency-graph change can take away.
///
/// Written as a `const` *initializer* rather than an uncalled helper function so
/// the assertion is genuinely reachable code. An `fn assert_operand` that nobody
/// calls is dead code, and the two ways to keep such a form compiling are to
/// `#[allow(dead_code)]` it or to let `-D warnings` fail — the first suppresses
/// the lint that would notice if the assertion were later orphaned, and the
/// second is not an option. Here the call site is the const's value, so the
/// compiler must evaluate it.
const _: () = {
    const fn assert_operand<T: evidence_operand::Operand>() {}
    assert_operand::<StopReason>();
};

/// Whether a run ended by running out of budget, by reaching a real terminal
/// state, or by failing.
///
/// This distinction is not cosmetic. Pardo et al., *Time Limits in
/// Reinforcement Learning* (2018): "A common mistake, however, is to then
/// consider the terminations due to such time limits as environmental ones."
/// Bootstrapping must continue through a truncation and stop at a termination,
/// so a consumer that cannot tell them apart silently learns that running out
/// of budget is intrinsically bad.
///
/// Errors are a third case on purpose. Folding a backend failure into either
/// bucket would either teach that failure is a legitimate outcome or corrupt
/// the value target with a state the run never actually evaluated.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalDisposition {
    /// The run exhausted a budget. The state it stopped in is not terminal.
    Truncated,
    /// The run reached a genuine terminal state of the search.
    Terminated,
    /// The run failed; its final state is not a search outcome at all.
    Errored,
}

impl StopReason {
    /// Classifies this terminal reason.
    ///
    /// Deliberately exhaustive and non-defaulting: a new [`StopReason`] arm
    /// must fail to compile here rather than silently inherit a disposition.
    #[must_use]
    pub const fn disposition(&self) -> TerminalDisposition {
        match self {
            // Budget exhaustion in all three of its forms. The horizon, the
            // caller's checkpoint, and an external stop are the same thing to
            // a learner: the search was cut off, not finished.
            Self::IterationLimit | Self::CheckpointReached | Self::CallerStopped => {
                TerminalDisposition::Truncated
            }
            // Real terminal states: the target was met, or the neighbourhood
            // genuinely offered nothing further.
            Self::TargetScoreReached | Self::NoAcceptedMove => TerminalDisposition::Terminated,
            Self::BackendUnavailable => TerminalDisposition::Errored,
        }
    }

    /// Returns whether the run was cut off by a budget rather than finishing.
    #[must_use]
    pub const fn is_truncation(&self) -> bool {
        matches!(self.disposition(), TerminalDisposition::Truncated)
    }
}

/// Machine-checkable report emitted by proof runs.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SearchReport {
    /// Version of this serialized search-report schema.
    pub schema_version: u32,
    /// Fixture or scenario name.
    pub fixture: String,
    /// Deterministic seed.
    pub seed: u64,
    /// Iteration budget supplied to the run.
    pub budget_iterations: u64,
    /// Initial score vector.
    pub initial_score: EvaluatedScore,
    /// Final score vector.
    pub final_score: EvaluatedScore,
    /// Best score vector found, even when later accepted candidates are worse.
    pub best_score: EvaluatedScore,
    /// Number of accepted moves.
    pub accepted_count: u64,
    /// Number of rejected candidate moves.
    pub rejected_count: u64,
    /// Terminal outcome.
    pub outcome: SearchOutcome,
    /// Stop reason.
    pub stop_reason: StopReason,
    /// Top diagnostic violations at the final state.
    pub top_violations: Vec<ViolationSummary>,
    /// Deterministic trace events.
    pub events: Vec<TraceEvent>,
}

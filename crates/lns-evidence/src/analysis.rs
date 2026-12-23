// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Typed, offline facts derived from a structurally validated LNS v2 run.
//!
//! The analysis is deliberately a projection.  The wire record remains the
//! authority for failures, operands, and proposal progress; this module only
//! derives bounded counts and coverage facts from it.  In particular, phase
//! work is retained as the caller's exact typed values rather than converted
//! into a scalar score.

use crate::{
    ActionEvidence, EvaluationEvidence, IterationOrdinal, PhaseKind, ProposalEvidenceValidation,
    RunEvidenceV2, TerminalCause, ValidationError, WorkValidationError, WorkValidationPolicy,
};
#[path = "analysis/counted.rs"]
mod counted;
pub use counted::{AccountingRejectionAnalysis, CountedRunWork, analyze_counted_run_with_work};
mod derive;
mod helpers;
use derive::derive_analysis;

/// Evidence strength of an analysis that checked only ordinary stream shape.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StructurallyPresent;

/// Evidence strength of an analysis whose declared work policy was replayed.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WorkReplayed;

/// A stable description of the validation strength carried by an analysis.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkIntegrity {
    /// Stream and proposal structure were validated, but work arithmetic was
    /// not replayed by a typed policy.
    StructurallyPresent,
    /// The caller's typed work policy accepted the complete run.
    Replayed,
}

/// Counts derived from the transaction stream.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AnalysisCounts {
    /// Number of emitted transactions.
    pub transactions: u64,
    /// Number of transactions carrying an iteration ordinal.
    pub charged_iterations: u64,
    /// Number of attempted candidates, including attempts in a passed run.
    pub attempted_candidates: u64,
    /// Number of candidates for which authoritative evaluation was retained.
    pub evaluated_candidates: u64,
    /// Number of accepted candidates.
    pub accepted: u64,
    /// Number of candidates rejected by acceptance policy.
    pub rejected: u64,
    /// Number of transactions that passed without a decided candidate.
    pub passed: u64,
    /// Number of uncharged terminal transactions.
    pub exhausted: u64,
    /// Number of promotions to a new best state.
    pub new_best: u64,
    /// Number of improvements to current state that were not new bests.
    pub improved_current: u64,
    /// Number of accepted candidates that did not improve current state.
    pub accepted_non_improving: u64,
}

/// Counts of observations associated with one first-seen readable action.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActionAnalysis<A> {
    /// The first readable action occurrence; its ordinal is retained too.
    pub action: ActionEvidence<A>,
    /// Times this action was selected for a candidate attempt.
    pub selected: u64,
    /// Times this action was observed unavailable during scanning.
    pub unavailable: u64,
    /// Times this action was unavailable because it was inapplicable.
    pub unavailable_inapplicable: u64,
    /// Times this action was unavailable because its backend was unavailable.
    pub unavailable_backend: u64,
    /// Times selection reached a candidate for this action.
    pub candidate_producing: u64,
    /// Times an authoritative evaluation was retained for this action.
    pub evaluated: u64,
    /// Times a candidate for this action was accepted.
    pub accepted: u64,
    /// Times a candidate for this action was rejected.
    pub rejected: u64,
    /// Times this action was selected in a passed transaction.
    pub passed: u64,
}

/// Per-operator observations when selected-operator attribution is present.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperatorAnalysis {
    /// Readable declared operator name.
    pub operator: String,
    /// Transactions attributed to this operator.
    pub selected: u64,
    /// Candidate-producing transactions attributed to this operator.
    pub candidate_producing: u64,
    /// Evaluated candidates attributed to this operator.
    pub evaluated: u64,
    /// Accepted candidates attributed to this operator.
    pub accepted: u64,
    /// Rejected candidates attributed to this operator.
    pub rejected: u64,
    /// Passed transactions attributed to this operator.
    pub passed: u64,
}

/// Whether an action inventory was declared or only observed during scans.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActionCoverage {
    /// Rows contain only actions encountered in transaction evidence.
    ObservedScan,
}

/// Whether a run contains complete operator attribution.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortfolioCoverage {
    /// No selected-operator attribution was retained; no singleton claim is made.
    NoAttribution,
    /// A readable portfolio declaration was retained and structurally checked.
    DeclaredPortfolio,
}

/// Portfolio and attribution facts derived from transactions.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortfolioAnalysis {
    /// Explicit coverage strength for this run.
    pub coverage: PortfolioCoverage,
    /// Complete first declaration when attribution exists.
    pub declared: Option<Vec<String>>,
    /// Per-operator observations in declaration order.
    pub operators: Vec<OperatorAnalysis>,
    /// Transactions without attribution.
    pub unattributed_transactions: u64,
}

/// Coarse classification of one phase report, retaining no replacement for
/// the original typed failure or precondition value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PhaseOutcomeClass {
    /// The phase ran and advanced to the next phase.
    Completed,
    /// The phase ran and deliberately passed.
    Passed,
    /// The phase ran and retained a typed failure.
    Failed,
    /// The phase ran before an unavailable stop.
    ExecutedUnavailable,
    /// The phase could not start because its allowance was exhausted.
    AllowanceExhausted,
    /// The phase could not start because a precondition was false.
    PreconditionFailed,
    /// The phase stopped on an engine-owned protocol rejection.
    ProtocolRejected,
    /// The phase was not reached because an earlier phase stopped.
    BlockedBy,
}

/// Counts for one of the seven named phases.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PhaseAnalysisCounts {
    /// Reports observed for this phase.
    pub reports: u64,
    /// Reports classified as completed.
    pub completed: u64,
    /// Reports classified as passed.
    pub passed: u64,
    /// Reports retaining a phase failure.
    pub failed: u64,
    /// Reports that executed before becoming unavailable.
    pub executed_unavailable: u64,
    /// Reports blocked by allowance exhaustion.
    pub allowance_exhausted: u64,
    /// Reports blocked by a typed precondition.
    pub precondition_failed: u64,
    /// Reports blocked by an engine-owned protocol cause.
    pub protocol_rejected: u64,
    /// Reports blocked by an earlier phase.
    pub blocked_by: u64,
}

/// Seven-phase observations and terminal blockers.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PhaseAnalysis {
    /// Counts indexed by the fixed [`PhaseKind`] order.
    pub phases: [PhaseAnalysisCounts; 7],
    /// First direct phase blocker observed in transaction order.
    pub first_blocker: Option<PhaseKind>,
    /// Number of terminal accounting rejections.
    pub accounting_rejections: u64,
    /// Number of terminal protocol rejections.
    pub protocol_rejections: u64,
    /// Lossless details for counted accounting rejections. The accepted
    /// prefix and rejecting report remain separate; neither is presented as
    /// an ordinary complete receipt.
    pub accounting_rejection_details: Vec<counted::AccountingRejectionAnalysis>,
    /// Whether phase receipts were available for this evidence projection.
    pub available: bool,
}

/// Availability of exact named remaining allowances.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RemainingSnapshots {
    /// The work projection did not expose a reusable remaining-work view.
    Unavailable,
    /// Exact counted remaining allowances at every lifecycle boundary.
    Counted(Box<CountedRemainingSnapshots>),
}

/// Exact named counted allowance snapshots.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CountedRemainingSnapshots {
    /// Initial named allowances.
    pub initial: crate::CountedRemaining,
    /// Remaining allowances after every transaction.
    pub transaction_boundaries: Vec<crate::CountedRemaining>,
    /// Final named allowances.
    pub final_boundary: crate::CountedRemaining,
}

/// Exact remaining-work snapshots, or an explicit unavailable marker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkSnapshots {
    remaining: RemainingSnapshots,
}

impl WorkSnapshots {
    fn unavailable() -> Self {
        Self {
            remaining: RemainingSnapshots::Unavailable,
        }
    }

    pub(super) fn counted(
        initial: crate::CountedRemaining,
        transaction_boundaries: Vec<crate::CountedRemaining>,
        final_boundary: crate::CountedRemaining,
    ) -> Self {
        Self {
            remaining: RemainingSnapshots::Counted(Box::new(CountedRemainingSnapshots {
                initial,
                transaction_boundaries,
                final_boundary,
            })),
        }
    }

    /// Returns the exact remaining-work snapshot when the projection supports it.
    #[must_use]
    pub const fn remaining(&self) -> &RemainingSnapshots {
        &self.remaining
    }
}

/// Typed analysis of one validated run.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RunAnalysis<A, C, S, E, Integrity> {
    /// Zero-sized type proving which validation level was used.
    integrity: Integrity,
    /// Derived transaction and candidate counts.
    counts: AnalysisCounts,
    /// Action rows keyed by first-seen readable action equality.
    actions: Vec<ActionAnalysis<A>>,
    /// Action rows are observed scans, never an offered-menu inventory.
    action_coverage: ActionCoverage,
    /// Portfolio attribution and coverage facts.
    portfolio: PortfolioAnalysis,
    /// Seven-phase classification where the projection permits it.
    phases: PhaseAnalysis,
    /// Exact named remaining work, or explicit unavailable evidence.
    work: WorkSnapshots,
    /// Exact terminal authority retained alongside its classification.
    terminal_cause: TerminalCause<A, C, S, E>,
    /// Charged iteration ordinals, retained for readable timing/iteration views.
    charged_iterations: Vec<IterationOrdinal>,
}

impl<A, C, S, E, Integrity> RunAnalysis<A, C, S, E, Integrity> {
    /// Returns the public evidence-strength label.
    #[must_use]
    pub fn counts(&self) -> &AnalysisCounts {
        &self.counts
    }

    /// Returns action observations in first-seen readable order.
    #[must_use]
    pub fn actions(&self) -> &[ActionAnalysis<A>] {
        &self.actions
    }

    /// Returns action inventory coverage.
    #[must_use]
    pub const fn action_coverage(&self) -> ActionCoverage {
        self.action_coverage
    }

    /// Returns portfolio observations and coverage.
    #[must_use]
    pub const fn portfolio(&self) -> &PortfolioAnalysis {
        &self.portfolio
    }

    /// Returns phase classifications.
    #[must_use]
    pub const fn phases(&self) -> &PhaseAnalysis {
        &self.phases
    }

    /// Returns exact remaining-work snapshots when available.
    #[must_use]
    pub const fn work(&self) -> &WorkSnapshots {
        &self.work
    }

    /// Returns the exact typed terminal cause.
    #[must_use]
    pub const fn terminal_cause(&self) -> &TerminalCause<A, C, S, E> {
        &self.terminal_cause
    }

    /// Returns charged iteration ordinals in stream order.
    #[must_use]
    pub fn charged_iterations(&self) -> &[IterationOrdinal] {
        &self.charged_iterations
    }
}

impl<A, C, S, E> RunAnalysis<A, C, S, E, StructurallyPresent> {
    /// Returns the public evidence-strength label.
    #[must_use]
    pub const fn work_integrity(&self) -> WorkIntegrity {
        WorkIntegrity::StructurallyPresent
    }
}

impl<A, C, S, E> RunAnalysis<A, C, S, E, WorkReplayed> {
    /// Returns the public evidence-strength label.
    #[must_use]
    pub const fn work_integrity(&self) -> WorkIntegrity {
        WorkIntegrity::Replayed
    }
}

/// Analyze a run after ordinary stream/proposal validation.
#[expect(
    clippy::type_complexity,
    reason = "The public entry point preserves every typed wire parameter."
)]
pub fn analyze_run<Configuration, Inventory, A, C, S, Q, E, W, V, F, EV>(
    evidence: &RunEvidenceV2<Configuration, Inventory, A, C, S, Q, E, W, V, F, EV>,
) -> Result<RunAnalysis<A, C, S, E, StructurallyPresent>, ValidationError>
where
    A: Clone + Eq,
    C: Clone + Eq,
    S: Clone + Eq,
    Q: Copy + Ord + Eq,
    E: Clone + Eq,
    W: Clone + Eq,
    V: Eq,
    F: Eq + ProposalEvidenceValidation,
    EV: Eq + EvaluationEvidence<Q>,
{
    evidence.validate()?;
    Ok(derive_analysis(evidence, StructurallyPresent))
}

/// Analyze a run after ordinary validation and the caller's typed work policy
/// have both accepted it.
#[expect(
    clippy::type_complexity,
    reason = "The public entry point preserves every typed wire parameter."
)]
pub fn analyze_run_with_work<Configuration, Inventory, A, C, S, Q, E, W, V, F, EV, P>(
    evidence: &RunEvidenceV2<Configuration, Inventory, A, C, S, Q, E, W, V, F, EV>,
    policy: &P,
) -> Result<RunAnalysis<A, C, S, E, WorkReplayed>, WorkValidationError<P::Error>>
where
    A: Clone + Eq,
    C: Clone + Eq,
    S: Clone + Eq,
    Q: Copy + Ord + Eq,
    E: Clone + Eq,
    W: Clone + Eq,
    V: Eq,
    F: Eq + ProposalEvidenceValidation,
    EV: Eq + EvaluationEvidence<Q>,
    P: WorkValidationPolicy<A, C, S, Q, E, V, W, F, EV>,
{
    evidence.validate_with_work(policy)?;
    Ok(derive_analysis(evidence, WorkReplayed))
}

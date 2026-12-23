// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Searchable-state lifecycle identities and transition records.

pub use constraint_solver_model::{LnsDecisionRunId, SearchStateVisitId, SearchStateVisitIdentity};
use serde::{Deserialize, Serialize};

#[path = "lifecycle_model/terminal_return.rs"]
mod terminal_return;
pub use terminal_return::{TerminalReturnedStateSource, TerminalReturnedStateTransition};

use super::model::LnsProposalDecisionIdentity;
use crate::{EvaluatedScore, StateFingerprint};

/// Gap-free ordinal assigned when a canonical decision record is appended.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DecisionRecordOrdinal(pub u64);

/// State authority established by a searchable transition.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SearchStateAuthority {
    /// State is the live visit used by ordinary search.
    LiveCurrent,
    /// State belongs to one speculative exploration trajectory.
    TrajectoryLocal,
}

/// Which searchable state the search is currently taking decisions against.
///
/// Replaces a pair of independent `Option<SearchStateVisitIdentity>` fields --
/// one for the live visit, one for the trajectory -- which could represent
/// states the search cannot actually be in, and which were opened in two places
/// and closed in one. A trajectory that ended without being installed stayed
/// open forever, and every later ordinary step then declared it as its source.
///
/// The live visit lives INSIDE the trajectory arm. It cannot be lost while
/// a trajectory runs, and it cannot be advanced independently of one, because
/// there is no field to advance.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SearchSource {
    /// Ordinary search against the live visit.
    Live {
        /// The live visit.
        visit: SearchStateVisitIdentity,
    },
    /// A speculative trajectory is open over a suspended live visit.
    Trajectory {
        /// The trajectory-local state.
        visit: SearchStateVisitIdentity,
        /// The live visit this trajectory suspended, restored when it ends.
        suspended_live: SearchStateVisitIdentity,
    },
}

impl SearchSource {
    /// The source a decision in `execution` is taken against.
    ///
    /// THE authority rule, stated once. It used to exist twice -- as
    /// `active_visit` in the producer, which always preferred the trajectory,
    /// and as `decision_source` in the validator, which preferred it only for
    /// exploration. Two derivations of one fact agree only by maintenance, and
    /// these two did not: an ordinary step taken while a trajectory was open
    /// produced a source disagreement rather than a wrong answer either side
    /// could detect alone.
    #[must_use]
    pub const fn for_execution(
        &self,
        execution: crate::LnsDecisionExecutionContext,
    ) -> &SearchStateVisitIdentity {
        match self {
            Self::Live { visit } => visit,
            Self::Trajectory {
                visit,
                suspended_live,
            } => match execution {
                crate::LnsDecisionExecutionContext::Exploration(_) => visit,
                // An ordinary decision is against the live visit even while
                // a trajectory is open: the trajectory is speculative and has
                // not been installed, so it is not what ordinary search
                // advances from.
                crate::LnsDecisionExecutionContext::Ordinary => suspended_live,
            },
        }
    }

    /// The live visit, whether or not a trajectory is open.
    #[must_use]
    pub const fn live(&self) -> &SearchStateVisitIdentity {
        match self {
            Self::Live { visit }
            | Self::Trajectory {
                suspended_live: visit,
                ..
            } => visit,
        }
    }

    /// The trajectory-local state, when one is open.
    #[must_use]
    pub const fn trajectory(&self) -> Option<&SearchStateVisitIdentity> {
        match self {
            Self::Live { .. } => None,
            Self::Trajectory { visit, .. } => Some(visit),
        }
    }

    /// The state search is operating on right now: the trajectory when one is
    /// open, otherwise the live visit.
    ///
    /// Distinct from [`Self::for_execution`], which answers what a step DECISION
    /// is taken against. Predecision and proposal-refinement work happen on
    /// whatever state is currently being searched, which during a trajectory is
    /// the trajectory itself regardless of the step's execution context.
    #[must_use]
    pub const fn currently_searched(&self) -> &SearchStateVisitIdentity {
        match self {
            Self::Live { visit } | Self::Trajectory { visit, .. } => visit,
        }
    }

    /// The state an update with `authority` applies to.
    ///
    /// The authority rule, like the execution rule above, is stated once here
    /// rather than restated by every consumer that holds a live visit and
    /// an optional trajectory side by side.
    pub const fn for_authority(
        &self,
        authority: SearchStateAuthority,
    ) -> &SearchStateVisitIdentity {
        match (self, authority) {
            (Self::Live { visit }, _)
            | (Self::Trajectory { visit, .. }, SearchStateAuthority::TrajectoryLocal) => visit,
            (Self::Trajectory { suspended_live, .. }, SearchStateAuthority::LiveCurrent) => {
                suspended_live
            }
        }
    }

    /// Applies an update carrying `authority`.
    ///
    /// Total: advancing live while a trajectory is open keeps the trajectory,
    /// and opening a trajectory over one already open replaces it, so no caller
    /// has to case-split on which arm it is in.
    pub fn apply_authority(
        &mut self,
        authority: SearchStateAuthority,
        visit: SearchStateVisitIdentity,
    ) {
        match authority {
            SearchStateAuthority::LiveCurrent => self.advance_live(visit),
            SearchStateAuthority::TrajectoryLocal => self.open_trajectory(visit),
        }
    }

    /// An established live restore abandons any open speculative trajectory.
    pub(super) fn restore_established(
        &mut self,
        authority: SearchStateAuthority,
        visit: SearchStateVisitIdentity,
    ) {
        match authority {
            SearchStateAuthority::LiveCurrent => self.close_trajectory(Some(visit)),
            SearchStateAuthority::TrajectoryLocal => self.open_trajectory(visit),
        }
    }

    /// Advances the live visit, keeping any open trajectory over it.
    pub fn advance_live(&mut self, visit: SearchStateVisitIdentity) {
        match self {
            Self::Live { visit: live } => *live = visit,
            Self::Trajectory { suspended_live, .. } => *suspended_live = visit,
        }
    }

    /// Opens or advances a trajectory over the live search state.
    pub fn open_trajectory(&mut self, visit: SearchStateVisitIdentity) {
        *self = Self::Trajectory {
            visit,
            suspended_live: self.live().clone(),
        };
    }

    /// Ends any open trajectory and optionally installs a new live visit.
    pub fn close_trajectory(&mut self, installed: Option<SearchStateVisitIdentity>) {
        let live = installed.unwrap_or_else(|| self.live().clone());
        *self = Self::Live { visit: live };
    }
}

/// Replays canonical decision events to establish searchable state authority.
///
/// State updates use the same [`SearchSource`] transitions as the recorder and
/// lifecycle validator.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LifecycleReplay {
    source: Option<SearchSource>,
    execution: crate::LnsDecisionExecutionContext,
}

impl Default for LifecycleReplay {
    fn default() -> Self {
        Self {
            source: None,
            // Before any step decision there is no exploration phase, so the
            // ordinary authority is the correct starting rule.
            execution: crate::LnsDecisionExecutionContext::Ordinary,
        }
    }
}

impl LifecycleReplay {
    /// A replay positioned before the run-start anchor.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Advances the lifecycle by one canonical event.
    ///
    /// Exhaustive with no `_` arm on purpose: a new event variant must be
    /// classified as transitioning or not, as a compile error, rather than
    /// silently taking the inert path.
    pub fn apply(&mut self, event: &crate::LnsDecisionEvent) {
        use crate::LnsDecisionEvent as Event;
        match event {
            Event::SearchRunStartedTransition(record) => {
                self.source = Some(SearchSource::Live {
                    visit: record.visit.clone(),
                });
            }
            // A step declares the execution context for subsequent decisions.
            Event::StepDecision(record) => {
                self.execution = record.identity.execution;
            }
            // The transition declares its own authority; honouring it is what
            // keeps a trajectory-local result from becoming the live visit.
            Event::AppliedStateTransition(record) => {
                if let Some(source) = self.source.as_mut() {
                    match record.disposition.authority() {
                        SearchStateAuthority::LiveCurrent => {
                            source.advance_live(record.result_visit.clone());
                        }
                        SearchStateAuthority::TrajectoryLocal => {
                            source.open_trajectory(record.result_visit.clone());
                        }
                    }
                }
            }
            Event::TrajectoryInstallationTransition(record) => {
                if let Some(source) = self.source.as_mut() {
                    source.close_trajectory(Some(record.result_visit.clone()));
                }
            }
            Event::SearchableRestoreTransition(record) => {
                if let (Some(source), Some(result)) =
                    (self.source.as_mut(), record.result_visit.as_ref())
                {
                    source.restore_established(record.authority, result.clone());
                }
            }
            Event::PreLnsSelectionTransition(record) => {
                if let (Some(source), Some(result)) =
                    (self.source.as_mut(), record.resulting_visit.as_ref())
                {
                    source.advance_live(result.clone());
                }
            }
            // Evidence records that observe the lifecycle without moving it.
            Event::Predecision(_)
            | Event::OperatorVisit(_)
            | Event::ProposalRefinementLineage(_)
            | Event::TrialRollbackTransition(_)
            | Event::ProposalDecision(_)
            | Event::BestPromotion(_)
            | Event::TrajectoryCommit(_)
            | Event::ArchiveAction(_)
            | Event::TerminalReturnedStateTransition(_) => {}
        }
    }

    /// The source a decision in the currently declared execution context is
    /// taken against, once the run-start anchor has been observed.
    #[must_use]
    pub fn decision_source(&self) -> Option<&SearchStateVisitIdentity> {
        self.source
            .as_ref()
            .map(|source| source.for_execution(self.execution))
    }

    /// The state search is operating on right now, once anchored.
    #[must_use]
    pub fn currently_searched(&self) -> Option<&SearchStateVisitIdentity> {
        self.source.as_ref().map(SearchSource::currently_searched)
    }

    /// The replayed source, for consumers that need the full state.
    #[must_use]
    pub const fn source(&self) -> Option<&SearchSource> {
        self.source.as_ref()
    }

    /// The execution context declared by the most recent step decision.
    #[must_use]
    pub const fn execution(&self) -> crate::LnsDecisionExecutionContext {
        self.execution
    }
}

/// First record anchoring visit zero and validated entry state.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SearchRunStartedTransition {
    /// Always record ordinal zero.
    pub record_ordinal: DecisionRecordOrdinal,
    /// Run-qualified visit zero.
    pub visit: SearchStateVisitIdentity,
    /// Validated initial current score.
    pub initial_score: EvaluatedScore,
    /// Optional stable initial state fingerprint.
    pub initial_fingerprint: Option<StateFingerprint>,
}

/// Success-only rollback after one non-stale proposal trial.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TrialRollbackTransition {
    /// Gap-free online record ordinal.
    pub record_ordinal: DecisionRecordOrdinal,
    /// Exact proposal occurrence trial-applied and rolled back.
    pub proposal: LnsProposalDecisionIdentity,
    /// Searchable source restored by rollback.
    pub source_visit: SearchStateVisitIdentity,
}

/// Kind and authority of a restore transition.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SearchableRestoreKind {
    /// Exploration root restore.
    ExplorationRoot,
    /// Elite archive restart restore.
    Archive,
    /// Failed installation of a selected speculative trajectory.
    TrajectoryInstallation,
    /// Resumable compensation after a failed searchable restore.
    Compensation,
}

/// Canonical restore outcome with advancement only on validated success.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SearchableRestoreOutcome {
    /// Requested state was restored and validated.
    Restored,
    /// Restore was skipped because no eligible state existed.
    Skipped,
    /// Domain did not support or rejected the restore.
    Failed,
    /// Installed state failed score or fingerprint validation.
    Mismatched,
    /// A compensating restore succeeded and search may resume.
    Compensated,
}

/// What a restore attempt did to the searchable state.
///
/// The compensation rule keys off DISTURBANCE, not off success. Both the
/// recorder and the validator previously derived "needs compensation" as
/// "outcome is not a success", which folded `Skipped` -- an attempt that never
/// touched the state, such as an archive restart with no eligible entry -- into
/// the disturbed case, and then rejected the next restore for failing to
/// compensate something that had not happened.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RestoreDisposition {
    /// A new searchable visit was established.
    Established,
    /// The attempt left searchable state untouched; nothing to compensate.
    Undisturbed,
    /// The attempt may have left searchable state disturbed; a compensation must follow.
    Disturbed,
}

impl From<crate::LnsLifecycleRestoreOutcome> for SearchableRestoreOutcome {
    fn from(outcome: crate::LnsLifecycleRestoreOutcome) -> Self {
        match outcome {
            crate::LnsLifecycleRestoreOutcome::Restored => Self::Restored,
            crate::LnsLifecycleRestoreOutcome::CompensatedLatestAccepted
            | crate::LnsLifecycleRestoreOutcome::CompensatedPreviousState => Self::Compensated,
            crate::LnsLifecycleRestoreOutcome::ScoreMismatch
            | crate::LnsLifecycleRestoreOutcome::FingerprintMismatch => Self::Mismatched,
            crate::LnsLifecycleRestoreOutcome::NotAttempted
            | crate::LnsLifecycleRestoreOutcome::NoEligibleEntry => Self::Skipped,
            crate::LnsLifecycleRestoreOutcome::Unsupported
            | crate::LnsLifecycleRestoreOutcome::Rejected => Self::Failed,
        }
    }
}

impl SearchableRestoreOutcome {
    pub(in crate::lns) const fn leaves_unverified_state(self, recovery: Self) -> bool {
        matches!(
            (self, recovery),
            (
                Self::Mismatched,
                Self::Skipped | Self::Failed | Self::Mismatched
            ) | (Self::Failed, Self::Mismatched)
        )
    }

    /// What this outcome did to the searchable state.
    ///
    /// Matched exhaustively with no `_` arm, so a new outcome must declare its
    /// disposition rather than inheriting whichever side a wildcard covers.
    #[must_use]
    pub const fn disposition(self) -> RestoreDisposition {
        match self {
            Self::Restored | Self::Compensated => RestoreDisposition::Established,
            Self::Skipped => RestoreDisposition::Undisturbed,
            Self::Failed | Self::Mismatched => RestoreDisposition::Disturbed,
        }
    }
}

/// One searchable restore attempt in actual orchestration order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SearchableRestoreTransition {
    /// Gap-free online record ordinal.
    pub record_ordinal: DecisionRecordOrdinal,
    /// Stable restore-attempt ordinal for compensation joins.
    pub attempt_ordinal: u64,
    /// Restore role.
    pub kind: SearchableRestoreKind,
    /// Authority of the state after a successful restore.
    pub authority: SearchStateAuthority,
    /// Searchable state before the attempt.
    pub before_visit: SearchStateVisitIdentity,
    /// Archive/root origin visit when known.
    pub source_visit: Option<SearchStateVisitIdentity>,
    /// Failed attempt compensated by this record, when applicable.
    pub compensates_attempt_ordinal: Option<u64>,
    /// Explicit result category.
    pub outcome: SearchableRestoreOutcome,
    /// Newly established visit only for validated searchable success.
    pub result_visit: Option<SearchStateVisitIdentity>,
}

/// Winning trajectory installation into the preserved live state.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TrajectoryInstallationTransition {
    /// Gap-free online record ordinal.
    pub record_ordinal: DecisionRecordOrdinal,
    /// Winning trajectory terminal state.
    pub trajectory_terminal_source_visit: SearchStateVisitIdentity,
    /// Preserved live state before installation.
    pub before_live_visit: SearchStateVisitIdentity,
    /// Newly established live searchable state.
    pub result_visit: SearchStateVisitIdentity,
    /// Solver-owned exploration phase occurrence.
    pub phase_instance_ordinal: u64,
    /// Winning trajectory occurrence.
    pub trajectory_ordinal: u64,
}

pub(super) fn terminal_restore_left_residue(
    requested: Option<crate::LnsLifecycleRestoreOutcome>,
    compensation: Option<crate::LnsLifecycleRestoreOutcome>,
) -> bool {
    requested
        .zip(compensation)
        .is_some_and(|(primary, recovery)| {
            use crate::LnsLifecycleRestoreOutcome::{
                FingerprintMismatch, NotAttempted, Rejected, ScoreMismatch, Unsupported,
            };
            let attempted = matches!(
                primary,
                FingerprintMismatch | ScoreMismatch | Rejected | Unsupported
            );
            let valid_compensation = matches!(
                recovery,
                FingerprintMismatch | ScoreMismatch | NotAttempted | Rejected | Unsupported
            );
            attempted
                && valid_compensation
                && SearchableRestoreOutcome::from(primary).leaves_unverified_state(recovery.into())
        })
}

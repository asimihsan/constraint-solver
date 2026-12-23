// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Pure archive-aware iteration schedule bounds.

use crate::LnsOptions;

use super::LnsArchiveOptions;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::lns) struct MaximalProposalSchedule {
    ordinary_iterations: u64,
    startup_phases: u64,
    restart_phases: u64,
}

impl MaximalProposalSchedule {
    pub(in crate::lns) const fn ordinary_iterations(self) -> u64 {
        self.ordinary_iterations
    }

    pub(in crate::lns) const fn startup_phases(self) -> u64 {
        self.startup_phases
    }

    pub(in crate::lns) const fn restart_phases(self) -> u64 {
        self.restart_phases
    }
}

/// Returns whether the configured archive trigger is due after this many
/// consecutive non-improving iterations.
pub(super) const fn restart_due_after_non_improving(
    options: &LnsArchiveOptions,
    non_improving_iterations: u64,
) -> bool {
    options.restarts() && non_improving_iterations >= options.restart_after_non_improving_iterations
}

/// Bounds ordinary work and the maximally restart-dense phase schedule.
///
/// This assumes every completed iteration can populate an archive entry and
/// then satisfy the configured restart trigger. A successful restore schedules
/// restart exploration on the following iteration, matching orchestration.
/// A barren phase falls through to ordinary work at the same iteration, so
/// ordinary work retains the full completed horizon even when phases occur.
#[expect(
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    reason = "floor division counts complete stagnation windows before the final horizon"
)]
pub(in crate::lns) const fn maximal_schedule(options: &LnsOptions) -> MaximalProposalSchedule {
    let horizon = options.budget.effective_iteration_bound();
    let startup_phases = if horizon > 0 && options.exploration.startup_iterations > 0 {
        1
    } else {
        0
    };
    let restart_phases = if horizon > 0
        && options.archive.restarts()
        && options.exploration.restart_iterations > 0
    {
        (horizon - 1) / options.archive.restart_after_non_improving_iterations
    } else {
        0
    };
    MaximalProposalSchedule {
        ordinary_iterations: horizon,
        startup_phases,
        restart_phases,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LnsArchiveOptions, LnsExplorationConfig};

    #[test]
    fn barren_phases_and_ordinary_iterations_share_the_completed_horizon() {
        let options = LnsOptions::synthetic(1, 5)
            .with_archive(
                LnsArchiveOptions::elite(1).with_restart_after_non_improving_iterations(1),
            )
            .with_exploration(
                LnsExplorationConfig::disabled()
                    .with_startup_iterations(2)
                    .with_restart_iterations(2),
            );
        assert_eq!(
            maximal_schedule(&options),
            MaximalProposalSchedule {
                ordinary_iterations: 5,
                startup_phases: 1,
                restart_phases: 4,
            }
        );
    }

    #[test]
    fn checkpoint_and_archive_trigger_bound_the_first_restart() {
        let options = LnsOptions::synthetic(1, 10)
            .with_checkpoint_iterations(3)
            .with_archive(
                LnsArchiveOptions::elite(1).with_restart_after_non_improving_iterations(3),
            )
            .with_exploration(LnsExplorationConfig::disabled().with_restart_iterations(1));
        assert_eq!(
            maximal_schedule(&options),
            MaximalProposalSchedule {
                ordinary_iterations: 3,
                startup_phases: 0,
                restart_phases: 0,
            }
        );
    }

    #[test]
    #[expect(
        clippy::excessive_nesting,
        reason = "the exhaustive Cartesian schedule oracle keeps every policy dimension explicit"
    )]
    fn constant_time_schedule_matches_iterative_oracle_exhaustively() {
        for horizon in 0..=20 {
            for checkpoint in [None, Some(0), Some(1), Some(7), Some(21)] {
                for capacity in [0, 1] {
                    for threshold in 0..=6 {
                        for startup_budget in [0, 1] {
                            for restart_budget in [0, 1] {
                                let mut options = LnsOptions::synthetic(1, horizon).with_archive(
                                    LnsArchiveOptions::elite(capacity)
                                        .with_restart_after_non_improving_iterations(threshold),
                                );
                                options.budget.checkpoint_iterations = checkpoint;
                                options = options.with_exploration(
                                    LnsExplorationConfig::disabled()
                                        .with_startup_iterations(startup_budget)
                                        .with_restart_iterations(restart_budget),
                                );
                                assert_eq!(
                                    maximal_schedule(&options),
                                    iterative_oracle(&options),
                                    "horizon={horizon} checkpoint={checkpoint:?} capacity={capacity} threshold={threshold} startup={startup_budget} restart={restart_budget}",
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn constant_time_schedule_handles_u64_max_boundaries() {
        let dense = LnsOptions::synthetic(1, u64::MAX)
            .with_archive(
                LnsArchiveOptions::elite(1).with_restart_after_non_improving_iterations(1),
            )
            .with_exploration(
                LnsExplorationConfig::disabled()
                    .with_startup_iterations(1)
                    .with_restart_iterations(1),
            );
        assert_eq!(
            maximal_schedule(&dense),
            MaximalProposalSchedule {
                ordinary_iterations: u64::MAX,
                startup_phases: 1,
                restart_phases: u64::MAX - 1,
            }
        );

        let latest = LnsOptions::synthetic(1, u64::MAX)
            .with_archive(
                LnsArchiveOptions::elite(1)
                    .with_restart_after_non_improving_iterations(u64::MAX - 1),
            )
            .with_exploration(LnsExplorationConfig::disabled().with_restart_iterations(1));
        assert_eq!(
            maximal_schedule(&latest),
            MaximalProposalSchedule {
                ordinary_iterations: u64::MAX,
                startup_phases: 0,
                restart_phases: 1,
            }
        );

        let disabled = LnsOptions::synthetic(1, u64::MAX)
            .with_archive(LnsArchiveOptions::disabled())
            .with_exploration(LnsExplorationConfig::disabled().with_restart_iterations(1));
        assert_eq!(
            maximal_schedule(&disabled),
            MaximalProposalSchedule {
                ordinary_iterations: u64::MAX,
                startup_phases: 0,
                restart_phases: 0,
            }
        );
    }

    #[test]
    fn every_committed_and_barren_phase_mixture_fits_the_same_bounds() {
        for horizon in 0..=8 {
            for checkpoint in [None, Some(0), Some(3), Some(9)] {
                let mut options = LnsOptions::synthetic(1, horizon)
                    .with_archive(
                        LnsArchiveOptions::elite(1).with_restart_after_non_improving_iterations(2),
                    )
                    .with_exploration(
                        LnsExplorationConfig::disabled()
                            .with_startup_iterations(1)
                            .with_restart_iterations(1),
                    );
                options.budget.checkpoint_iterations = checkpoint;
                let bound = maximal_schedule(&options);
                for committed in 0..(1_u64 << horizon) {
                    let actual = iterative_schedule(&options, committed);
                    assert!(actual.ordinary_iterations <= bound.ordinary_iterations);
                    assert!(actual.startup_phases <= bound.startup_phases);
                    assert!(actual.restart_phases <= bound.restart_phases);
                }
                assert_eq!(
                    iterative_oracle(&options),
                    bound,
                    "all-barren phases attain the full ordinary-work bound"
                );
            }
        }
    }

    fn iterative_oracle(options: &LnsOptions) -> MaximalProposalSchedule {
        iterative_schedule(options, 0)
    }

    fn iterative_schedule(options: &LnsOptions, committed_phases: u64) -> MaximalProposalSchedule {
        let horizon = options.budget.effective_iteration_bound();
        let mut schedule = MaximalProposalSchedule::default();
        let mut non_improving = 0;
        let mut restart_pending = false;
        for iteration in 0..horizon {
            let phase = if iteration == 0 && options.exploration.startup_iterations > 0 {
                schedule.startup_phases += 1;
                true
            } else if restart_pending && options.exploration.restart_iterations > 0 {
                schedule.restart_phases += 1;
                true
            } else {
                false
            };
            restart_pending = false;
            if !phase || committed_phases & (1_u64 << iteration) == 0 {
                schedule.ordinary_iterations += 1;
            }
            non_improving += 1;
            if restart_due_after_non_improving(&options.archive, non_improving) {
                non_improving = 0;
                restart_pending = options.exploration.restart_iterations > 0;
            }
        }
        schedule
    }
}

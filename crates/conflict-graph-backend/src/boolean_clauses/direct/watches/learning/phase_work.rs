// SPDX-License-Identifier: MPL-2.0

/// Charged work by phase, including partial work at a cutoff.
#[derive(Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct LearningPhaseWork {
    /// Input normalization, initial watches and activities.
    pub preparation: u64,
    /// Selecting and assigning decisions, including the terminal scan.
    pub selection: u64,
    /// Watched propagation outside preparation.
    pub propagation: u64,
    /// First-UIP analysis and checking that the learned clause asserts.
    pub analysis: u64,
    /// Removing trail entries during backjumps.
    pub undo: u64,
}

#[derive(Default)]
pub(super) enum Phase {
    #[default]
    Preparation,
    Selection,
    Propagation,
    Analysis,
    Undo,
}

#[derive(Default)]
pub(super) struct PhaseMeter {
    totals: LearningPhaseWork,
    phase: Phase,
    checkpoint: u64,
}

impl PhaseMeter {
    pub(super) fn enter(&mut self, next: Phase, work: u64) {
        let bucket = match self.phase {
            Phase::Preparation => &mut self.totals.preparation,
            Phase::Selection => &mut self.totals.selection,
            Phase::Propagation => &mut self.totals.propagation,
            Phase::Analysis => &mut self.totals.analysis,
            Phase::Undo => &mut self.totals.undo,
        };
        *bucket += work - self.checkpoint;
        self.checkpoint = work;
        self.phase = next;
    }

    pub(super) fn finish(mut self, work: u64) -> LearningPhaseWork {
        self.enter(Phase::Preparation, work);
        self.totals
    }
}

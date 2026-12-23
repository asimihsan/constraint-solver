// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Caller-owned run sequencing.

use crate::event::RunOrdinal;

/// The sole run-ordinal mint for a caller-owned stream of runs.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RunSequence {
    next: u64,
}

impl RunSequence {
    /// Creates an empty sequence whose first run has ordinal zero.
    pub const fn new() -> Self {
        Self { next: 0 }
    }

    /// Starts one run and advances the sequence exactly once.
    pub fn start_run<Configuration: Clone + Eq>(
        &mut self,
        configuration: Configuration,
    ) -> StartedRun<Configuration> {
        let ordinal = RunOrdinal::new(self.next);
        assert!(self.next < u64::MAX, "run ordinal space exhausted");
        self.next += 1;
        StartedRun {
            ordinal,
            configuration,
        }
    }
}

/// Caller-minted run occurrence paired with its full readable configuration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartedRun<Configuration: Clone + Eq> {
    ordinal: RunOrdinal,
    configuration: Configuration,
}

impl<Configuration: Clone + Eq> StartedRun<Configuration> {
    /// Caller-owned run occurrence.
    pub const fn ordinal(&self) -> RunOrdinal {
        self.ordinal
    }

    /// Full readable configuration.
    pub const fn configuration(&self) -> &Configuration {
        &self.configuration
    }

    pub(crate) fn into_parts(self) -> (RunOrdinal, Configuration) {
        (self.ordinal, self.configuration)
    }
}

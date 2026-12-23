// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Which of a solve's contradictions is kept, and how it is published.
//!
//! Separate from termination because the two answer different questions: a
//! traversal stops for one reason, and it retains one chain out of many for
//! another. Nothing here decides when to stop.

use serde::{Deserialize, Serialize};

use super::{CandidateSelectionContradiction, CandidateSelectionContradictionAbsence};

/// Which of a solve's contradictions is kept.
///
/// A solve derives many contradictions and reports one. Which one is a policy,
/// not a detail: the first, the last, and the shortest are all defensible and
/// all produce a different diagnosis from the same solve. A reader holding a
/// chain cannot interpret it without knowing the rule that selected it, so the
/// rule travels with the chain.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CandidateSelectionContradictionRetention {
    /// Keep the first contradiction derived.
    ///
    /// The default, and the cheapest: once a chain is held, no later
    /// contradiction is sealed at all.
    #[default]
    FirstObserved,
    /// Keep the most recent contradiction derived, so the retained chain is the
    /// one nearest where the solve stopped.
    LastObserved,
    /// Keep the contradiction with the fewest transitions.
    ///
    /// The smallest derivation the solve found, which is usually the one a
    /// reader can follow — at the cost of sealing every contradiction that
    /// beats the one held.
    ShortestChain,
}

/// Bounded contradiction retention, independent from traversal termination.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CandidateSelectionRetainedContradiction {
    /// One sealed logical chain is retained, and the rule that selected it.
    ///
    /// The policy sits inside this variant rather than beside the disposition
    /// because a retained chain always has a rule that chose it and an absent
    /// one never does. A backend with no retention concept cannot construct
    /// this variant at all, so it is never asked to name a policy it does not
    /// have.
    Replayable {
        /// The rule that selected this chain over the solve's others.
        retention: CandidateSelectionContradictionRetention,
        /// The sealed chain.
        chain: Box<CandidateSelectionContradiction>,
    },
    /// No complete chain is retained, with an explicit reason.
    Absent(CandidateSelectionContradictionAbsence),
}

/// One sealed chain together with the rule that selected it.
///
/// A named pair rather than a tuple, because both halves are published and a
/// caller reading `.0` would have to remember which is which.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RetainedChain {
    /// The rule that selected this chain over the solve's others.
    pub retention: CandidateSelectionContradictionRetention,
    /// The sealed chain.
    pub chain: Box<CandidateSelectionContradiction>,
}

impl CandidateSelectionRetainedContradiction {
    /// Projects a completed traversal's retention from its sealed chain.
    ///
    /// The absence reason comes from the counters, so a traversal that emptied
    /// a domain reports [`CandidateSelectionContradictionAbsence::InferenceNotRetained`]
    /// and can never claim nothing was observed.
    #[must_use]
    pub fn from_completed_work(
        chain: Option<RetainedChain>,
        work: &crate::CandidateSelectionSearchWork,
    ) -> Self {
        chain.map_or_else(
            || {
                Self::Absent(CandidateSelectionContradictionAbsence::from_observed_work(
                    work,
                ))
            },
            |retained| Self::Replayable {
                retention: retained.retention,
                chain: retained.chain,
            },
        )
    }

    /// Projects retention for a traversal that publishes no work counters.
    #[must_use]
    pub fn from_uncounted_traversal(chain: Option<RetainedChain>) -> Self {
        chain.map_or(
            Self::Absent(CandidateSelectionContradictionAbsence::CountersUnavailable),
            |retained| Self::Replayable {
                retention: retained.retention,
                chain: retained.chain,
            },
        )
    }
}

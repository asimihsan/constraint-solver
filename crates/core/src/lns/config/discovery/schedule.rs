// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use crate::LnsConfigResetScope;
use crate::lns::config::rules::LnsConfigRule as Rule;

#[derive(Clone, Copy)]
pub(super) enum ScheduleFamily {
    PreLns,
    ProposalRefiner,
}

impl ScheduleFamily {
    pub(super) const ALL: [Self; 2] = [Self::PreLns, Self::ProposalRefiner];

    pub(super) const fn root(self) -> &'static str {
        match self {
            Self::PreLns => "pre_lns_operators",
            Self::ProposalRefiner => "proposal_refiners",
        }
    }

    pub(super) const fn entry_type_id(self) -> &'static str {
        match self {
            Self::PreLns => "pre-lns-schedule-entry/v1",
            Self::ProposalRefiner => "proposal-refinement-schedule-entry/v1",
        }
    }

    pub(super) const fn retained_field(self) -> &'static str {
        match self {
            Self::PreLns => "max_drafts_per_visit",
            Self::ProposalRefiner => "max_outputs_per_input",
        }
    }

    pub(super) const fn reset_scope(self) -> &'static str {
        match self {
            Self::PreLns => "per-visit",
            Self::ProposalRefiner => "per-input",
        }
    }

    pub(super) const fn counter_reset_scope(self) -> LnsConfigResetScope {
        match self {
            Self::PreLns => LnsConfigResetScope::PerNamedVisit,
            Self::ProposalRefiner => LnsConfigResetScope::PerNamedInput,
        }
    }

    pub(super) const fn outcomes(self) -> &'static [&'static str] {
        match self {
            Self::PreLns => &["continue-schedule", "terminate-run"],
            Self::ProposalRefiner => &[
                "drop-input",
                "pass-through-input",
                "rollback-layer-and-pass-through",
                "terminate-run",
            ],
        }
    }

    pub(super) const fn multiplicity_constraint(self) -> Option<Rule> {
        match self {
            Self::PreLns => None,
            Self::ProposalRefiner => Some(Rule::RefinementMultiplicityFitsU64),
        }
    }
}

// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Immutable inputs for one exploration phase occurrence.

use crate::lns::{exploration::LnsExplorationPhaseRequest, memory::LnsMemoryState};
use crate::{EvaluatedScore, MultiLevelAcceptancePolicyState, RepairCapabilities};

#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "phase inputs are shared only by exploration sibling modules"
)]
pub(in crate::lns) struct PhaseInputs<'phase> {
    pub(in crate::lns) request: LnsExplorationPhaseRequest,
    pub(in crate::lns) phase_instance_ordinal: u64,
    pub(in crate::lns) iteration: u64,
    pub(in crate::lns) seed: u64,
    pub(in crate::lns) backend_name: &'phase str,
    pub(in crate::lns) backend_capabilities: RepairCapabilities,
    pub(in crate::lns) current_score: &'phase EvaluatedScore,
    pub(in crate::lns) best_score: &'phase EvaluatedScore,
    pub(in crate::lns) acceptance: &'phase MultiLevelAcceptancePolicyState,
    pub(in crate::lns) memory: &'phase LnsMemoryState,
}

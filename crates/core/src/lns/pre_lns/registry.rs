// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use crate::{LnsOperatorId, PreLnsHeuristic, PreLnsOperatorScheduleConfig};

struct RegisteredHeuristic<P> {
    operator_id: LnsOperatorId,
    implementation: Box<dyn PreLnsHeuristic<P>>,
}

/// Runtime implementations for the pre-LNS lifecycle.
pub struct PreLnsRegistry<P> {
    entries: Vec<RegisteredHeuristic<P>>,
}

impl<P> PreLnsRegistry<P> {
    /// Validates stable, nonempty, unique runtime identities.
    pub fn new(
        implementations: Vec<Box<dyn PreLnsHeuristic<P>>>,
    ) -> Result<Self, PreLnsPreflightError> {
        let mut identities = BTreeSet::new();
        let mut entries = Vec::with_capacity(implementations.len());
        for implementation in implementations {
            let operator_id = implementation.operator_id().clone();
            if operator_id.as_str().is_empty() {
                return Err(PreLnsPreflightError::EmptyRuntimeId);
            }
            if !identities.insert(operator_id.clone()) {
                return Err(PreLnsPreflightError::DuplicateRuntimeId { operator_id });
            }
            entries.push(RegisteredHeuristic {
                operator_id,
                implementation,
            });
        }
        Ok(Self { entries })
    }

    /// Atomically joins all enabled schedule visits to exact runtime implementations.
    pub fn preflight(
        &self,
        schedule: &PreLnsOperatorScheduleConfig,
    ) -> Result<PreLnsBinding, PreLnsPreflightError> {
        let runtime_indices = self
            .entries
            .iter()
            .enumerate()
            .map(|(index, entry)| (entry.operator_id.clone(), index))
            .collect::<BTreeMap<_, _>>();
        let mut visits = Vec::new();
        for (schedule_slot, configured) in schedule.entries.iter().enumerate() {
            if !configured.enabled {
                continue;
            }
            let Some(&registry_index) = runtime_indices.get(&configured.operator_id) else {
                return Err(PreLnsPreflightError::MissingEnabledRuntime {
                    operator_id: configured.operator_id.clone(),
                    schedule_slot,
                });
            };
            let runtime_maximum = self.entries[registry_index]
                .implementation
                .max_drafts_per_visit();
            if runtime_maximum != configured.max_drafts_per_visit {
                return Err(PreLnsPreflightError::MultiplicityMismatch {
                    operator_id: configured.operator_id.clone(),
                    configured: configured.max_drafts_per_visit,
                    runtime: runtime_maximum,
                });
            }
            if runtime_maximum == 0 {
                return Err(PreLnsPreflightError::ZeroMultiplicity {
                    operator_id: configured.operator_id.clone(),
                });
            }
            visits.push(PreLnsVisitBinding {
                schedule_slot,
                semantic_ordinal: u64::try_from(visits.len()).map_err(|_error| {
                    PreLnsPreflightError::ResourceArithmeticOverflow {
                        field: "semantic-visit-ordinal".to_owned(),
                    }
                })?,
                registry_index,
                operator_id: configured.operator_id.clone(),
                config: configured.clone(),
            });
        }
        Ok(PreLnsBinding { visits })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct PreLnsVisitBinding {
    schedule_slot: usize,
    semantic_ordinal: u64,
    registry_index: usize,
    operator_id: LnsOperatorId,
    config: crate::PreLnsOperatorScheduleEntry,
}

impl PreLnsVisitBinding {
    pub(super) const fn schedule_slot(&self) -> usize {
        self.schedule_slot
    }
    pub(super) const fn semantic_ordinal(&self) -> u64 {
        self.semantic_ordinal
    }
    pub(super) const fn registry_index(&self) -> usize {
        self.registry_index
    }
    pub(super) const fn operator_id(&self) -> &LnsOperatorId {
        &self.operator_id
    }
    pub(super) const fn config(&self) -> &crate::PreLnsOperatorScheduleEntry {
        &self.config
    }
}

/// Opaque preflight-validated pre-LNS schedule binding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreLnsBinding {
    visits: Vec<PreLnsVisitBinding>,
}

impl PreLnsBinding {
    pub(super) fn visits(&self) -> &[PreLnsVisitBinding] {
        &self.visits
    }
    /// Enabled runtime identities in canonical schedule order.
    pub fn operator_ids(&self) -> impl ExactSizeIterator<Item = &LnsOperatorId> {
        self.visits.iter().map(|visit| &visit.operator_id)
    }
}

/// Public atomic composition mechanism for both caller-defined lifecycle families.
pub struct OperatorLifecycleRegistries<P> {
    pre_lns: PreLnsRegistry<P>,
    refinement: crate::ProposalRefinerRegistry<P>,
}

impl<P> OperatorLifecycleRegistries<P> {
    /// Constructs the single registry bundle used by registry-bearing front doors.
    #[must_use]
    pub const fn new(
        pre_lns: PreLnsRegistry<P>,
        refinement: crate::ProposalRefinerRegistry<P>,
    ) -> Self {
        Self {
            pre_lns,
            refinement,
        }
    }

    pub(in crate::lns) fn preflight(
        &self,
        options: &crate::LnsOptions,
    ) -> Result<OperatorLifecycleBindings, crate::LnsRunError> {
        // Both immutable preflights complete before either runtime may execute.
        let pre_lns = self.pre_lns.preflight(&options.pre_lns_operators)?;
        let refinement = self.refinement.preflight(&options.proposal_refiners)?;
        Ok(OperatorLifecycleBindings {
            pre_lns,
            refinement,
        })
    }

    pub(in crate::lns) const fn runtime_parts(
        &mut self,
    ) -> (
        &mut PreLnsRegistry<P>,
        &mut crate::ProposalRefinerRegistry<P>,
    ) {
        (&mut self.pre_lns, &mut self.refinement)
    }
}

/// Atomic validated bindings for both lifecycle families.
pub struct OperatorLifecycleBindings {
    pre_lns: PreLnsBinding,
    refinement: crate::ProposalRefinementBinding,
}

impl OperatorLifecycleBindings {
    pub(in crate::lns) fn into_parts(self) -> (PreLnsBinding, crate::ProposalRefinementBinding) {
        (self.pre_lns, self.refinement)
    }
}

/// Invalid pre-LNS runtime registry or schedule binding.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum PreLnsPreflightError {
    /// An enabled schedule omitted its concrete retained-snapshot byte ceiling.
    #[error("enabled pre-LNS schedule requires a nonzero retained-snapshot byte ceiling")]
    MissingSnapshotByteCeiling,
    /// Checked resource-admission arithmetic overflowed.
    #[error("pre-LNS resource admission overflowed for {field}")]
    ResourceArithmeticOverflow {
        /// Named admitted resource field.
        field: String,
    },
    /// Runtime identity is empty.
    #[error("pre-LNS runtime identity is empty")]
    EmptyRuntimeId,
    /// Runtime identity occurs more than once.
    #[error("duplicate pre-LNS runtime identity {operator_id}")]
    DuplicateRuntimeId {
        /// Repeated stable identity.
        operator_id: LnsOperatorId,
    },
    /// Enabled schedule entry has no implementation.
    #[error("enabled pre-LNS heuristic {operator_id} at slot {schedule_slot} is not registered")]
    MissingEnabledRuntime {
        /// Missing stable identity.
        operator_id: LnsOperatorId,
        /// Configured schedule slot.
        schedule_slot: usize,
    },
    /// Runtime and serialized multiplicities disagree.
    #[error(
        "pre-LNS heuristic {operator_id} declares runtime multiplicity {runtime}, configured {configured}"
    )]
    MultiplicityMismatch {
        /// Stable runtime/config identity.
        operator_id: LnsOperatorId,
        /// Serialized maximum.
        configured: u64,
        /// Runtime-declared maximum.
        runtime: u64,
    },
    /// Enabled heuristic cannot declare zero output multiplicity.
    #[error("pre-LNS heuristic {operator_id} declares zero output multiplicity")]
    ZeroMultiplicity {
        /// Stable runtime/config identity.
        operator_id: LnsOperatorId,
    },
}

pub(super) fn registered_mut<P>(
    registry: &mut PreLnsRegistry<P>,
    index: usize,
) -> Option<(&LnsOperatorId, &mut dyn PreLnsHeuristic<P>)> {
    registry.entries.get_mut(index).map(|entry| {
        let implementation: &mut dyn PreLnsHeuristic<P> = entry.implementation.as_mut();
        (&entry.operator_id, implementation)
    })
}

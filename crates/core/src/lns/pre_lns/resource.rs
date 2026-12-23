// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Resource-envelope schema implemented by this build.
pub const PRE_LNS_RESOURCE_LIMITS_SCHEMA_VERSION: u32 = 1;

/// Admitted canonical bytes for one retained pre-LNS selection record.
///
/// Runtime serialization remains measured exactly and fails closed if a caller's
/// variable-length identities or evidence references exceed this per-visit envelope.
pub const PRE_LNS_MAX_CANONICAL_SELECTION_RECORD_BYTES: u64 = 64 * 1024;

/// Typed availability of a platform or domain measurement.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "availability", content = "value", rename_all = "kebab-case")]
pub enum MeasurementAvailability<T> {
    /// Exact measured value.
    Measured(T),
    /// Capability is unavailable and is never guessed as zero.
    Unavailable {
        /// Stable explanation of the unavailable capability.
        reason: String,
    },
}

/// Exact observed deterministic pre-LNS resources.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PreLnsObservedResources {
    /// Invoked enabled visits.
    pub visits: u64,
    /// Canonically normalized drafts.
    pub normalized_drafts: u64,
    /// Reversible trial applications.
    pub trial_applies: u64,
    /// Selected applications.
    pub selected_applies: u64,
    /// Infallible undo calls.
    pub undo_calls: u64,
    /// Retained visit-selection records.
    pub retained_selection_records: u64,
    /// Exact canonical serialized evidence bytes.
    pub canonical_evidence_bytes: u64,
    /// Measured retained snapshot bytes, or unavailable capability.
    pub retained_snapshot_bytes: MeasurementAvailability<u64>,
    /// Number of retained snapshots for which byte measurement was requested.
    pub retained_snapshot_observations: u64,
}

impl Default for PreLnsObservedResources {
    fn default() -> Self {
        Self {
            visits: 0,
            normalized_drafts: 0,
            trial_applies: 0,
            selected_applies: 0,
            undo_calls: 0,
            retained_selection_records: 0,
            canonical_evidence_bytes: 0,
            retained_snapshot_bytes: MeasurementAvailability::Unavailable {
                reason: "domain snapshot-byte capability was not observed".to_owned(),
            },
            retained_snapshot_observations: 0,
        }
    }
}

/// Versioned admitted deterministic maxima and observed counters.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PreLnsResourceLimitsV1 {
    /// Embedded schema version.
    pub schema_version: u32,
    /// Maximum enabled visits.
    pub max_configured_visits: u64,
    /// Maximum normalized drafts.
    pub max_normalized_drafts: u64,
    /// Maximum trial applications.
    pub max_trial_applies: u64,
    /// Maximum selected applications.
    pub max_selected_applies: u64,
    /// Maximum undo calls.
    pub max_undo_calls: u64,
    /// Maximum retained selection records.
    pub max_retained_selection_records: u64,
    /// Maximum canonical evidence bytes.
    pub max_canonical_evidence_bytes: u64,
    /// Optional admitted retained snapshot-byte ceiling.
    pub max_retained_snapshot_bytes: Option<u64>,
    /// Exact counters observed during execution.
    pub observed: PreLnsObservedResources,
}

impl PreLnsResourceLimitsV1 {
    /// Derives checked admitted maxima from the canonical serialized schedule.
    pub fn derive(
        schedule: &crate::PreLnsOperatorScheduleConfig,
    ) -> Result<Self, crate::PreLnsPreflightError> {
        let enabled = schedule.entries.iter().filter(|entry| entry.enabled);
        let mut visits = 0_u64;
        let mut drafts = 0_u64;
        for entry in enabled {
            visits = visits.checked_add(1).ok_or_else(|| overflow("visits"))?;
            drafts = drafts
                .checked_add(entry.max_drafts_per_visit)
                .ok_or_else(|| overflow("drafts"))?;
        }
        let max_canonical_evidence_bytes = visits
            .checked_mul(PRE_LNS_MAX_CANONICAL_SELECTION_RECORD_BYTES)
            .ok_or_else(|| overflow("canonical-evidence-bytes"))?;
        let max_retained_snapshot_bytes = if visits == 0 {
            None
        } else if schedule.max_retained_snapshot_bytes == 0 {
            return Err(crate::PreLnsPreflightError::MissingSnapshotByteCeiling);
        } else {
            Some(schedule.max_retained_snapshot_bytes)
        };
        Ok(Self {
            schema_version: PRE_LNS_RESOURCE_LIMITS_SCHEMA_VERSION,
            max_configured_visits: visits,
            max_normalized_drafts: drafts,
            max_trial_applies: drafts,
            max_selected_applies: visits,
            max_undo_calls: drafts
                .checked_add(visits)
                .ok_or_else(|| overflow("undo-calls"))?,
            max_retained_selection_records: visits,
            max_canonical_evidence_bytes,
            max_retained_snapshot_bytes,
            observed: PreLnsObservedResources::default(),
        })
    }

    pub(in crate::lns) fn observe(
        &mut self,
        field: &'static str,
        delta: u64,
    ) -> Result<(), crate::PreLnsExecutionError> {
        let (observed, maximum) = match field {
            "visits" => (&mut self.observed.visits, self.max_configured_visits),
            "drafts" => (
                &mut self.observed.normalized_drafts,
                self.max_normalized_drafts,
            ),
            "trials" => (&mut self.observed.trial_applies, self.max_trial_applies),
            "selected" => (
                &mut self.observed.selected_applies,
                self.max_selected_applies,
            ),
            "undos" => (&mut self.observed.undo_calls, self.max_undo_calls),
            "records" => (
                &mut self.observed.retained_selection_records,
                self.max_retained_selection_records,
            ),
            _ => {
                return Err(crate::PreLnsExecutionError::CanonicalSerialization {
                    reason: format!("unknown resource counter {field}"),
                });
            }
        };
        *observed = observed
            .checked_add(delta)
            .ok_or(crate::PreLnsExecutionError::IdentityOverflow)?;
        if *observed > maximum {
            return Err(crate::PreLnsExecutionError::ResourceLimitExceeded {
                field,
                observed: *observed,
                maximum,
            });
        }
        Ok(())
    }

    pub(in crate::lns) const fn finish_evidence_bytes(
        &mut self,
        bytes: u64,
    ) -> Result<(), crate::PreLnsExecutionError> {
        self.observed.canonical_evidence_bytes = bytes;
        if bytes > self.max_canonical_evidence_bytes {
            return Err(crate::PreLnsExecutionError::ResourceLimitExceeded {
                field: "canonical-evidence-bytes",
                observed: bytes,
                maximum: self.max_canonical_evidence_bytes,
            });
        }
        Ok(())
    }

    pub(in crate::lns) fn observe_retained_snapshot_bytes(
        &mut self,
        measured: Option<u64>,
    ) -> Result<(), crate::PreLnsExecutionError> {
        let was_observed = self.observed.retained_snapshot_observations != 0;
        self.observed.retained_snapshot_observations = self
            .observed
            .retained_snapshot_observations
            .checked_add(1)
            .ok_or(crate::PreLnsExecutionError::IdentityOverflow)?;
        if was_observed
            && matches!(
                self.observed.retained_snapshot_bytes,
                MeasurementAvailability::Unavailable { .. }
            )
        {
            return Ok(());
        }
        let Some(bytes) = measured else {
            self.observed.retained_snapshot_bytes = MeasurementAvailability::Unavailable {
                reason: "LnsProblem::retained_snapshot_bytes returned unavailable".to_owned(),
            };
            return Ok(());
        };
        let prior = match self.observed.retained_snapshot_bytes {
            MeasurementAvailability::Measured(prior) => prior,
            MeasurementAvailability::Unavailable { .. } => 0,
        };
        let observed = prior
            .checked_add(bytes)
            .ok_or(crate::PreLnsExecutionError::IdentityOverflow)?;
        self.observed.retained_snapshot_bytes = MeasurementAvailability::Measured(observed);
        if let Some(maximum) = self.max_retained_snapshot_bytes
            && observed > maximum
        {
            return Err(crate::PreLnsExecutionError::ResourceLimitExceeded {
                field: "retained-snapshot-bytes",
                observed,
                maximum,
            });
        }
        Ok(())
    }
}

fn overflow(field: &str) -> crate::PreLnsPreflightError {
    crate::PreLnsPreflightError::ResourceArithmeticOverflow {
        field: field.to_owned(),
    }
}

/// Exact platform/runtime lane admitted for publication evidence.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PreLnsValidationPlatform {
    /// Linux native process-tree execution.
    LinuxNative,
    /// Real Chrome executing the `wasm32-unknown-unknown` artifact.
    ChromeWasm,
}

/// Authoritative source of a peak-RSS observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PreLnsRssMeasurementSource {
    /// Native process and all descendants.
    LinuxProcessTree,
    /// Chrome browser process and all descendants.
    ChromeProcessTree,
}

/// Typed browser containment evidence for an execution lane.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "containment", rename_all = "kebab-case")]
pub enum PreLnsBrowserContainment {
    /// Native execution has no browser process.
    NotApplicable,
    /// Chrome was launched under the measured process-tree root.
    ChromeProcessTree {
        /// Root process ID of the measured Chrome process tree.
        root_process_id: u32,
    },
}

/// Exact retained validation artifact identity.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct PreLnsValidationArtifact {
    /// Stable relative artifact name.
    pub name: String,
    /// Exact retained byte length.
    pub bytes: u64,
    /// Lowercase SHA-256 digest.
    pub sha256: String,
}

/// Immutable preregistration for external publication validation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PreLnsValidationManifestV1 {
    /// Embedded schema version.
    pub schema_version: u32,
    /// External watchdog ceiling.
    pub watchdog_milliseconds: u64,
    /// Process-tree peak RSS ceiling.
    pub peak_rss_bytes: u64,
    /// Retained artifact file-count ceiling.
    pub retained_artifact_files: u64,
    /// Retained artifact byte ceiling.
    pub retained_artifact_bytes: u64,
    /// Whether snapshot byte measurement is mandatory.
    pub require_snapshot_bytes: bool,
    /// Canonical evidence byte ceiling.
    pub canonical_evidence_bytes: u64,
    /// Exact base commit used by every validation lane.
    pub base_commit: String,
    /// Exact native compilation target triple.
    pub native_target_triple: String,
    /// Canonical sorted Cargo feature closure.
    pub features: Vec<String>,
    /// Exact required output inventory.
    pub artifacts: Vec<PreLnsValidationArtifact>,
    /// Required native/browser lane matrix.
    pub platforms: Vec<PreLnsValidationPlatform>,
}

/// Supervisor-owned external observation; solver selection never reads it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PreLnsValidationObservationV1 {
    /// Embedded schema version.
    pub schema_version: u32,
    /// Exact executed command and arguments.
    pub command: Vec<String>,
    /// Typed platform/runtime lane.
    pub platform: PreLnsValidationPlatform,
    /// Process exit code, absent when externally terminated.
    pub process_exit: Option<i32>,
    /// Supervisor-observed watchdog elapsed time.
    pub watchdog_elapsed_milliseconds: MeasurementAvailability<u64>,
    /// Supervisor-observed whole-process-tree peak RSS.
    pub peak_process_tree_rss_bytes: MeasurementAvailability<u64>,
    /// Retained artifact file count.
    pub retained_artifact_files: u64,
    /// Retained artifact bytes.
    pub retained_artifact_bytes: u64,
    /// Exact candidate commit under validation.
    pub candidate_commit: String,
    /// Exact lock/toolchain identity.
    pub toolchain_identity: String,
    /// Exact base commit used by this lane.
    pub base_commit: String,
    /// Exact compilation target triple.
    pub target_triple: String,
    /// Canonical sorted Cargo feature closure.
    pub features: Vec<String>,
    /// Exact retained output inventory.
    pub artifacts: Vec<PreLnsValidationArtifact>,
    /// Source of the peak-RSS measurement.
    pub rss_source: PreLnsRssMeasurementSource,
    /// Browser containment evidence.
    pub browser_containment: PreLnsBrowserContainment,
}

/// Closed reason a preregistered pre-LNS publication candidate is ineligible.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum PreLnsValidationEligibilityError {
    /// Manifest, observation, or solver limits use an unsupported schema.
    #[error("unsupported pre-LNS validation schema")]
    UnsupportedSchema,
    /// Candidate or toolchain identity is empty.
    #[error("pre-LNS validation identity is missing")]
    MissingIdentity,
    /// Typed commits, targets, features, artifacts, or containment did not match preregistration.
    #[error("pre-LNS validation input closure does not match its manifest")]
    InputClosureMismatch,
    /// The required native/browser validation matrix was incomplete or duplicated.
    #[error("pre-LNS validation platform matrix is incomplete or duplicated")]
    PlatformMatrixMismatch,
    /// The supervised process did not exit successfully.
    #[error("pre-LNS validation process did not exit successfully")]
    ProcessFailed,
    /// A required supervisor measurement is unavailable.
    #[error("required pre-LNS validation measurement is unavailable: {field}")]
    MeasurementUnavailable {
        /// Named missing measurement.
        field: &'static str,
    },
    /// A measured value exceeded its preregistered ceiling.
    #[error("pre-LNS validation {field}={observed} exceeds ceiling {maximum}")]
    CeilingExceeded {
        /// Named measured field.
        field: &'static str,
        /// Exact observation.
        observed: u64,
        /// Preregistered ceiling.
        maximum: u64,
    },
}

impl PreLnsValidationManifestV1 {
    /// Validates supervisor-owned observations without affecting solver semantics.
    pub fn validate_publication_candidate(
        &self,
        observation: &PreLnsValidationObservationV1,
        resources: &PreLnsResourceLimitsV1,
    ) -> Result<(), PreLnsValidationEligibilityError> {
        if self.schema_version != PRE_LNS_RESOURCE_LIMITS_SCHEMA_VERSION
            || observation.schema_version != PRE_LNS_RESOURCE_LIMITS_SCHEMA_VERSION
            || resources.schema_version != PRE_LNS_RESOURCE_LIMITS_SCHEMA_VERSION
        {
            return Err(PreLnsValidationEligibilityError::UnsupportedSchema);
        }
        if observation.candidate_commit.trim().is_empty()
            || observation.toolchain_identity.trim().is_empty()
            || observation.base_commit.trim().is_empty()
            || observation.target_triple.trim().is_empty()
            || observation.command.is_empty()
        {
            return Err(PreLnsValidationEligibilityError::MissingIdentity);
        }
        if observation.base_commit != self.base_commit
            || observation.features != self.features
            || observation.artifacts != self.artifacts
            || !self.platforms.contains(&observation.platform)
            || !platform_closure_is_valid(observation, &self.native_target_triple)
        {
            return Err(PreLnsValidationEligibilityError::InputClosureMismatch);
        }
        if observation.process_exit != Some(0_i32) {
            return Err(PreLnsValidationEligibilityError::ProcessFailed);
        }
        validate_measurement(
            "watchdog-milliseconds",
            &observation.watchdog_elapsed_milliseconds,
            self.watchdog_milliseconds,
        )?;
        validate_measurement(
            "peak-process-tree-rss-bytes",
            &observation.peak_process_tree_rss_bytes,
            self.peak_rss_bytes,
        )?;
        validate_ceiling(
            "retained-artifact-files",
            observation.retained_artifact_files,
            self.retained_artifact_files,
        )?;
        validate_ceiling(
            "retained-artifact-bytes",
            observation.retained_artifact_bytes,
            self.retained_artifact_bytes,
        )?;
        validate_ceiling(
            "canonical-evidence-bytes",
            resources.observed.canonical_evidence_bytes,
            self.canonical_evidence_bytes,
        )?;
        if self.require_snapshot_bytes {
            match resources.observed.retained_snapshot_bytes {
                MeasurementAvailability::Measured(bytes) => {
                    if let Some(maximum) = resources.max_retained_snapshot_bytes {
                        validate_ceiling("retained-snapshot-bytes", bytes, maximum)?;
                    }
                }
                MeasurementAvailability::Unavailable { .. } => {
                    return Err(PreLnsValidationEligibilityError::MeasurementUnavailable {
                        field: "retained-snapshot-bytes",
                    });
                }
            }
        }
        Ok(())
    }

    /// Validates exactly one observation for every preregistered platform lane.
    pub fn validate_publication_matrix(
        &self,
        observations: &[PreLnsValidationObservationV1],
        resources: &PreLnsResourceLimitsV1,
    ) -> Result<(), PreLnsValidationEligibilityError> {
        if observations.len() != self.platforms.len() {
            return Err(PreLnsValidationEligibilityError::PlatformMatrixMismatch);
        }
        let mut seen = std::collections::BTreeSet::new();
        for observation in observations {
            self.validate_publication_candidate(observation, resources)?;
            if !seen.insert(observation.platform) {
                return Err(PreLnsValidationEligibilityError::PlatformMatrixMismatch);
            }
        }
        if self
            .platforms
            .iter()
            .all(|platform| seen.contains(platform))
        {
            Ok(())
        } else {
            Err(PreLnsValidationEligibilityError::PlatformMatrixMismatch)
        }
    }
}

fn platform_closure_is_valid(
    observation: &PreLnsValidationObservationV1,
    native_target: &str,
) -> bool {
    match observation.platform {
        PreLnsValidationPlatform::LinuxNative => {
            observation.target_triple == native_target
                && observation.rss_source == PreLnsRssMeasurementSource::LinuxProcessTree
                && observation.browser_containment == PreLnsBrowserContainment::NotApplicable
        }
        PreLnsValidationPlatform::ChromeWasm => {
            observation.target_triple == "wasm32-unknown-unknown"
                && observation.rss_source == PreLnsRssMeasurementSource::ChromeProcessTree
                && matches!(
                    observation.browser_containment,
                    PreLnsBrowserContainment::ChromeProcessTree { .. }
                )
        }
    }
}

const fn validate_measurement(
    field: &'static str,
    availability: &MeasurementAvailability<u64>,
    maximum: u64,
) -> Result<(), PreLnsValidationEligibilityError> {
    match availability {
        MeasurementAvailability::Measured(observed) => validate_ceiling(field, *observed, maximum),
        MeasurementAvailability::Unavailable { .. } => {
            Err(PreLnsValidationEligibilityError::MeasurementUnavailable { field })
        }
    }
}

const fn validate_ceiling(
    field: &'static str,
    observed: u64,
    maximum: u64,
) -> Result<(), PreLnsValidationEligibilityError> {
    if observed > maximum {
        Err(PreLnsValidationEligibilityError::CeilingExceeded {
            field,
            observed,
            maximum,
        })
    } else {
        Ok(())
    }
}

#[cfg(test)]
#[path = "resource_tests.rs"]
mod tests;

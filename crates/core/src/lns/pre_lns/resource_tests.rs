// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn resources() -> PreLnsResourceLimitsV1 {
    PreLnsResourceLimitsV1 {
        schema_version: PRE_LNS_RESOURCE_LIMITS_SCHEMA_VERSION,
        max_configured_visits: 1,
        max_normalized_drafts: 1,
        max_trial_applies: 1,
        max_selected_applies: 1,
        max_undo_calls: 2,
        max_retained_selection_records: 1,
        max_canonical_evidence_bytes: 100,
        max_retained_snapshot_bytes: Some(16),
        observed: PreLnsObservedResources {
            canonical_evidence_bytes: 100,
            retained_snapshot_bytes: MeasurementAvailability::Measured(16),
            ..PreLnsObservedResources::default()
        },
    }
}

fn manifest() -> PreLnsValidationManifestV1 {
    PreLnsValidationManifestV1 {
        schema_version: PRE_LNS_RESOURCE_LIMITS_SCHEMA_VERSION,
        watchdog_milliseconds: 1_000,
        peak_rss_bytes: 1_000_000,
        retained_artifact_files: 2,
        retained_artifact_bytes: 10_000,
        require_snapshot_bytes: true,
        canonical_evidence_bytes: 100,
        base_commit: "budget".to_owned(),
        native_target_triple: "x86_64-unknown-linux-gnu".to_owned(),
        features: vec!["default".to_owned()],
        artifacts: vec![PreLnsValidationArtifact {
            name: "report.json".to_owned(),
            bytes: 10_000,
            sha256: "a".repeat(64),
        }],
        platforms: vec![
            PreLnsValidationPlatform::LinuxNative,
            PreLnsValidationPlatform::ChromeWasm,
        ],
    }
}

fn observation() -> PreLnsValidationObservationV1 {
    PreLnsValidationObservationV1 {
        schema_version: PRE_LNS_RESOURCE_LIMITS_SCHEMA_VERSION,
        command: vec!["mise".to_owned(), "run".to_owned(), "ci".to_owned()],
        platform: PreLnsValidationPlatform::LinuxNative,
        process_exit: Some(0),
        watchdog_elapsed_milliseconds: MeasurementAvailability::Measured(1_000),
        peak_process_tree_rss_bytes: MeasurementAvailability::Measured(1_000_000),
        retained_artifact_files: 2,
        retained_artifact_bytes: 10_000,
        candidate_commit: "abc123".to_owned(),
        toolchain_identity: "rust-1.96.1".to_owned(),
        base_commit: "budget".to_owned(),
        target_triple: "x86_64-unknown-linux-gnu".to_owned(),
        features: vec!["default".to_owned()],
        artifacts: vec![PreLnsValidationArtifact {
            name: "report.json".to_owned(),
            bytes: 10_000,
            sha256: "a".repeat(64),
        }],
        rss_source: PreLnsRssMeasurementSource::LinuxProcessTree,
        browser_containment: PreLnsBrowserContainment::NotApplicable,
    }
}

#[test]
fn publication_limits_accept_n_and_reject_n_plus_one() {
    let manifest = manifest();
    let resources = resources();
    let mut observation = observation();
    assert_eq!(
        manifest.validate_publication_candidate(&observation, &resources),
        Ok(())
    );
    observation.peak_process_tree_rss_bytes = MeasurementAvailability::Measured(1_000_001);
    assert!(matches!(
        manifest.validate_publication_candidate(&observation, &resources),
        Err(PreLnsValidationEligibilityError::CeilingExceeded {
            field: "peak-process-tree-rss-bytes",
            observed: 1_000_001,
            maximum: 1_000_000,
        })
    ));
}

#[test]
fn required_unavailable_measurement_is_ineligible() {
    let manifest = manifest();
    let mut resources = resources();
    resources.observed.retained_snapshot_bytes = MeasurementAvailability::Unavailable {
        reason: "WASM in-process RSS is not a snapshot-byte measurement".to_owned(),
    };
    assert!(matches!(
        manifest.validate_publication_candidate(&observation(), &resources),
        Err(PreLnsValidationEligibilityError::MeasurementUnavailable {
            field: "retained-snapshot-bytes"
        })
    ));
}

#[test]
fn snapshot_measurement_unavailability_is_sticky_in_both_orders() {
    for observations in [[None, Some(4)], [Some(4), None]] {
        let mut resources = resources();
        resources.observed = PreLnsObservedResources::default();
        for measured in observations {
            resources
                .observe_retained_snapshot_bytes(measured)
                .expect("bounded");
        }
        assert!(matches!(
            resources.observed.retained_snapshot_bytes,
            MeasurementAvailability::Unavailable { .. }
        ));
    }
}

#[test]
fn canonical_evidence_admission_is_derived_per_enabled_visit_and_fails_at_n_plus_one() {
    let schedule = crate::PreLnsOperatorScheduleConfig {
        entries: vec![
            crate::PreLnsOperatorScheduleEntry::enabled("seed:a".into(), 1, 1),
            crate::PreLnsOperatorScheduleEntry::enabled("seed:b".into(), 1, 1),
        ],
        max_retained_snapshot_bytes: 0x0010_0000,
    };
    let mut resources = PreLnsResourceLimitsV1::derive(&schedule).expect("bounded");
    let maximum = 2 * PRE_LNS_MAX_CANONICAL_SELECTION_RECORD_BYTES;
    assert_eq!(resources.max_canonical_evidence_bytes, maximum);
    assert_eq!(resources.finish_evidence_bytes(maximum), Ok(()));
    assert!(matches!(
        resources.finish_evidence_bytes(maximum + 1),
        Err(crate::PreLnsExecutionError::ResourceLimitExceeded {
            field: "canonical-evidence-bytes",
            observed,
            maximum: limit,
        }) if observed == maximum + 1 && limit == maximum
    ));
}

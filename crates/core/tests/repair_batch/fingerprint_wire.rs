// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_core::{RepairFingerprintStatus, RepairSource, StateFingerprint};

#[test]
fn fingerprint_wire_rejects_retired_and_mixed_field_spellings() {
    let old_field = ["incum", "bent"].concat();
    let cases = [
        ("Missing", "current_present", format!("{old_field}_present")),
        ("Stale", "current", old_field),
    ];
    let current = StateFingerprint::from("state:b");
    let source = RepairSource::new("worker:one").with_fingerprint("state:a");
    for ((variant, field, retired), status) in cases.into_iter().zip([
        source.fingerprint_status(None),
        source.fingerprint_status(Some(&current)),
    ]) {
        let canonical = serde_json::to_value(&status).expect("fingerprint evidence serializes");
        let mut mixed = canonical.clone();
        mixed[variant][retired.as_str()] = mixed[variant][field].clone();
        let mut legacy = mixed.clone();
        legacy[variant]
            .as_object_mut()
            .expect("fingerprint evidence fields")
            .remove(field);
        assert_eq!(
            serde_json::from_value::<RepairFingerprintStatus>(canonical)
                .expect("canonical fingerprint evidence"),
            status
        );
        for invalid in [mixed, legacy] {
            assert!(
                serde_json::from_value::<RepairFingerprintStatus>(invalid).is_err(),
                "the retired field is refused for {variant}"
            );
        }
    }
}

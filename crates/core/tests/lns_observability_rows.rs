// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Streaming LNS observability row projection tests.

use constraint_solver_core::{
    LnsObservabilityRecord, LnsObservabilityRecords, LnsObservabilityRow, LnsObservabilityRows,
};

#[expect(dead_code, reason = "only shared focus helpers are reused here")]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;
#[path = "support/lns_rich_fixture.rs"]
mod lns_rich_fixture_support;
#[path = "support/observability_json.rs"]
mod observability_json_support;

use lns_rich_fixture_support::{rich_lns_options, rich_lns_report};
use observability_json_support::assert_stable_jsonl_contains;

#[test]
fn collected_rows_require_their_own_schema() {
    let report = rich_lns_report();
    let records = LnsObservabilityRecords::from_report(&report, rich_lns_options());
    let mut wire = serde_json::to_value(&records).expect("collected observability serializes");
    assert_eq!(wire["schema"], "lns-observability-collection-v2");
    assert_eq!(
        serde_json::from_value::<LnsObservabilityRecords>(wire.clone())
            .expect("current collection decodes"),
        records,
    );

    wire["schema"] = serde_json::json!("lns-observability-collection-v1");
    assert!(
        serde_json::from_value::<LnsObservabilityRecords>(wire.clone()).is_err(),
        "the collection rejects its previous schema"
    );
    wire["schema"] = serde_json::json!("lns-observability-v2");
    assert!(
        serde_json::from_value::<LnsObservabilityRecords>(wire.clone()).is_err(),
        "the streaming row discriminator must not authorize a collection"
    );
    wire.as_object_mut()
        .expect("collected wire is an object")
        .remove("schema");
    let error = serde_json::from_value::<LnsObservabilityRecords>(wire)
        .expect_err("the unversioned collection shape is unsupported");
    assert!(error.to_string().contains("missing field `schema`"));
}

#[test]
fn streaming_rows_preserve_order_bytes_and_exact_size_hints() {
    let report = rich_lns_report();
    let options = rich_lns_options();

    let mut sized = LnsObservabilityRows::new(&report, options.clone());
    let mut expected_remaining = 5_usize;
    loop {
        assert_eq!(
            sized.size_hint(),
            (expected_remaining, Some(expected_remaining)),
            "streaming rows should report an exact size hint at every step"
        );
        if sized.next().is_none() {
            break;
        }
        expected_remaining = expected_remaining.saturating_sub(1);
    }
    assert_eq!(
        expected_remaining, 0,
        "the stream should yield exactly the hinted number of rows"
    );

    let rows = LnsObservabilityRows::new(&report, options).collect::<Vec<_>>();
    assert_eq!(
        rows.len(),
        5,
        "stream should yield one run, one iteration, one archive row, two candidate rows"
    );
    let row_kinds = rows
        .iter()
        .map(|row| match row.row() {
            LnsObservabilityRow::RunSummary(_) => "run-summary",
            LnsObservabilityRow::Iteration(_) => "iteration",
            LnsObservabilityRow::Archive(_) => "archive",
            LnsObservabilityRow::Candidate(_) => "candidate",
        })
        .collect::<Vec<_>>();
    assert_eq!(
        row_kinds,
        [
            "run-summary",
            "iteration",
            "archive",
            "candidate",
            "candidate"
        ],
        "streamed row order should preserve run, iteration, archive, candidate order"
    );
    for record in &rows {
        let mut wire = serde_json::to_value(record).expect("versioned row");
        assert_eq!(wire["schema"], "lns-observability-v2");
        assert_eq!(
            serde_json::from_value::<LnsObservabilityRecord>(wire.clone())
                .expect("current row schema"),
            *record
        );
        assert!(
            serde_json::from_value::<LnsObservabilityRecord>(wire["row"].clone()).is_err(),
            "a raw record without its schema must be rejected"
        );
        wire["schema"] = serde_json::json!("lns-observability-v1");
        assert!(
            serde_json::from_value::<LnsObservabilityRecord>(wire).is_err(),
            "the row rejects its previous schema"
        );
    }
    assert_stable_jsonl_contains(
        &rows,
        &[
            (0, "\"run-summary\""),
            (1, "\"iteration\""),
            (2, "\"archive\""),
            (3, "\"candidate\""),
            (4, "\"candidate\""),
            (2, "\"event_kind\":\"inserted\""),
            (2, "\"fingerprint\":\"focus:0\""),
            (3, "\"checker_status\":{\"invalid\":{\"failure_count\":1}}"),
            (4, "\"checker_status\":\"valid\""),
            (3, "\"repair_pool_rank\":0"),
            (4, "\"repair_pool_rank\":1"),
            (3, "\"assignment_fingerprint\""),
            (4, "\"assignment_fingerprint\""),
        ],
    );
    assert_stable_jsonl_contains(
        &rows,
        &[
            (0, "\"latest_accepted_score\""),
            (0, "\"returned_score\""),
            (0, "\"final_state\""),
        ],
    );
}

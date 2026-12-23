// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::{DomainState, Shadow};
use crate::domain_mask::DomainMask;

#[test]
fn shadow_uses_the_original_support_and_survives_restoration() {
    let mut study = Shadow::new(1);
    let blocked = [u64::MAX, 0, 0];
    let open = |words| DomainState::open(DomainMask::from_words(words));
    let first = open(vec![1, 0, 3]);
    let restored_earlier = open(vec![1, 1, 3]);
    let no_support = open(vec![3, 0, 0]);
    let another_support = open(vec![3, 0, 2]);

    assert_eq!(study.scan(0, &first, &blocked).words_examined, 3);
    assert_eq!(study.scan(0, &restored_earlier, &blocked).words_examined, 2);
    assert!(!study.scan(0, &no_support, &blocked).supported);
    assert_eq!(study.scan(0, &first, &blocked).words_examined, 3);
    assert!(study.scan(0, &another_support, &blocked).supported);
    assert!(
        study
            .scan(0, &DomainState::pending(129), &blocked)
            .supported
    );
    study.note_inactive_source();

    let work = study.finish();
    assert_eq!(work.inactive_sources, 1);
    assert_eq!((work.cold_scans, work.hits, work.stale_misses), (1, 3, 2));
    assert_eq!(work.unsupported_scans, 1);
    assert_eq!(work.full_scan_words, 15);
    assert_eq!(work.full_scan_words_on_hits, 6);
    assert_eq!(work.liveness_probes, 5);
    assert_eq!(work.net_avoided_word_checks, 1);
    assert_eq!(work.first_supported_word_counts, [(1, 1), (2, 4)].into());
}

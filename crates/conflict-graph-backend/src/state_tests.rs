// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::{DomainState, DomainStateKind, RestorationFailure, SearchState, StateMark};
use crate::domain_mask::DomainMask;
use proptest::prelude::*;

#[test]
fn whole_state_restore_rebuilds_pending_queue_exactly() {
    let root = vec![DomainState::open(DomainMask::full(2))];
    let mut state = SearchState::new(root.clone(), vec![0]);
    let mark = state.mark().expect("open root is a fixpoint");
    let change = state
        .replace_domain(0, DomainState::pending(1))
        .expect("changed domain");
    state.schedule_singleton(&change);
    assert_eq!(state.domains[0].kind(), DomainStateKind::SingletonPending);
    state.restore(mark).expect("valid restoration");
    assert_eq!(state.domains, root);
    assert!(state.agenda.queue.is_empty());
}

#[test]
fn mark_rejects_pending_agenda_until_propagation_reaches_a_fixpoint() {
    let mut state = SearchState::new(vec![DomainState::open(DomainMask::full(2))], vec![]);
    let change = state
        .replace_domain(0, DomainState::pending(0))
        .expect("pending transition");
    state.schedule_singleton(&change);
    assert_eq!(
        state.mark(),
        Err(RestorationFailure::QueueNotEmpty { len: 1 })
    );
    assert_eq!(state.pop_front(), Some(0));
    assert_eq!(
        state.mark(),
        Err(RestorationFailure::PendingDomain { item: 0 })
    );
    state.replace_domain(0, DomainState::propagated(0));
    assert!(state.mark().is_ok(), "propagated domain is a fixpoint mark");
}

#[test]
fn restore_trails_pending_queue_without_rebuilding_from_all_items() {
    let root = vec![DomainState::pending(0)];
    let mut state = SearchState::new(root.clone(), vec![0]);
    let mark = state.raw_mark();
    assert_eq!(
        state.agenda.queue.iter().copied().collect::<Vec<_>>(),
        vec![0]
    );
    let change = state
        .replace_domain(0, DomainState::pending(1))
        .expect("changed domain");
    state.schedule_singleton(&change);
    assert_eq!(state.pop_front(), Some(0));
    state.replace_domain(0, DomainState::open(DomainMask::full(2)));
    state.restore(mark).expect("valid restoration");
    assert_eq!(state.domains, root);
    assert_eq!(
        state.agenda.queue.iter().copied().collect::<Vec<_>>(),
        vec![0]
    );
}

#[test]
fn restore_replays_cleared_pending_queue_before_reenqueue() {
    let root = vec![DomainState::pending(0), DomainState::pending(1)];
    let mut state = SearchState::new(root.clone(), vec![0, 1]);
    let mark = state.raw_mark();
    assert_eq!(
        state.agenda.queue.iter().copied().collect::<Vec<_>>(),
        vec![0, 1]
    );
    state.clear_queue();
    let change = state
        .replace_domain(0, DomainState::pending(1))
        .expect("changed domain");
    state.schedule_singleton(&change);
    assert_eq!(
        state.agenda.queue.iter().copied().collect::<Vec<_>>(),
        vec![0]
    );
    state.restore(mark).expect("valid restoration");
    assert_eq!(state.domains, root);
    assert_eq!(
        state.agenda.queue.iter().copied().collect::<Vec<_>>(),
        vec![0, 1]
    );
}

#[test]
fn restore_rejects_a_logical_mark_beyond_the_active_trail() {
    let mut state = SearchState::new(vec![DomainState::open(DomainMask::full(2))], vec![0]);
    let root = state.mark().expect("open root is a fixpoint");
    let invalid = StateMark {
        domain_trail: root.domain_trail,
        queue_trail: root.queue_trail,
        logical_trail: 1,
    };
    assert_eq!(
        state.restore(invalid),
        Err(RestorationFailure::LogicalMarkBeyondTrail { mark: 1, trail: 0 })
    );
}

#[test]
fn lifecycle_projection_never_exposes_mask_storage() {
    let state = DomainState::pending(3);
    assert_eq!(state.kind(), DomainStateKind::SingletonPending);
    assert_eq!(state.mask_words(), vec![8]);
    assert_eq!(state.singleton(), Some(3));
}

#[test]
fn mask_transition_uses_explicit_empty_and_open_is_non_singleton() {
    let empty = DomainState::from_mask(DomainMask::from_bits(0)).expect("empty state");
    assert_eq!(empty.kind(), DomainStateKind::Empty);
    assert_eq!(empty.mask_words(), Vec::<u64>::new());
    assert_eq!(empty.singleton(), None);
    assert!(empty.is_empty());

    let open = DomainState::from_mask(DomainMask::full(2)).expect("open state");
    assert_eq!(open.kind(), DomainStateKind::Open);
    assert_eq!(open.singleton(), None);
    assert!(!open.is_empty());
}

#[test]
fn domain_replacement_reports_lossless_change_without_selecting_agenda() {
    let mut state = SearchState::new(vec![DomainState::open(DomainMask::full(65))], vec![]);
    let change = state
        .replace_domain(0, DomainState::pending(64))
        .expect("domain changed");
    assert_eq!(change.item, 0);
    assert_eq!(change.after_kind, DomainStateKind::SingletonPending);
    assert!(!change.transitions.was_singleton);
    assert!(change.transitions.is_singleton);
    assert_eq!(change.removed_count, 64);
    assert!(state.agenda.queue.is_empty());
    state.schedule_singleton(&change);
    assert_eq!(
        state.agenda.queue.iter().copied().collect::<Vec<_>>(),
        vec![0]
    );
}

#[test]
fn open_to_open_removal_counts_low_and_high_ordinals() {
    let previous = DomainState::open(DomainMask::full(66));
    let mut retained = DomainMask::full(66);
    retained.remove(0);
    retained.remove(64);
    let next = DomainState::open(retained);
    let mut state = SearchState::new(vec![previous], vec![]);

    let change = state.replace_domain(0, next).expect("domain changed");

    assert_eq!(change.after_kind, DomainStateKind::Open);
    assert_eq!(change.removed_count, 2);
    assert!(!change.transitions.was_singleton);
    assert!(!change.transitions.is_singleton);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn trailing_and_restoring_open_domains_reuses_their_allocations() {
    let wide = DomainState::open(DomainMask::full(129));
    let narrowed_domain = DomainState::open(DomainMask::full(65));
    let mut state = SearchState::new(vec![wide.clone()], vec![]);
    state.trail.reserve(2);
    let root = state.raw_mark();
    let profiler = dhat::Profiler::builder().testing().build();

    let before = dhat::HeapStats::get().total_blocks;
    let first = state
        .replace_domain(0, narrowed_domain)
        .expect("narrow the domain");
    let nested = state.raw_mark();
    let second = state
        .replace_domain(0, DomainState::pending(64))
        .expect("keep a single value");
    state.restore(nested).expect("restore the narrower domain");
    state.restore(root).expect("restore the full domain");
    let after = dhat::HeapStats::get().total_blocks;
    drop(profiler);

    assert_eq!(first.removed_count, 64);
    assert_eq!(second.removed_count, 64);
    assert_eq!(state.domains[0], wide);
    assert_eq!(after - before, 0);
}

proptest! {
    #[test]
    fn nested_open_domain_restore_preserves_words_and_empty_count(
        width in prop_oneof![Just(63), Just(64), Just(65), Just(127), Just(128), Just(129)],
        trim in 1_usize..32,
    ) {
        let wide = DomainState::open(DomainMask::full(width));
        let narrow = DomainState::open(DomainMask::full(width - trim));
        let mut state = SearchState::new(vec![wide.clone()], vec![]);
        let root = state.raw_mark();
        state.replace_domain(0, narrow.clone()).expect("narrow the domain");
        let nested = state.raw_mark();
        state.replace_domain(0, DomainState::empty()).expect("empty the domain");
        prop_assert!(state.has_empty_domain());
        state.restore(nested).expect("restore the narrower domain");
        prop_assert_eq!(&state.domains[0], &narrow);
        prop_assert!(!state.has_empty_domain());
        state.restore(root).expect("restore the full domain");
        prop_assert_eq!(&state.domains[0], &wide);
        prop_assert!(!state.has_empty_domain());
        prop_assert!(!state.has_pending_queue());
    }

    #[test]
    fn nested_fixpoint_restore_is_identity_for_every_binary_branch(
        first in 0_usize..2_usize,
        second in 0_usize..2_usize,
    ) {
        let root_domain = DomainState::open(DomainMask::full(2));
        let mut state = SearchState::new(vec![root_domain.clone()], vec![]);
        let root = state.mark().expect("open root is a fixpoint");
        let first_change = state
            .replace_domain(0, DomainState::pending(first))
            .expect("first branch transition");
        state.schedule_singleton(&first_change);
        assert_eq!(state.pop_front(), Some(0));
        state.replace_domain(0, DomainState::propagated(first));
        let nested = state.mark().expect("propagated branch is a fixpoint");
        let second_change = state
            .replace_domain(0, DomainState::pending(second))
            .expect("second branch transition");
        state.schedule_singleton(&second_change);
        assert_eq!(state.pop_front(), Some(0));
        state.replace_domain(0, DomainState::propagated(second));
        state.restore(nested).expect("nested restore");
        assert_eq!(state.domains, vec![DomainState::propagated(first)]);
        assert!(!state.has_pending_queue(), "restored fixpoint has no agenda");
        state.restore(root).expect("root restore");
        assert_eq!(state.domains, vec![root_domain]);
        assert!(!state.has_pending_queue(), "root restore has no agenda");
    }

    #[test]
    fn raw_word_removal_is_idempotent(values in any::<u64>(), blocked in any::<u64>()) {
        let mut mask = DomainMask::from_bits(values);
        let first = mask.remove_words(&[blocked]);
        let second = mask.remove_words(&[blocked]);
        prop_assert_eq!(first, u64::from((values & blocked).count_ones()));
        prop_assert_eq!(second, 0);
    }

    #[test]
    fn open_to_open_removed_count_matches_the_exact_set_difference(
        old_low in any::<u64>(),
        old_high in any::<u64>(),
        removed_low in any::<u64>(),
        removed_high in any::<u64>(),
    ) {
        let previous_low = old_low | 3;
        let previous_mask = DomainMask::from_words(vec![previous_low, old_high]);
        let next_mask = DomainMask::from_words(vec![
            previous_low & !removed_low,
            old_high & !removed_high,
        ]);
        prop_assume!(next_mask.count() > 1);
        prop_assume!(next_mask != previous_mask);

        let previous = DomainState::open(previous_mask.clone());
        let next = DomainState::open(next_mask.clone());
        let mut state = SearchState::new(vec![previous], vec![]);
        let change = state.replace_domain(0, next).expect("domain changed");
        let expected = previous_mask
            .set_bits()
            .filter(|ordinal| !next_mask.contains(*ordinal))
            .count();

        prop_assert_eq!(change.removed_count, u64::try_from(expected).unwrap());
    }
}

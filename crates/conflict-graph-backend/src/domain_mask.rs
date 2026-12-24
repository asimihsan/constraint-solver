// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Dense local-domain masks used by the propagation engine.

#![allow(
    clippy::redundant_pub_crate,
    reason = "private mask type is shared by backend modules"
)]
#![allow(
    clippy::field_scoped_visibility_modifiers,
    reason = "SupportScan is a crate-private pair of published facts, not an encapsulated object"
)]

/// A validated local candidate domain. Bit `n` denotes the candidate at local
/// ordinal `n`. Words are little-endian by ordinal so widths above 64 use the
/// same dense representation without a second indexing scheme. On 64-bit
/// native targets, empty and single-word masks fit inline.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DomainMask(MaskStorage);

#[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
type MaskStorage = MaskWords;

#[cfg(not(all(target_pointer_width = "64", not(target_family = "wasm"))))]
type MaskStorage = Vec<u64>;

#[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
#[derive(Clone, Debug, Eq, PartialEq)]
enum MaskWords {
    Empty,
    One(u64),
    Wide(Box<[u64]>),
}

impl DomainMask {
    /// Creates a mask containing the first `width` values.
    #[must_use]
    pub(crate) fn full(width: usize) -> Self {
        let mut mask = Self::filled(width.div_ceil(64), u64::MAX);
        if let Some(last) = mask.words_mut().last_mut() {
            let remainder = width & 63;
            if remainder != 0 {
                *last = (1_u64 << remainder) - 1;
            }
        }
        mask
    }

    #[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
    fn filled(word_count: usize, bits: u64) -> Self {
        match word_count {
            0 => Self(MaskWords::Empty),
            1 => Self(MaskWords::One(bits)),
            _ => Self(MaskWords::Wide(vec![bits; word_count].into_boxed_slice())),
        }
    }

    #[cfg(not(all(target_pointer_width = "64", not(target_family = "wasm"))))]
    fn filled(word_count: usize, bits: u64) -> Self {
        Self(vec![bits; word_count])
    }

    /// Creates a mask from raw bits.
    #[must_use]
    #[cfg(all(test, target_pointer_width = "64", not(target_family = "wasm")))]
    pub(crate) fn from_words(words: Vec<u64>) -> Self {
        match words.as_slice() {
            [] => Self(MaskWords::Empty),
            [bits] => Self(MaskWords::One(*bits)),
            _ => Self(MaskWords::Wide(words.into_boxed_slice())),
        }
    }

    /// Creates a mask from raw bits on the vector-backed targets.
    #[must_use]
    #[cfg(all(
        test,
        not(all(target_pointer_width = "64", not(target_family = "wasm")))
    ))]
    pub(crate) const fn from_words(words: Vec<u64>) -> Self {
        Self(words)
    }

    /// Creates a one-word mask.
    #[must_use]
    pub(crate) fn from_bits(bits: u64) -> Self {
        Self::filled(1, bits)
    }

    #[must_use]
    pub(crate) fn singleton(ordinal: usize) -> Self {
        let word = ordinal >> 6_usize;
        let mut mask = Self::filled(word + 1, 0);
        mask.words_mut()[word] = 1_u64 << (ordinal & 63);
        mask
    }

    /// Creates one forbidden bit while retaining the complete target-domain
    /// width. Adjacency masks use this form so folding low and high words
    /// never drops trailing zero words before a later OR.
    #[must_use]
    pub(crate) fn singleton_in_width(ordinal: usize, width: usize) -> Self {
        let mut mask = Self::filled(width.div_ceil(64), 0);
        if let Some(word) = mask.words_mut().get_mut(ordinal >> 6_usize) {
            *word = 1_u64 << (ordinal & 63);
        }
        mask
    }

    /// Returns the raw words.
    #[must_use]
    #[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
    pub(crate) fn words(&self) -> &[u64] {
        match &self.0 {
            MaskWords::Empty => &[],
            MaskWords::One(bits) => std::slice::from_ref(bits),
            MaskWords::Wide(words) => words,
        }
    }

    #[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
    fn words_mut(&mut self) -> &mut [u64] {
        match &mut self.0 {
            MaskWords::Empty => &mut [],
            MaskWords::One(bits) => std::slice::from_mut(bits),
            MaskWords::Wide(words) => words,
        }
    }

    /// Returns the raw words on the vector-backed targets.
    #[must_use]
    #[cfg(not(all(target_pointer_width = "64", not(target_family = "wasm"))))]
    pub(crate) fn words(&self) -> &[u64] {
        &self.0
    }

    #[cfg(not(all(target_pointer_width = "64", not(target_family = "wasm"))))]
    fn words_mut(&mut self) -> &mut [u64] {
        &mut self.0
    }

    /// Returns whether no candidate remains.
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.words().iter().all(|word| *word == 0)
    }

    /// Returns whether exactly one candidate remains.
    #[must_use]
    pub(crate) fn is_singleton(&self) -> bool {
        self.words()
            .iter()
            .map(|word| word.count_ones())
            .sum::<u32>()
            == 1
    }

    /// Returns the singleton ordinal, if this is a singleton.
    #[must_use]
    #[expect(
        clippy::as_conversions,
        reason = "u32 trailing-zero count fits usize on supported targets"
    )]
    pub(crate) fn singleton_ordinal(&self) -> Option<usize> {
        if !self.is_singleton() {
            return None;
        }
        self.words().iter().enumerate().find_map(|(word, bits)| {
            (*bits != 0).then(|| word * 64 + bits.trailing_zeros() as usize)
        })
    }

    /// Answers the support question and reports the work it took.
    ///
    /// Short-circuits on the first word with a live value outside `forbidden`,
    /// and reports how many words it looked at, so the caller charges the scan
    /// it performed rather than a count derived from the domain's width.
    #[must_use]
    pub(crate) fn support_scan_words(
        &self,
        forbidden: &[u64],
        #[cfg(feature = "search-study")] witness: Option<&mut Option<usize>>,
    ) -> SupportScan {
        let mut words_examined = 0;
        for (available, blocked) in self
            .words()
            .iter()
            .zip(forbidden.iter().chain(std::iter::repeat(&0)))
        {
            words_examined += 1;
            let supported = available & !blocked;
            if supported != 0 {
                #[cfg(feature = "search-study")]
                if let Some(slot) = witness {
                    let word = usize::try_from(words_examined - 1).unwrap_or_default();
                    let bit = usize::try_from(supported.trailing_zeros()).unwrap_or_default();
                    *slot = Some(word * 64 + bit);
                }
                return SupportScan {
                    supported: true,
                    words_examined,
                };
            }
        }
        SupportScan {
            supported: false,
            words_examined,
        }
    }

    /// Counts values in the intersection with another mask.
    #[must_use]
    pub(crate) fn intersection_count_words(&self, other: &[u64]) -> u64 {
        self.words()
            .iter()
            .zip(other.iter().chain(std::iter::repeat(&0)))
            .map(|(left, right)| u64::from((left & right).count_ones()))
            .sum()
    }

    /// Counts values present in this mask but absent from another mask.
    ///
    /// The operation is deliberately word-wise so domain-transition evidence
    /// can count removals without materializing a difference mask or walking
    /// candidate ordinals. Missing words in `retained` represent no retained
    /// values, which also keeps the helper correct when a singleton mask has a
    /// shorter representation than its preceding open domain.
    #[must_use]
    pub(crate) fn removed_count_words(&self, retained: &[u64]) -> u64 {
        self.words()
            .iter()
            .zip(retained.iter().chain(std::iter::repeat(&0)))
            .map(|(previous, next)| u64::from((previous & !next).count_ones()))
            .sum()
    }

    /// Removes all values selected by `forbidden` in place.
    ///
    /// Returns the number of newly removed values. Repeating the operation is
    /// therefore idempotent and does not require a second traversal.
    /// Removes values selected by raw words without allocating a mask.
    pub(crate) fn remove_words(&mut self, forbidden: &[u64]) -> u64 {
        let mut removed = 0;
        for (available, blocked) in self
            .words_mut()
            .iter_mut()
            .zip(forbidden.iter().chain(std::iter::repeat(&0)))
        {
            let newly_removed = *available & *blocked;
            removed += u64::from(newly_removed.count_ones());
            *available &= !*blocked;
        }
        removed
    }

    /// Iterates the set ordinals in ascending order without allocating.
    pub(crate) fn set_bits(&self) -> SetBits<'_> {
        SetBits {
            words: self.words(),
            word: 0,
            remaining: self.words().first().copied().unwrap_or_default(),
        }
    }

    /// Returns whether a value is present.
    #[must_use]
    pub(crate) fn contains(&self, ordinal: usize) -> bool {
        Self::contains_words(self.words(), ordinal)
    }

    /// Returns whether a candidate ordinal is present in raw little-endian
    /// words, without converting the words into a temporary mask.
    #[must_use]
    pub(crate) fn contains_words(words: &[u64], ordinal: usize) -> bool {
        words
            .get(ordinal >> 6_usize)
            .is_some_and(|word| word & (1_u64 << (ordinal & 63_usize)) != 0)
    }

    /// Returns the number of values currently present.
    #[must_use]
    pub(crate) fn count(&self) -> u64 {
        self.words()
            .iter()
            .map(|word| u64::from(word.count_ones()))
            .sum()
    }

    /// Clears one candidate ordinal in place.
    pub(crate) fn remove(&mut self, ordinal: usize) {
        if let Some(word) = self.words_mut().get_mut(ordinal >> 6_usize) {
            *word &= !(1_u64 << (ordinal & 63_usize));
        }
    }
}

/// What one support scan found, and what it cost.
///
/// A named pair rather than a tuple because both halves are published: the
/// answer drives the revision and the cost is charged to a work counter, and a
/// caller reading `.1` would have to remember which is which.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SupportScan {
    /// Whether a live value remains outside the forbidden set.
    pub(crate) supported: bool,
    /// How many 64-bit domain words the scan examined before answering.
    pub(crate) words_examined: u64,
}

/// Allocation-free set-bit iterator for a dense local domain.
#[derive(Clone, Debug)]
pub(crate) struct SetBits<'mask> {
    words: &'mask [u64],
    word: usize,
    remaining: u64,
}

impl Iterator for SetBits<'_> {
    type Item = usize;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if self.remaining != 0 {
                let bit = usize::try_from(self.remaining.trailing_zeros()).unwrap_or(0);
                self.remaining &= self.remaining - 1;
                return Some(self.word * 64 + bit);
            }
            self.word = self.word.checked_add(1)?;
            self.remaining = self.words.get(self.word).copied()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DomainMask;

    use proptest::prelude::*;

    proptest! {
        #[test]
        fn dense_and_inline_storage_agree_with_value_ordinals(
            width in 0_usize..=193,
            ordinal in 0_usize..=255,
        ) {
            let full = DomainMask::full(width);
            prop_assert_eq!(full.words().len(), width.div_ceil(64));
            prop_assert_eq!(full.set_bits().collect::<Vec<_>>(), (0..width).collect::<Vec<_>>());

            let singleton = DomainMask::singleton(ordinal);
            prop_assert_eq!(singleton.words().len(), (ordinal >> 6_usize) + 1);
            prop_assert_eq!(singleton.singleton_ordinal(), Some(ordinal));

            let blocked = DomainMask::singleton_in_width(ordinal, width);
            prop_assert_eq!(blocked.words().len(), width.div_ceil(64));
            // The constructor accepts padding ordinals in the last stored word.
            let stored = ((ordinal >> 6_usize) < width.div_ceil(64)).then_some(ordinal);
            prop_assert_eq!(blocked.singleton_ordinal(), stored);
            let mut retained = full;
            prop_assert_eq!(retained.remove_words(blocked.words()), u64::from(ordinal < width));
            prop_assert_eq!(
                retained.set_bits().collect::<Vec<_>>(),
                (0..width).filter(|candidate| *candidate != ordinal).collect::<Vec<_>>(),
            );
        }
    }

    #[test]
    fn raw_mask_storage_preserves_zero_and_trailing_words() {
        let cases: &[&[u64]] = &[&[], &[0], &[0, 0], &[1, 0], &[1, 0, 0]];
        for words in cases {
            let mask = DomainMask::from_words(words.to_vec());
            assert_eq!(mask.words(), *words);
        }
        for (left, right) in cases.iter().zip(cases.iter().skip(1)) {
            assert_ne!(
                DomainMask::from_words(left.to_vec()),
                DomainMask::from_words(right.to_vec())
            );
        }
    }

    #[test]
    fn set_bits_and_support_preserve_word_boundaries() {
        let mut values = DomainMask::full(66);
        let forbidden = DomainMask::from_words(vec![u64::MAX, 1]);
        assert!(
            values
                .support_scan_words(
                    forbidden.words(),
                    #[cfg(feature = "search-study")]
                    None,
                )
                .supported
        );
        assert_eq!(values.intersection_count_words(forbidden.words()), 65);
        assert_eq!(values.set_bits().collect::<Vec<_>>().last(), Some(&65));
        assert_eq!(values.remove_words(forbidden.words()), 65);
        assert_eq!(values.set_bits().collect::<Vec<_>>(), vec![65]);
        assert_eq!(values.remove_words(forbidden.words()), 0);
    }

    #[test]
    fn removed_count_preserves_low_and_high_word_boundaries() {
        let previous = DomainMask::full(66);
        let mut retained = DomainMask::full(66);
        retained.remove(0);
        retained.remove(64);
        assert_eq!(previous.removed_count_words(retained.words()), 2);
    }
}

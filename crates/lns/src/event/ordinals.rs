// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

macro_rules! ordinal {
    ($name:ident, $docs:literal) => {
        #[doc = $docs]
        #[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
        pub struct $name(u64);

        impl $name {
            pub(crate) const fn new(value: u64) -> Self {
                Self(value)
            }

            /// Returns the zero-based occurrence position.
            pub const fn get(self) -> u64 {
                self.0
            }
        }
    };
}

ordinal!(
    RunOrdinal,
    "Caller-owned run occurrence within one run sequence."
);
ordinal!(
    TransactionOrdinal,
    "Engine-owned proposer-call occurrence within one run."
);
ordinal!(
    IterationOrdinal,
    "Engine-owned charged-work occurrence within one run."
);
ordinal!(
    StateOrdinal,
    "Engine-owned materialized-state occurrence within one run."
);
ordinal!(
    ActionOrdinal,
    "Engine-owned action position within one legal menu."
);
ordinal!(
    CandidateOrdinal,
    "Candidate occurrence within one selected action."
);

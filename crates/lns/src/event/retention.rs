// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Bounded lifecycle-event retention for the declared facade.

use std::num::NonZeroUsize;

use crate::search::Problem;

use super::{EventRecorder, LifecycleEventFor, RecordingRecorder};

fn count_as_u64(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// A positive number of lifecycle events retained by a bounded recorder.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RetentionCapacity(NonZeroUsize);

impl RetentionCapacity {
    /// Creates a capacity from an already validated positive value.
    #[must_use]
    pub const fn new(value: NonZeroUsize) -> Self {
        Self(value)
    }

    /// Returns the number of events retained by a bounded recorder.
    #[must_use]
    pub const fn get(self) -> NonZeroUsize {
        self.0
    }
}

/// Why a retention capacity could not be constructed.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum InvalidRetentionCapacity {
    /// A bounded recorder must retain at least one event.
    #[error("retention capacity must be nonzero")]
    Zero,
}

impl TryFrom<usize> for RetentionCapacity {
    type Error = InvalidRetentionCapacity;

    fn try_from(value: usize) -> Result<Self, Self::Error> {
        NonZeroUsize::new(value)
            .map(Self)
            .ok_or(InvalidRetentionCapacity::Zero)
    }
}

/// The explicit lifecycle evidence-retention choice.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RetentionPolicy {
    /// Retain no event payloads, only observed/omitted counts.
    #[default]
    Summary,
    /// Retain the newest `capacity` events in lifecycle order.
    Bounded(RetentionCapacity),
    /// Retain the complete lifecycle event stream.
    Full,
}

/// Observed and retained lifecycle-event accounting.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RetentionSummary {
    /// Events offered to the recorder.
    pub observed: u64,
    /// Events currently retained in the recorder.
    pub retained: u64,
    /// Events observed but no longer retained.
    pub omitted: u64,
}

impl RetentionSummary {
    fn record(&mut self, retained: u64) {
        self.observed = self.observed.saturating_add(1);
        self.retained = retained;
        self.omitted = self.observed.saturating_sub(retained);
    }
}

/// Constant-space recorder state used by [`DeclaredRecorder::Summary`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SummaryRecorder {
    summary: RetentionSummary,
}

impl SummaryRecorder {
    /// Returns the summary accounting without exposing event payloads.
    #[must_use]
    pub const fn summary(&self) -> RetentionSummary {
        self.summary
    }

    fn record(&mut self) {
        self.summary.record(0);
    }
}

/// Newest-tail recorder state used by [`DeclaredRecorder::Bounded`].
pub struct BoundedRecorder<Configuration, P: Problem> {
    capacity: RetentionCapacity,
    // Once full, `events` contains two copies of the ring. Advancing `start`
    // therefore keeps the retained lifecycle tail contiguous without shifting
    // the preceding events or changing the borrowed-slice API.
    start: usize,
    len: usize,
    events: Vec<LifecycleEventFor<Configuration, P>>,
    summary: RetentionSummary,
}

impl<Configuration, P: Problem> BoundedRecorder<Configuration, P> {
    fn new(capacity: RetentionCapacity) -> Self {
        Self {
            capacity,
            start: 0,
            len: 0,
            events: Vec::with_capacity(capacity.get().get()),
            summary: RetentionSummary::default(),
        }
    }

    /// Returns the configured tail capacity.
    #[must_use]
    pub const fn capacity(&self) -> RetentionCapacity {
        self.capacity
    }

    /// Returns the retained newest tail in lifecycle order.
    #[must_use]
    pub fn events(&self) -> &[LifecycleEventFor<Configuration, P>] {
        &self.events[self.start..self.start + self.len]
    }

    /// Returns observed/retained/omitted accounting.
    #[must_use]
    pub const fn summary(&self) -> RetentionSummary {
        self.summary
    }
}

impl<Configuration, P> BoundedRecorder<Configuration, P>
where
    P: Problem,
    Configuration: Clone,
    LifecycleEventFor<Configuration, P>: Clone,
{
    fn record(&mut self, event: &LifecycleEventFor<Configuration, P>) {
        let capacity = self.capacity.get().get();
        if self.len < capacity {
            self.events.push(event.clone());
            self.len += 1;
            if self.len == capacity {
                self.events.extend_from_within(..capacity);
            }
        } else {
            let write_index = self.start + capacity;
            self.events[write_index] = event.clone();
            self.events[self.start] = self.events[write_index].clone();
            self.start += 1;
            if self.start == capacity {
                self.start = 0;
            }
        }
        self.summary.record(count_as_u64(self.len));
    }
}

/// The one recorder sum used by the declared facade.
pub enum DeclaredRecorder<Configuration, P: Problem> {
    /// Constant-space summary accounting with no retained event payloads.
    Summary(SummaryRecorder),
    /// Newest-tail bounded retention.
    Bounded(BoundedRecorder<Configuration, P>),
    /// Complete event-stream retention using the existing recorder.
    Full(RecordingRecorder<Configuration, P>),
}

impl<Configuration, P> DeclaredRecorder<Configuration, P>
where
    P: Problem,
    Configuration: Clone,
    LifecycleEventFor<Configuration, P>: Clone,
{
    /// Creates the recorder selected by an explicit retention policy.
    #[must_use]
    pub fn from_policy(policy: RetentionPolicy) -> Self {
        match policy {
            RetentionPolicy::Summary => Self::Summary(SummaryRecorder::default()),
            RetentionPolicy::Bounded(capacity) => Self::Bounded(BoundedRecorder::new(capacity)),
            RetentionPolicy::Full => Self::Full(RecordingRecorder::default()),
        }
    }

    /// Returns the configured retention choice.
    #[must_use]
    pub const fn policy(&self) -> RetentionPolicy {
        match self {
            Self::Summary(_) => RetentionPolicy::Summary,
            Self::Bounded(recorder) => RetentionPolicy::Bounded(recorder.capacity),
            Self::Full(_) => RetentionPolicy::Full,
        }
    }

    /// Returns accounting without cloning or exposing retained payloads.
    #[must_use]
    pub fn summary(&self) -> RetentionSummary {
        match self {
            Self::Summary(recorder) => recorder.summary(),
            Self::Bounded(recorder) => recorder.summary(),
            Self::Full(recorder) => RetentionSummary {
                observed: count_as_u64(recorder.events().len()),
                retained: count_as_u64(recorder.events().len()),
                omitted: 0,
            },
        }
    }

    /// Borrows retained events in lifecycle order; summary mode returns empty.
    #[must_use]
    pub fn events(&self) -> &[LifecycleEventFor<Configuration, P>] {
        match self {
            Self::Summary(_) => &[],
            Self::Bounded(recorder) => recorder.events(),
            Self::Full(recorder) => recorder.events(),
        }
    }
}

impl<Configuration, P> EventRecorder<Configuration, P> for DeclaredRecorder<Configuration, P>
where
    P: Problem,
    Configuration: Clone,
    LifecycleEventFor<Configuration, P>: Clone,
{
    fn record(&mut self, event: &LifecycleEventFor<Configuration, P>) {
        match self {
            Self::Summary(recorder) => recorder.record(),
            Self::Bounded(recorder) => recorder.record(event),
            Self::Full(recorder) => recorder.record(event),
        }
    }
}

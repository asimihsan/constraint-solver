// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Benchmark runtime observability artifacts.

use std::{
    fs::{self, File},
    io::{self, BufWriter},
    path::{Path, PathBuf},
};

use constraint_solver_core::{
    CompactLogObservabilitySink, JsonlEventObservabilitySink, LnsObservabilityOptions,
    LnsObservabilityRows, ObservabilityProjection, ObservabilitySinkError,
};

use super::{families::BenchmarkCaseOutcome, record::BenchmarkTerminalRecord};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct BenchmarkObservabilityPaths {
    events_jsonl_path: Option<PathBuf>,
    log_path: Option<PathBuf>,
}

impl BenchmarkObservabilityPaths {
    pub(crate) const fn new(events_jsonl_path: Option<PathBuf>, log_path: Option<PathBuf>) -> Self {
        Self {
            events_jsonl_path,
            log_path,
        }
    }
}

pub(crate) struct BenchmarkRuntimeObservability {
    events_jsonl: Option<JsonlEventObservabilitySink<BufWriter<File>>>,
    compact_log: Option<CompactLogObservabilitySink<BufWriter<File>>>,
}

impl BenchmarkRuntimeObservability {
    pub(crate) fn new(paths: &BenchmarkObservabilityPaths) -> Result<Self, std::io::Error> {
        Ok(Self {
            events_jsonl: paths
                .events_jsonl_path
                .as_deref()
                .map(open_event_jsonl)
                .transpose()?,
            compact_log: paths
                .log_path
                .as_deref()
                .map(open_compact_log)
                .transpose()?,
        })
    }

    pub(crate) const fn is_enabled(&self) -> bool {
        self.events_jsonl.is_some() || self.compact_log.is_some()
    }

    pub(crate) fn observe_case(
        &mut self,
        terminal_record: &BenchmarkTerminalRecord,
        outcome: &BenchmarkCaseOutcome,
    ) -> Result<(), ObservabilitySinkError> {
        self.observe(terminal_record)?;
        if let Some(report) = &outcome.lns_report {
            let options = LnsObservabilityOptions::new(terminal_record.run.clone());
            for row in LnsObservabilityRows::new(report, options) {
                self.observe(&row)?;
            }
        }
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<(), ObservabilitySinkError> {
        if let Some(sink) = &mut self.events_jsonl {
            sink.flush()?;
        }
        if let Some(sink) = &mut self.compact_log {
            sink.flush()?;
        }
        Ok(())
    }

    fn observe<Record>(&mut self, record: &Record) -> Result<(), ObservabilitySinkError>
    where
        Record: ObservabilityProjection,
    {
        let event = record.trace_event();
        if let Some(sink) = &mut self.events_jsonl {
            sink.observe_event(&event)?;
        }
        if let Some(sink) = &mut self.compact_log {
            sink.observe_event(&event)?;
        }
        Ok(())
    }
}

fn open_event_jsonl(
    path: &Path,
) -> Result<JsonlEventObservabilitySink<BufWriter<File>>, std::io::Error> {
    Ok(JsonlEventObservabilitySink::new(create_output_writer(
        path,
    )?))
}

fn open_compact_log(
    path: &Path,
) -> Result<CompactLogObservabilitySink<BufWriter<File>>, std::io::Error> {
    Ok(CompactLogObservabilitySink::new(create_output_writer(
        path,
    )?))
}

pub(crate) fn create_output_writer(path: &Path) -> Result<BufWriter<File>, io::Error> {
    open_parent(path)?;
    Ok(BufWriter::new(File::create(path)?))
}

fn open_parent(path: &Path) -> Result<(), io::Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    Ok(())
}

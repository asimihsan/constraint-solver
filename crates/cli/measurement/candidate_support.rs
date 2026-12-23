// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Private measurement protocol and observer lifetime. Not a solver API.
#![allow(
    dead_code,
    clippy::redundant_pub_crate,
    reason = "The identical private source is included by separate timing and memory targets"
)]

use serde::Serialize;

pub(super) fn require<T, E: Serialize>(result: Result<T, E>, row: &str) -> T {
    match result {
        Ok(value) => value,
        Err(cause) => abort(&cause, row),
    }
}

#[expect(
    clippy::exit,
    reason = "A terminal executable must refuse failed rows and failed error delivery without substituting a benchmark value"
)]
pub(super) fn abort(cause: &impl Serialize, row: &str) -> ! {
    #[derive(Serialize)]
    struct Rejected<'identity, T> {
        version: u32,
        row: &'identity str,
        cause: &'identity T,
    }
    let record = Rejected {
        version: 1,
        row,
        cause,
    };
    if serde_json::to_writer(std::io::stderr().lock(), &record).is_err() {
        std::process::exit(74);
    }
    std::process::exit(1)
}

#[expect(
    clippy::exit,
    reason = "The whole failure is already written; the executable must return a nonzero disposition"
)]
pub(super) fn exit_rejected() -> ! {
    std::process::exit(1)
}

#[cfg(all(feature = "dhat-heap-profiler", not(target_arch = "wasm32")))]
#[path = "candidate_support/failure.rs"]
mod failure;
#[cfg(all(feature = "dhat-heap-profiler", not(target_arch = "wasm32")))]
#[path = "candidate_support/protocol.rs"]
mod protocol;

#[cfg(all(feature = "dhat-heap-profiler", not(target_arch = "wasm32")))]
pub(super) mod memory {
    use super::super::candidate_fixtures::Case;
    use serde::Serialize;
    use std::{
        fs::{File, OpenOptions},
        io::{Read as _, Seek as _},
        path::PathBuf,
    };

    pub(crate) use super::failure::Failure;
    use super::failure::{
        ArtifactReason, HeapDifference, ParseCause, ProcCause, ProcReason, Utf8Cause, io, number,
        validate_dhat, write_json,
    };
    use super::protocol::Status;
    pub(crate) use super::protocol::{Absence, Config, Mode, Phase};
    #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
    pub(crate) struct Heap {
        total_blocks: u64,
        total_bytes: u64,
        curr_blocks: u64,
        curr_bytes: u64,
        max_blocks: u64,
        max_bytes: u64,
    }
    impl Heap {
        fn get() -> Result<Self, Failure> {
            let value = dhat::HeapStats::get();
            Ok(Self {
                total_blocks: value.total_blocks,
                total_bytes: value.total_bytes,
                curr_blocks: number(value.curr_blocks, "curr_blocks")?,
                curr_bytes: number(value.curr_bytes, "curr_bytes")?,
                max_blocks: number(value.max_blocks, "max_blocks")?,
                max_bytes: number(value.max_bytes, "max_bytes")?,
            })
        }
        fn same_allocations(self, other: Self) -> bool {
            (
                self.total_blocks,
                self.total_bytes,
                self.curr_blocks,
                self.curr_bytes,
            ) == (
                other.total_blocks,
                other.total_bytes,
                other.curr_blocks,
                other.curr_bytes,
            )
        }
    }
    #[derive(Clone, Copy, Debug, Serialize)]
    pub(crate) enum Observation {
        Heap(Heap),
        Rss {
            resident_kib: u64,
            high_water_kib: u64,
        },
    }
    #[derive(Clone, Copy, Debug, Serialize)]
    struct Sample {
        phase: Phase,
        observation: Observation,
        absence: Option<Absence>,
    }
    #[derive(Serialize)]
    struct Success<'identity, T> {
        version: u32,
        status: Status,
        identity: &'identity Config,
        fixture: Case,
        samples: &'identity [Option<Sample>],
        semantic: T,
        allocator: &'static str,
    }

    pub(crate) struct Observer {
        profiler: Option<dhat::Profiler>,
        samples: [Option<Sample>; 16],
        count: usize,
        proc: Option<File>,
        proc_buffer: [u8; 8192],
        output: File,
        dhat_path: PathBuf,
    }
    impl Observer {
        pub(crate) fn start(config: &Config) -> Result<Self, Failure> {
            if !cfg!(target_os = "linux") {
                return Err(Failure::Unsupported {
                    platform: std::env::consts::OS,
                    capability: "Linux proc resident-memory controls",
                });
            }
            let output = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&config.output)
                .map_err(|error| io("create-new-record", &config.output, error))?;
            let dhat_path = config.output.with_extension("dhat.json");
            if dhat_path.exists() {
                return Err(Failure::Artifact {
                    path: dhat_path,
                    reason: ArtifactReason::Existing,
                    actual: None,
                });
            }
            let proc = if config.mode == Mode::Rss {
                Some(File::open("/proc/self/status").map_err(|error| {
                    io("open", std::path::Path::new("/proc/self/status"), error)
                })?)
            } else {
                None
            };
            let mut observer = Self {
                profiler: None,
                samples: [None; 16],
                count: 0,
                proc,
                proc_buffer: [0; 8192],
                output,
                dhat_path,
            };
            if config.mode == Mode::Rss {
                let _warm = observer.rss()?;
            }
            if config.mode == Mode::Heap {
                observer.profiler = Some(
                    dhat::Profiler::builder()
                        .file_name(&observer.dhat_path)
                        .build(),
                );
            }
            observer.sample(Phase::Baseline)?;
            Ok(observer)
        }
        pub(crate) fn sample(&mut self, phase: Phase) -> Result<(), Failure> {
            let observation = if self.profiler.is_some() {
                Observation::Heap(Heap::get()?)
            } else {
                self.rss()?
            };
            self.push(phase, observation)
        }
        pub(crate) fn not_applicable(
            &mut self,
            phase: Phase,
            reason: Absence,
        ) -> Result<(), Failure> {
            self.sample(phase)?;
            if let Some(Some(sample)) = self.samples[..self.count].last_mut() {
                sample.absence = Some(reason);
            }
            Ok(())
        }

        fn push(&mut self, phase: Phase, observation: Observation) -> Result<(), Failure> {
            let Some(slot) = self.samples.get_mut(self.count) else {
                return Err(Failure::Protocol {
                    phase,
                    expected_capacity: 16,
                    actual_count: number(self.count, "observation-count")?,
                });
            };
            *slot = Some(Sample {
                phase,
                observation,
                absence: None,
            });
            self.count += 1;
            Ok(())
        }
        fn rss(&mut self) -> Result<Observation, Failure> {
            let path = std::path::Path::new("/proc/self/status");
            let Some(proc) = self.proc.as_mut() else {
                return Err(Failure::Unsupported {
                    platform: std::env::consts::OS,
                    capability: "RSS reader without profiler",
                });
            };
            proc.rewind().map_err(|error| io("rewind", path, error))?;
            let mut length = 0;
            loop {
                let read = proc
                    .read(&mut self.proc_buffer[length..])
                    .map_err(|error| io("read", path, error))?;
                if read == 0 {
                    break;
                }
                length += read;
                if length == self.proc_buffer.len() {
                    return Err(Failure::Proc(Box::new(ProcCause {
                        path: path.to_owned(),
                        field: "status-size",
                        raw_line: self.proc_buffer.to_vec(),
                        raw_value: Vec::new(),
                        expected_unit: "bytes",
                        actual_unit: None,
                        reason: ProcReason::Capacity {
                            maximum: number(self.proc_buffer.len(), "proc-capacity")?,
                            observed: number(length, "proc-length")?,
                        },
                    })));
                }
            }
            let data = &self.proc_buffer[..length];
            Ok(Observation::Rss {
                resident_kib: proc_field(data, "VmRSS:")?,
                high_water_kib: proc_field(data, "VmHWM:")?,
            })
        }
        pub(crate) fn finish<T: Serialize, E: Serialize>(
            mut self,
            config: &Config,
            result: Result<T, E>,
        ) -> Result<bool, Failure> {
            let control_difference = if config.control && self.profiler.is_some() {
                self.control_difference()
            } else {
                None
            };
            drop(self.profiler.take()); // Every later path is outside the heap interval.
            if let Some(difference) = control_difference {
                self.write_failure(config, &Failure::ObserverAllocated(Box::new(difference)))?;
                return Ok(false);
            }
            match result {
                Ok(semantic) => {
                    if config.mode == Mode::Heap
                        && let Err(cause) = validate_dhat(&self.dhat_path)
                    {
                        self.write_failure(config, &cause)?;
                        return Ok(false);
                    }
                    let record = Success {
                        version: 1,
                        status: Status::Success,
                        identity: config,
                        fixture: config.case(),
                        samples: &self.samples[..self.count],
                        semantic,
                        allocator: "dhat-wrapper; profiler enabled only for heap mode",
                    };
                    write_json(&mut self.output, &config.output, &record)?;
                    Ok(true)
                }
                Err(cause) => {
                    self.write_failure(config, &cause)?;
                    Ok(false)
                }
            }
        }
        fn write_failure(
            &mut self,
            config: &Config,
            cause: &impl Serialize,
        ) -> Result<(), Failure> {
            #[derive(Serialize)]
            struct Rejected<'identity, T> {
                version: u32,
                status: Status,
                identity: &'identity Config,
                phase: Phase,
                cause: &'identity T,
            }
            let phase = self.samples[..self.count]
                .iter()
                .flatten()
                .last()
                .map_or(Phase::Baseline, |sample| sample.phase);
            write_json(
                &mut self.output,
                &config.output,
                &Rejected {
                    version: 1,
                    status: Status::Failure,
                    identity: config,
                    phase,
                    cause,
                },
            )
        }
        fn control_difference(&self) -> Option<HeapDifference> {
            let mut initial = None;
            for sample in self.samples[..self.count].iter().flatten() {
                let Observation::Heap(after) = sample.observation else {
                    continue;
                };
                let Some(before) = initial else {
                    initial = Some(after);
                    continue;
                };
                if !after.same_allocations(before) {
                    return Some(HeapDifference { before, after });
                }
            }
            None
        }
    }

    pub(crate) fn count(value: usize, metric: &'static str) -> Result<u64, Failure> {
        number(value, metric)
    }

    fn proc_field(data: &[u8], field: &'static str) -> Result<u64, Failure> {
        let fail = |line: &[u8], value: &[u8], unit: Option<&[u8]>, refusal_reason| {
            Failure::Proc(Box::new(ProcCause {
                path: PathBuf::from("/proc/self/status"),
                field,
                raw_line: line.to_vec(),
                raw_value: value.to_vec(),
                expected_unit: "kB",
                actual_unit: unit.map(<[u8]>::to_vec),
                reason: refusal_reason,
            }))
        };
        let mut result = None;
        for line in data.split(|byte| *byte == b'\n') {
            if !line.starts_with(field.as_bytes()) {
                continue;
            }
            if result.is_some() {
                return Err(fail(line, b"", None, ProcReason::Duplicate));
            }
            let text = std::str::from_utf8(line).map_err(|cause| {
                fail(
                    line,
                    b"",
                    None,
                    ProcReason::InvalidUtf8(Utf8Cause { cause }),
                )
            })?;
            let mut fields = text.split_ascii_whitespace();
            let _label = fields.next();
            let raw = fields
                .next()
                .ok_or_else(|| fail(line, b"", None, ProcReason::MissingValue))?;
            let unit = fields.next();
            let value = raw.parse::<u64>().map_err(|cause| {
                fail(
                    line,
                    raw.as_bytes(),
                    unit.map(str::as_bytes),
                    ProcReason::InvalidInteger(ParseCause { cause }),
                )
            })?;
            if unit != Some("kB") {
                return Err(fail(
                    line,
                    raw.as_bytes(),
                    unit.map(str::as_bytes),
                    ProcReason::WrongUnit,
                ));
            }
            if fields.next().is_some() {
                return Err(fail(
                    line,
                    raw.as_bytes(),
                    unit.map(str::as_bytes),
                    ProcReason::ExtraToken,
                ));
            }
            result = Some(value);
        }
        result.ok_or_else(|| fail(data, b"", None, ProcReason::Missing))
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn proc_fields_refuse_missing_duplicate_bad_unit_and_overflow() {
            use super::proc_field;
            assert_eq!(
                proc_field(b"VmRSS: 12 kB\n", "VmRSS:").ok(),
                Some(12),
                "valid RSS"
            );
            let overflow = proc_field(b"VmRSS: 18446744073709551616 kB\n", "VmRSS:")
                .expect_err("real u64 overflow refuses");
            let super::Failure::Proc(operand) = &overflow else {
                panic!("whole proc error required");
            };
            let super::ProcReason::InvalidInteger(original) = &operand.reason else {
                panic!("original parser cause required");
            };
            assert!(
                std::error::Error::source(original).is_some(),
                "original std source survives"
            );
            let wire = serde_json::to_value(&overflow).expect("whole proc cause wire");
            assert_eq!(
                wire["Proc"]["raw_value"],
                serde_json::to_value(b"18446744073709551616".as_slice()).expect("raw bytes"),
                "whole input retained"
            );
            assert_eq!(
                wire["Proc"]["reason"]["InvalidInteger"]["cause"]["debug_presentation"],
                format!("{:?}", original.cause),
                "foreign cause distinctions survive serialization"
            );
            for bad in [
                b"".as_slice(),
                b"VmRSS: 1 bytes\n",
                b"VmRSS: 1 kB\nVmRSS: 2 kB\n",
                b"VmRSS: 18446744073709551616 kB\n",
            ] {
                assert!(
                    proc_field(bad, "VmRSS:").is_err(),
                    "malformed resident evidence refused"
                );
            }
        }
        #[test]
        fn selector_refuses_empty_unknown_and_duplicate_input() {
            use super::Config;
            assert!(
                Config::parse(Vec::new(), &["actual"]).is_err(),
                "empty selection is not acceptance"
            );
            let repeated = vec!["--row".to_owned(); 16];
            assert!(
                Config::parse(repeated, &["actual"]).is_err(),
                "duplicate flags refused"
            );
        }
    }
}

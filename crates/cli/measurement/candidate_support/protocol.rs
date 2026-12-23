// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Cold experiment grammar and identity, separate from whole error ownership.
#![allow(
    clippy::redundant_pub_crate,
    clippy::field_scoped_visibility_modifiers,
    reason = "Private sibling protocol DTOs must not become an external API"
)]
use super::super::candidate_fixtures::Case;
use super::failure::{Failure, number};
use serde::Serialize;
use std::path::PathBuf;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub(crate) enum Mode {
    Heap,
    Rss,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub(crate) enum Phase {
    Baseline,
    OwnerConstructed,
    OwnerLive,
    KeyPreparation,
    QueryBaseline,
    ResultLive,
    BorrowReleased,
    ResultDropped,
    OwnerDropped,
    CompletedCalls,
}

#[derive(Debug, Serialize)]
pub(crate) enum SelectorReason {
    ArgumentCount {
        expected: u64,
        observed: u64,
    },
    Missing {
        key: &'static str,
    },
    Duplicate {
        key: String,
        first: String,
        second: String,
    },
    Unknown {
        key: String,
        value: String,
    },
    Value {
        key: &'static str,
        actual: String,
        expected: Vec<String>,
    },
}
#[derive(Debug, Serialize)]
pub(crate) struct Config {
    pub(crate) argv: Vec<String>,
    pub(crate) row: String,
    pub(crate) mode: Mode,
    pub(crate) output: PathBuf,
    pub(crate) run_id: String,
    pub(crate) side: String,
    pub(crate) control: bool,
    pub(crate) queries: u32,
}
impl Config {
    pub(crate) fn parse(argv: Vec<String>, rows: &[&str]) -> Result<Self, Failure> {
        const FLAGS: &[&str] = &[
            "--row",
            "--observe",
            "--queries",
            "--output",
            "--run-id",
            "--side",
            "--control",
        ];
        let fail = |reason| Failure::Selector {
            argv: argv.clone(),
            reason: Box::new(reason),
        };
        let expected_arguments = FLAGS.len() * 2;
        if argv.len() != expected_arguments {
            return Err(fail(SelectorReason::ArgumentCount {
                expected: number(expected_arguments, "expected-argv-count")?,
                observed: number(argv.len(), "argv-count")?,
            }));
        }
        let mut fields = std::collections::BTreeMap::new();
        let (pairs, _remainder) = argv.as_chunks::<2>();
        for [key, value] in pairs {
            if !FLAGS.contains(&key.as_str()) {
                return Err(fail(SelectorReason::Unknown {
                    key: key.clone(),
                    value: value.clone(),
                }));
            }
            if let Some(first) = fields.insert(key.as_str(), value.as_str()) {
                return Err(fail(SelectorReason::Duplicate {
                    key: key.clone(),
                    first: first.to_owned(),
                    second: value.clone(),
                }));
            }
        }
        let get = |key: &'static str| {
            fields
                .get(key)
                .copied()
                .ok_or_else(|| fail(SelectorReason::Missing { key }))
        };
        let choose = |key: &'static str, choices: &[&str]| -> Result<&str, Failure> {
            let value = get(key)?;
            if choices.contains(&value) {
                Ok(value)
            } else {
                Err(fail(SelectorReason::Value {
                    key,
                    actual: value.to_owned(),
                    expected: choices.iter().map(|choice| (*choice).to_owned()).collect(),
                }))
            }
        };
        let row = choose("--row", rows)?;
        choose("--queries", &["100"])?;
        let mode = match choose("--observe", &["heap", "rss"])? {
            "heap" => Mode::Heap,
            _ => Mode::Rss,
        };
        let control = choose("--control", &["workload", "observer"])? == "observer";
        let side = choose("--side", &["baseline", "candidate"])?;
        let run_id = get("--run-id")?;
        if run_id.is_empty() {
            return Err(fail(SelectorReason::Value {
                key: "--run-id",
                actual: run_id.to_owned(),
                expected: vec!["nonempty run identity".to_owned()],
            }));
        }
        Ok(Self {
            row: row.to_owned(),
            mode,
            output: PathBuf::from(get("--output")?),
            run_id: run_id.to_owned(),
            side: side.to_owned(),
            control,
            queries: 100,
            argv: argv.clone(),
        })
    }
    pub(crate) fn case(&self) -> Case {
        if self.row.contains("isolates-4096") {
            Case::Isolates
        } else if self.row.contains("chain-4096") {
            Case::Chain
        } else {
            Case::Objective
        }
    }
    pub(crate) fn active(&self) -> bool {
        !self.row.ends_with("-inactive")
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(crate) enum Absence {
    OwnerAbsentInControl,
    InternalOwnerDroppedOnReturn,
    UnitReturn,
}
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    Success,
    Failure,
    Unavailable,
}

#[cfg(test)]
mod tests {
    use super::Config;

    fn arguments(side: &str, mode: &str, control: &str) -> Vec<String> {
        [
            "--row",
            "actual",
            "--observe",
            mode,
            "--queries",
            "100",
            "--output",
            "/tmp/not-opened",
            "--run-id",
            "control",
            "--side",
            side,
            "--control",
            control,
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    }

    #[test]
    fn observer_grammar_carries_run_and_side_without_git_provenance() {
        for side in ["baseline", "candidate"] {
            for mode in ["heap", "rss"] {
                for control in ["workload", "observer"] {
                    let argv = arguments(side, mode, control);
                    let cfg = Config::parse(argv.clone(), &["actual"])
                        .expect("the complete observer grammar accepts");
                    let wire = serde_json::to_value(cfg).expect("whole config serializes");
                    assert_eq!(
                        wire["side"], side,
                        "whole config preserves the actual observer side"
                    );
                    assert_eq!(
                        wire["run_id"], "control",
                        "whole config preserves the actual run identity"
                    );
                    assert_eq!(
                        wire["argv"],
                        serde_json::to_value(argv).expect("argv serializes"),
                        "successful config preserves every original argument"
                    );
                    assert!(
                        wire.get("parent").is_none(),
                        "Git provenance belongs to build receipts"
                    );
                }
            }
        }
    }

    fn refusal(argv: Vec<String>, reason: &str) -> serde_json::Value {
        let cause = Config::parse(argv.clone(), &["actual"]).expect_err("invalid grammar refuses");
        let wire = serde_json::to_value(cause).expect("whole selector failure serializes");
        assert_eq!(
            wire["Selector"]["argv"],
            serde_json::to_value(argv).expect("argv serializes"),
            "selector refusal preserves every original argument"
        );
        assert!(
            wire["Selector"]["reason"].get(reason).is_some(),
            "the exact reason survives"
        );
        wire
    }

    #[test]
    fn observer_grammar_refuses_old_provenance_and_preserves_whole_operands() {
        let original = arguments("candidate", "heap", "observer");
        for flag in ["--parent", "--not-a-flag"] {
            let mut unknown = original.clone();
            unknown[0] = flag.to_owned();
            refusal(unknown, "Unknown");
        }
        let mut duplicate = original.clone();
        duplicate[10] = "--row".to_owned();
        refusal(duplicate, "Duplicate");
        let mut old_protocol = original.clone();
        old_protocol.extend(["--parent".to_owned(), "historical-source-claim".to_owned()]);
        let wire = refusal(old_protocol, "ArgumentCount");
        assert_eq!(
            wire["Selector"]["reason"]["ArgumentCount"]["expected"], 14_u64,
            "the sole flag universe determines the parent-free argument count"
        );
        assert_eq!(
            wire["Selector"]["reason"]["ArgumentCount"]["observed"], 16_u64,
            "the whole refusal retains the obsolete protocol argument count"
        );
        let mut partial = original.clone();
        partial.truncate(partial.len() - 2);
        refusal(partial, "ArgumentCount");
        let mut odd = original.clone();
        odd.pop();
        refusal(odd, "ArgumentCount");
        let mut zero = original.clone();
        zero[5] = "0".to_owned();
        refusal(zero, "Value");
        let mut empty_run = original;
        empty_run[9].clear();
        refusal(empty_run, "Value");
    }
}

// SPDX-License-Identifier: MPL-2.0

//! Benchmark the first-party exact-one adapter against bounded DIMACS inputs.

#![allow(clippy::print_stdout, reason = "the probe emits a JSON timing record")]

use std::ffi::OsStr;
use std::fs::File;
use std::io::{Read, Take};
use std::num::NonZeroU64;
use std::path::Path;
use std::time::Instant;

use constraint_solver_conflict_graph_backend::ConflictGraphCandidateSelectionBackend;
use constraint_solver_model::{
    BackendEvidence, CandidateSelectionBackend, CandidateSelectionSolveRequest,
    CandidateSelectionStatus, CpSolveBudget, ValidatedCandidateModel,
};
use serde_json::json;

use constraint_solver_conflict_graph_backend::boolean_clauses::{
    BooleanFormula, BooleanVerdict, ClauseLimits, LearningLimits, LearningMode,
};

const BYTE_LIMIT: u64 = 16 * 1024 * 1024;
const VARIABLE_LIMIT: usize = 16_384;
const CLAUSE_LIMIT: usize = 65_536;
const LITERAL_LIMIT: usize = 262_144;
const CLAUSE_WIDTH_LIMIT: usize = 256;
const MAX_LEARNED_WIDTH: usize = 512;

struct Formula {
    variables: usize,
    clauses: Vec<Vec<i32>>,
    literals: usize,
}

fn read_dimacs(path: &Path) -> Result<Formula, String> {
    let mut file: Take<File> = File::open(path)
        .map_err(|error| error.to_string())?
        .take(BYTE_LIMIT + 1);
    let mut source = String::new();
    file.read_to_string(&mut source)
        .map_err(|error| error.to_string())?;
    if source.len() as u64 > BYTE_LIMIT {
        return Err("DIMACS byte limit exceeded".into());
    }

    parse_dimacs(&source)
}

fn parse_dimacs(source: &str) -> Result<Formula, String> {
    let mut lines = source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('c'));
    let fields: Vec<_> = lines
        .next()
        .ok_or("missing DIMACS header")?
        .split_whitespace()
        .collect();
    let ["p", "cnf", variables, clauses] = fields.as_slice() else {
        return Err("expected a p cnf header".into());
    };
    let variables = variables
        .parse::<usize>()
        .map_err(|_| "invalid variable count")?;
    let expected_clauses = clauses
        .parse::<usize>()
        .map_err(|_| "invalid clause count")?;
    if variables > VARIABLE_LIMIT || expected_clauses > CLAUSE_LIMIT {
        return Err("DIMACS variable or clause limit exceeded".into());
    }

    let mut clauses = Vec::with_capacity(expected_clauses);
    let mut pending = Vec::new();
    let mut literals = 0;
    for token in lines.flat_map(str::split_whitespace) {
        let literal = token.parse::<i32>().map_err(|_| "invalid signed literal")?;
        if literal == 0 {
            if clauses.len() == expected_clauses {
                return Err("more clauses than declared".into());
            }
            clauses.push(std::mem::take(&mut pending));
        } else {
            let number = literal.unsigned_abs() as usize;
            if number > variables || literals == LITERAL_LIMIT {
                return Err("DIMACS literal or literal-occurrence limit exceeded".into());
            }
            // The backend prepares reverse masks before its search-cycle
            // budget starts. Their size grows with clause width per conflict.
            if pending.len() == CLAUSE_WIDTH_LIMIT {
                return Err("DIMACS clause width limit exceeded".into());
            }
            pending.push(literal);
            literals += 1;
        }
    }
    if !pending.is_empty() || clauses.len() != expected_clauses {
        return Err("unterminated clause or incorrect clause count".into());
    }
    Ok(Formula {
        variables,
        clauses,
        literals,
    })
}

fn learned_width(argument: &OsStr) -> Result<usize, String> {
    argument
        .to_str()
        .and_then(|width| width.parse().ok())
        .filter(|width| (1..=MAX_LEARNED_WIDTH).contains(width))
        .ok_or_else(|| format!("expected a learned width from 1 to {MAX_LEARNED_WIDTH}"))
}

fn learning_mode(mode: &str) -> Option<LearningMode> {
    match mode {
        "learning" => Some(LearningMode::Scan),
        "learning-indexed" => Some(LearningMode::Indexed),
        "learning-minimized" => Some(LearningMode::MinimizedScan),
        "learning-indexed-minimized" => Some(LearningMode::MinimizedIndexed),
        _ => None,
    }
}

fn main() -> Result<(), String> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let (path, budget, mode, width) = match arguments.as_slice() {
        [path, budget] => (path, budget, None, CLAUSE_WIDTH_LIMIT),
        [path, budget, mode]
            if mode.to_str().is_some_and(|mode| {
                matches!(mode, "direct" | "watched") || learning_mode(mode).is_some()
            }) =>
        {
            (path, budget, mode.to_str(), CLAUSE_WIDTH_LIMIT)
        }
        [path, budget, mode, option, width]
            if mode.to_str().and_then(learning_mode).is_some() && option == "--learned-width" =>
        {
            (path, budget, mode.to_str(), learned_width(width)?)
        }
        _ => {
            return Err(concat!(
                "usage: workbench_clause_probe FILE BUDGET ",
                "[direct|watched|learning|learning-indexed|learning-minimized|learning-indexed-minimized ",
                "[--learned-width WIDTH]]"
            )
            .into());
        }
    };
    let budget = budget
        .to_str()
        .ok_or("invalid cycle limit")?
        .parse::<NonZeroU64>()
        .map_err(|_| "expected a positive cycle limit")?;
    let start = Instant::now();
    let formula = read_dimacs(Path::new(path))?;
    let validated = BooleanFormula::new(
        formula.variables,
        &formula.clauses,
        ClauseLimits {
            variables: VARIABLE_LIMIT,
            clauses: CLAUSE_LIMIT,
            literal_occurrences: LITERAL_LIMIT,
            clause_width: CLAUSE_WIDTH_LIMIT,
        },
    )
    .map_err(|error| error.to_string())?;
    let parsed = start.elapsed();
    if let Some(mode) = mode {
        let (verdict, work, learning) = if let Some(learning_mode) = learning_mode(mode) {
            let limits = LearningLimits {
                work: budget,
                learned_clauses: CLAUSE_LIMIT,
                learned_literals: LITERAL_LIMIT,
                learned_clause_width: width,
            };
            let answer = validated.solve_learning_with_mode(limits, learning_mode)?;
            let learning = json!({
                "learned_clauses": answer.learned_clauses,
                "learned_literals": answer.learned_literals,
                "learned_width_limit": width,
                "nonchronological_jumps": answer.nonchronological_jumps,
                "cutoff": answer.cutoff,
            });
            #[cfg(feature = "clause-learning-profile")]
            let learning = {
                let mut result = learning;
                result["phase_work"] = json!(answer.phase_work);
                result["raw_learned_literals"] = json!(answer.raw_learned_literals);
                result["widest_raw_clause"] = json!(answer.widest_raw_clause);
                result["widest_retained_clause"] = json!(answer.widest_retained_clause);
                result
            };
            (answer.verdict, answer.work, Some(learning))
        } else {
            let answer = if mode == "watched" {
                validated.solve_watched(budget)
            } else {
                validated.solve_direct(budget)
            };
            (answer.verdict, answer.work, None)
        };
        let solved = start.elapsed() - parsed;
        let (verdict, assignment) = match verdict {
            BooleanVerdict::Sat(bits) if validated.satisfies(&bits) => ("sat", Some(bits)),
            BooleanVerdict::Sat(_) => {
                return Err("direct solver witness violates an input clause".into());
            }
            BooleanVerdict::Unsat => ("unsat", None),
            BooleanVerdict::Unknown => ("unknown", None),
            BooleanVerdict::Unsupported => {
                return Err("direct solver unexpectedly refused its input".into());
            }
        };
        println!(
            "{}",
            json!({
                "backend": mode,
                "verdict": verdict,
                "assignment": assignment,
                "work_limit": budget.get().to_string(),
                "search_work": work,
                "learning": learning,
                "variables": formula.variables,
                "clauses": formula.clauses.len(),
                "literal_occurrences": formula.literals,
                "wall_us": {
                    "parse": parsed.as_micros().to_string(),
                    "solve": solved.as_micros().to_string(),
                },
            })
        );
        return Ok(());
    }
    let Some(model) = validated.candidate_problem() else {
        let detection = start.elapsed() - parsed;
        println!(
            "{}",
            json!({
                "verdict": "unsat", "reason": "empty_clause",
                "backend_status": null, "backend_termination": null,
                "variables": formula.variables,
                "clauses": formula.clauses.len(),
                "literal_occurrences": formula.literals,
                "choice_groups": 0, "conflict_edges": 0,
                "budget_cycles": budget.get().to_string(),
                "search_work": null, "assignment": null,
                "wall_us": {
                    "parse": parsed.as_micros().to_string(),
                    "detect_empty_clause": detection.as_micros().to_string(),
                    "construct": null, "validate_and_index": null,
                    "backend_prepare_and_search": null, "report": null,
                    "decode_and_verify": null,
                },
            })
        );
        return Ok(());
    };
    let prepared = start.elapsed();
    let request = CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(&model).map_err(|error| error.to_string())?)
        .budget(CpSolveBudget::search_cycle_limit(budget))
        .build();
    let indexed = start.elapsed();
    let outcome = ConflictGraphCandidateSelectionBackend.solve_request(request);
    let traversed = start.elapsed();
    let termination = outcome.termination().clone();
    let report = outcome.into_report();
    let solved = start.elapsed();
    // This report was produced from the candidate problem above. Keep this
    // benchmark-only conversion scoped to that call, including for UNSAT.
    let assignment = report
        .assignment()
        .map(|candidate| validated.decode(candidate))
        .transpose()?;
    if assignment
        .as_ref()
        .is_some_and(|bits| !validated.satisfies(bits))
    {
        return Err("solver witness violates an input clause".into());
    }
    let verdict = match (report.status(), assignment.is_some()) {
        (CandidateSelectionStatus::Optimal | CandidateSelectionStatus::Feasible, true) => "sat",
        (CandidateSelectionStatus::Infeasible, false) => "unsat",
        (CandidateSelectionStatus::Unknown, false) => "unknown",
        (CandidateSelectionStatus::Unsupported { .. }, false) => "unsupported",
        _ => return Err("backend status disagrees with assignment availability".into()),
    };
    let checked = start.elapsed();
    let work = report
        .evidence()
        .iter()
        .find_map(|evidence| match evidence {
            BackendEvidence::CandidateSelectionSearchWork { work, .. } => Some(work),
            _ => None,
        });
    println!(
        "{}",
        json!({
            "verdict": verdict,
            "backend_status": report.status(),
            "backend_termination": termination,
            "variables": formula.variables,
            "clauses": formula.clauses.len(),
            "literal_occurrences": formula.literals,
            "choice_groups": model.items.len(),
            "conflict_edges": model.conflicts.len(),
            "budget_cycles": budget.get().to_string(),
            "search_work": work,
            "assignment": assignment,
            "wall_us": {
                "parse": parsed.as_micros().to_string(),
                "construct": (prepared - parsed).as_micros().to_string(),
                "validate_and_index": (indexed - prepared).as_micros().to_string(),
                "backend_prepare_and_search": (traversed - indexed).as_micros().to_string(),
                "report": (solved - traversed).as_micros().to_string(),
                "decode_and_verify": (checked - solved).as_micros().to_string(),
            },
        })
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::{CLAUSE_WIDTH_LIMIT, MAX_LEARNED_WIDTH, learned_width, parse_dimacs};

    #[test]
    fn learned_width_override_is_independent_and_bounded() {
        assert_eq!(learned_width(OsStr::new("1")).unwrap(), 1);
        assert_eq!(learned_width(OsStr::new("512")).unwrap(), MAX_LEARNED_WIDTH);
        for rejected in ["0", "513", "-1", "missing"] {
            assert!(learned_width(OsStr::new(rejected)).is_err());
        }
    }

    #[test]
    fn width_is_bounded_even_when_the_total_input_is_small() {
        let maximal = format!("p cnf 1 1\n{}0\n", "1 ".repeat(CLAUSE_WIDTH_LIMIT));
        let formula = parse_dimacs(&maximal).expect("width limit is inclusive");
        assert_eq!(formula.literals, CLAUSE_WIDTH_LIMIT);
        let oversized = format!("p cnf 1 1\n{}0\n", "1 ".repeat(CLAUSE_WIDTH_LIMIT + 1));
        assert_eq!(
            parse_dimacs(&oversized).err().as_deref(),
            Some("DIMACS clause width limit exceeded")
        );
    }
}

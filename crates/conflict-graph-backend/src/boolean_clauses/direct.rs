// SPDX-License-Identifier: MPL-2.0

mod watches;
#[cfg(any(test, feature = "clause-learning-profile"))]
pub use watches::LearningPhaseWork;
pub use watches::{
    LearningAnswer, LearningLimits, LearningMode, LearningProof, LearningStop, ProofRecordingLimits,
};

use std::num::NonZeroU64;

use super::{BooleanFormula, BooleanVerdict, Literal};

/// Deterministic search counters for the direct Boolean solver.
#[derive(Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct DirectClauseWork {
    /// Charged clause visits, literal visits, decisions and trail pops.
    pub work: u64,
    /// Branch assignments, including the complementary branch on backtrack.
    pub decisions: u64,
    /// Assignments forced by an unsatisfied unit clause.
    pub propagations: u64,
    /// Clauses proven false under the current partial assignment.
    pub conflicts: u64,
    /// Largest number of simultaneously assigned variables.
    pub trail_high_water: usize,
}

/// A direct-clause verdict and work counters.
#[derive(Debug)]
pub struct DirectClauseAnswer {
    pub verdict: BooleanVerdict,
    pub work: DirectClauseWork,
}

#[derive(Clone, Copy)]
struct Frame {
    literal: Literal,
    checkpoint: usize,
    tried_complement: bool,
}

struct Search<'a> {
    clauses: &'a [Vec<Literal>],
    values: Vec<Option<bool>>,
    trail: Vec<usize>,
    frames: Vec<Frame>,
    limit: u64,
    work: DirectClauseWork,
}

enum Scan {
    Satisfied,
    Contradiction,
    Unit(Literal),
    Branch(Literal),
}

#[cfg_attr(test, derive(Debug))]
struct ExhaustedBudget;

impl BooleanFormula {
    /// Solve the signed clauses directly with deterministic unit propagation
    /// and backtracking. An exhausted work allowance returns Unknown.
    pub fn solve_direct(&self, work_limit: NonZeroU64) -> DirectClauseAnswer {
        let mut search = Search::new(self, work_limit);
        let verdict = search.run().unwrap_or(BooleanVerdict::Unknown);
        DirectClauseAnswer {
            verdict,
            work: search.work,
        }
    }
}

impl<'a> Search<'a> {
    fn new(formula: &'a BooleanFormula, work_limit: NonZeroU64) -> Self {
        Self {
            clauses: &formula.clauses,
            values: vec![None; formula.variables],
            trail: Vec::new(),
            frames: Vec::new(),
            limit: work_limit.get(),
            work: DirectClauseWork::default(),
        }
    }

    fn charge(&mut self) -> Result<(), ExhaustedBudget> {
        if self.work.work == self.limit {
            return Err(ExhaustedBudget);
        }
        self.work.work += 1;
        Ok(())
    }

    fn assign(&mut self, literal: Literal) {
        debug_assert!(self.values[literal.variable].is_none());
        self.values[literal.variable] = Some(literal.positive);
        self.trail.push(literal.variable);
        self.work.trail_high_water = self.work.trail_high_water.max(self.trail.len());
    }

    fn decide(&mut self, literal: Literal) -> Result<(), ExhaustedBudget> {
        self.charge()?;
        self.work.decisions += 1;
        self.assign(literal);
        Ok(())
    }

    fn scan(&mut self) -> Result<Scan, ExhaustedBudget> {
        let mut shortest = None;
        for clause in self.clauses {
            self.charge()?;
            let mut first = None;
            let mut unassigned = 0usize;
            let mut satisfied = false;
            for &literal in clause {
                self.charge()?;
                match self.values[literal.variable] {
                    Some(value) if value == literal.positive => {
                        satisfied = true;
                        break;
                    }
                    Some(_) => {}
                    None => {
                        first.get_or_insert(literal);
                        unassigned += 1;
                    }
                }
            }
            if satisfied {
                continue;
            }
            let Some(first_unassigned) = first else {
                return Ok(Scan::Contradiction);
            };
            if unassigned == 1 {
                return Ok(Scan::Unit(first_unassigned));
            }
            if shortest.is_none_or(|(count, _)| unassigned < count) {
                shortest = Some((unassigned, first_unassigned));
            }
        }
        Ok(shortest.map_or(Scan::Satisfied, |(_, literal)| Scan::Branch(literal)))
    }

    fn backtrack(&mut self) -> Result<bool, ExhaustedBudget> {
        while let Some(mut frame) = self.frames.pop() {
            while self.trail.len() > frame.checkpoint {
                self.charge()?;
                let variable = self.trail.pop().expect("trail extends past checkpoint");
                self.values[variable] = None;
            }
            if !frame.tried_complement {
                let complement = Literal {
                    variable: frame.literal.variable,
                    positive: !frame.literal.positive,
                };
                self.decide(complement)?;
                frame.tried_complement = true;
                self.frames.push(frame);
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn advance(&mut self, step: Scan) -> Result<Option<BooleanVerdict>, ExhaustedBudget> {
        match step {
            Scan::Satisfied => {
                return Ok(Some(BooleanVerdict::Sat(
                    self.values
                        .iter()
                        .map(|value| value.unwrap_or(false))
                        .collect(),
                )));
            }
            Scan::Contradiction => {
                self.work.conflicts += 1;
                if !self.backtrack()? {
                    return Ok(Some(BooleanVerdict::Unsat));
                }
            }
            Scan::Unit(literal) => {
                self.work.propagations += 1;
                self.assign(literal);
            }
            Scan::Branch(literal) => {
                let checkpoint = self.trail.len();
                self.decide(literal)?;
                self.frames.push(Frame {
                    literal,
                    checkpoint,
                    tried_complement: false,
                });
            }
        }
        Ok(None)
    }

    fn run(&mut self) -> Result<BooleanVerdict, ExhaustedBudget> {
        loop {
            let step = self.scan()?;
            if let Some(answer) = self.advance(step)? {
                return Ok(answer);
            }
        }
    }
}

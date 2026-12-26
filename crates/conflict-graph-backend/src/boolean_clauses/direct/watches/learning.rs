// SPDX-License-Identifier: MPL-2.0

use std::num::NonZeroU64;

use super::{BooleanFormula, BooleanVerdict, ExhaustedBudget, Literal, Search, Watches};
use crate::boolean_clauses::DirectClauseWork;

mod decision_heap;
use decision_heap::DecisionHeap;

#[cfg(test)]
mod proof_tests;

#[cfg(any(test, feature = "clause-learning-profile"))]
mod phase_work;
#[cfg(any(test, feature = "clause-learning-profile"))]
pub use phase_work::LearningPhaseWork;
#[cfg(any(test, feature = "clause-learning-profile"))]
use phase_work::{Phase, PhaseMeter};

/// Bounds for asserting-clause search.
#[derive(Clone, Copy, Debug)]
pub struct LearningLimits {
    pub work: NonZeroU64,
    pub learned_clauses: usize,
    pub learned_literals: usize,
    pub learned_clause_width: usize,
}

/// Reason an incomplete clause-learning search stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LearningStop {
    Work,
    LearnedStorage,
}

/// Result and measurements from the clause-learning backend.
#[derive(Debug)]
pub struct LearningAnswer {
    pub verdict: BooleanVerdict,
    pub work: DirectClauseWork,
    #[cfg(any(test, feature = "clause-learning-profile"))]
    pub phase_work: LearningPhaseWork,
    pub learned_clauses: usize,
    pub learned_literals: usize,
    pub nonchronological_jumps: u64,
    pub cutoff: Option<LearningStop>,
}

enum Stop {
    Cutoff(LearningStop),
    Invariant(&'static str),
}

impl From<ExhaustedBudget> for Stop {
    fn from(_: ExhaustedBudget) -> Self {
        Self::Cutoff(LearningStop::Work)
    }
}

struct Learning {
    #[cfg(any(test, feature = "clause-learning-profile"))]
    phase_meter: PhaseMeter,
    level_starts: Vec<usize>,
    levels: Vec<usize>,
    reasons: Vec<Option<usize>>,
    activity: Vec<u64>,
    decision_heap: Option<DecisionHeap>,
    marks: Vec<u64>,
    mark: u64,
    learned_clauses: usize,
    learned_literals: usize,
    nonchronological_jumps: u64,
}

impl BooleanFormula {
    /// Solve with watched propagation and first-UIP asserting clauses.
    /// Learned storage and search work are independently capped.
    pub fn solve_learning(&self, limits: LearningLimits) -> Result<LearningAnswer, &'static str> {
        self.solve_learning_inner(
            limits,
            false,
            #[cfg(test)]
            &mut |_| {},
        )
    }

    /// Use an indexed selector with the same completed search order as the scan.
    /// The deterministic work limit also charges heap maintenance.
    pub fn solve_learning_indexed(
        &self,
        limits: LearningLimits,
    ) -> Result<LearningAnswer, &'static str> {
        self.solve_learning_inner(
            limits,
            true,
            #[cfg(test)]
            &mut |_| {},
        )
    }

    fn solve_learning_inner(
        &self,
        limits: LearningLimits,
        indexed: bool,
        #[cfg(test)] record_clause: &mut dyn FnMut(&[Literal]),
    ) -> Result<LearningAnswer, &'static str> {
        let mut search = Search::new(self, limits.work);
        let mut learner = Learning {
            #[cfg(any(test, feature = "clause-learning-profile"))]
            phase_meter: PhaseMeter::default(),
            level_starts: Vec::new(),
            levels: vec![0; self.variables],
            reasons: vec![None; self.variables],
            activity: vec![0; self.variables],
            decision_heap: None,
            marks: vec![0; self.variables],
            mark: 0,
            learned_clauses: 0,
            learned_literals: 0,
            nonchronological_jumps: 0,
        };
        let checked = match Watches::prepare(&mut search) {
            Ok(Some(mut watches)) => learner.run(
                &mut search,
                &mut watches,
                limits,
                indexed,
                #[cfg(test)]
                record_clause,
            ),
            Ok(None) => Ok(BooleanVerdict::Unsat),
            Err(cutoff) => Err(cutoff.into()),
        };
        let (verdict, cutoff) = match checked {
            Ok(verdict) => (verdict, None),
            Err(Stop::Cutoff(reason)) => (BooleanVerdict::Unknown, Some(reason)),
            Err(Stop::Invariant(message)) => return Err(message),
        };
        Ok(LearningAnswer {
            verdict,
            #[cfg(any(test, feature = "clause-learning-profile"))]
            phase_work: learner.phase_meter.finish(search.work.work),
            work: search.work,
            learned_clauses: learner.learned_clauses,
            learned_literals: learner.learned_literals,
            nonchronological_jumps: learner.nonchronological_jumps,
            cutoff,
        })
    }
}

impl Learning {
    fn reason(&mut self, literal: Literal, clause: usize) {
        self.levels[literal.variable] = self.level_starts.len();
        self.reasons[literal.variable] = Some(clause);
    }

    fn choose(&mut self, search: &mut Search<'_>) -> Result<Option<Literal>, ExhaustedBudget> {
        let best = if let Some(heap) = &mut self.decision_heap {
            let choice = heap.choose(search)?;
            #[cfg(test)]
            {
                let expected = (0..self.activity.len())
                    .filter(|&variable| {
                        search.values[variable].is_none() && self.activity[variable] != 0
                    })
                    .max_by_key(|&variable| (self.activity[variable], std::cmp::Reverse(variable)));
                assert_eq!(choice, expected);
            }
            choice
        } else {
            self.scan_choice(search)?
        };
        Ok(best.map(|variable| Literal {
            variable,
            positive: true,
        }))
    }

    fn scan_choice(&self, search: &mut Search<'_>) -> Result<Option<usize>, ExhaustedBudget> {
        let mut best = None;
        for (variable, &activity) in self.activity.iter().enumerate() {
            search.charge()?;
            if activity != 0
                && search.values[variable].is_none()
                && best.is_none_or(|prior| activity > self.activity[prior])
            {
                best = Some(variable);
            }
        }
        Ok(best)
    }

    fn first_uip(
        &mut self,
        search: &mut Search<'_>,
        watches: &Watches,
        mut reason: usize,
        width_limit: usize,
    ) -> Result<(Vec<Literal>, usize), Stop> {
        self.mark += 1;
        let level = self.level_starts.len();
        let mut learned = Vec::new();
        let mut resolved = None;
        let mut pending = 0usize;
        let mut cursor = search.trail.len();
        let asserting = loop {
            for &literal in &watches.clauses[reason].literals {
                search.charge()?;
                let variable = literal.variable;
                if Some(variable) == resolved
                    || self.levels[variable] == 0
                    || self.marks[variable] == self.mark
                {
                    continue;
                }
                self.marks[variable] = self.mark;
                self.activity[variable] = self.activity[variable].saturating_add(1);
                if self.levels[variable] == level {
                    pending += 1;
                } else {
                    if learned.len() + 1 >= width_limit {
                        return Err(Stop::Cutoff(LearningStop::LearnedStorage));
                    }
                    learned.push(literal);
                }
            }
            if pending == 0 {
                return Err(Stop::Invariant("conflict is missing a current-level cause"));
            }
            let pivot = loop {
                search.charge()?;
                cursor = cursor
                    .checked_sub(1)
                    .ok_or(Stop::Invariant("marked cause is absent from the trail"))?;
                let variable = search.trail[cursor];
                if self.levels[variable] == level && self.marks[variable] == self.mark {
                    break variable;
                }
            };
            self.marks[pivot] = 0;
            pending -= 1;
            if pending == 0 {
                break Literal {
                    variable: pivot,
                    positive: !search.values[pivot]
                        .ok_or(Stop::Invariant("asserting cause is unassigned"))?,
                };
            }
            resolved = Some(pivot);
            reason =
                self.reasons[pivot].ok_or(Stop::Invariant("decision reached before first UIP"))?;
        };
        // Watch the asserting literal and a literal at the backjump level.
        let mut backjump = 0;
        let mut latest = None;
        for (index, literal) in learned.iter().enumerate() {
            search.charge()?;
            let level = self.levels[literal.variable];
            if level > backjump {
                backjump = level;
                latest = Some(index);
            }
        }
        if let Some(index) = latest {
            learned.swap(0, index);
        }
        learned.insert(0, asserting);
        Ok((learned, backjump))
    }

    fn jump(&mut self, search: &mut Search<'_>, level: usize) -> Result<(), ExhaustedBudget> {
        while self.level_starts.len() > level {
            let checkpoint = self.level_starts.pop().expect("decision level exists");
            while search.trail.len() > checkpoint {
                search.charge()?;
                let variable = search.trail.pop().expect("trail extends past checkpoint");
                search.values[variable] = None;
                self.levels[variable] = 0;
                self.reasons[variable] = None;
                if let Some(heap) = &mut self.decision_heap {
                    heap.restore(variable, self.activity[variable], search)?;
                }
            }
        }
        Ok(())
    }

    fn run(
        &mut self,
        search: &mut Search<'_>,
        watches: &mut Watches,
        limits: LearningLimits,
        indexed: bool,
        #[cfg(test)] record_clause: &mut dyn FnMut(&[Literal]),
    ) -> Result<BooleanVerdict, Stop> {
        for clause in &watches.clauses {
            for literal in &clause.literals {
                search.charge()?;
                self.activity[literal.variable] += 1;
            }
        }
        if indexed {
            self.decision_heap = Some(DecisionHeap::new(&self.activity, search)?);
        }
        loop {
            #[cfg(any(test, feature = "clause-learning-profile"))]
            self.phase_meter.enter(Phase::Propagation, search.work.work);
            if let Some(conflict) =
                watches.propagate(search, |literal, id| self.reason(literal, id))?
            {
                search.work.conflicts += 1;
                if self.level_starts.is_empty() {
                    return Ok(BooleanVerdict::Unsat);
                }
                let width = (limits.learned_literals - self.learned_literals)
                    .min(limits.learned_clause_width);
                if self.learned_clauses == limits.learned_clauses || width == 0 {
                    return Err(Stop::Cutoff(LearningStop::LearnedStorage));
                }
                #[cfg(any(test, feature = "clause-learning-profile"))]
                self.phase_meter.enter(Phase::Analysis, search.work.work);
                let (learned, backjump) = self.first_uip(search, watches, conflict, width)?;
                let nonchronological = backjump + 1 < self.level_starts.len();
                #[cfg(any(test, feature = "clause-learning-profile"))]
                self.phase_meter.enter(Phase::Undo, search.work.work);
                self.jump(search, backjump)?;
                self.nonchronological_jumps += u64::from(nonchronological);
                watches.propagated = search.trail.len();
                let asserting = learned[0];
                if search.values[asserting.variable].is_some() {
                    return Err(Stop::Invariant(
                        "learned literal was already assigned after backjump",
                    ));
                }
                #[cfg(any(test, feature = "clause-learning-profile"))]
                self.phase_meter.enter(Phase::Analysis, search.work.work);
                for literal in &learned[1..] {
                    search.charge()?;
                    if search.values[literal.variable] != Some(!literal.positive) {
                        return Err(Stop::Invariant(
                            "learned clause does not assert after backjump",
                        ));
                    }
                }
                self.learned_literals += learned.len();
                #[cfg(test)]
                record_clause(&learned);
                let id = watches.attach(learned);
                self.learned_clauses += 1;
                search.work.propagations += 1;
                search.assign(asserting);
                self.reason(asserting, id);
                continue;
            }
            #[cfg(any(test, feature = "clause-learning-profile"))]
            self.phase_meter.enter(Phase::Selection, search.work.work);
            if let Some(literal) = self.choose(search)? {
                self.level_starts.push(search.trail.len());
                search.decide(literal)?;
                self.levels[literal.variable] = self.level_starts.len();
            } else {
                return Ok(BooleanVerdict::Sat(
                    search
                        .values
                        .iter()
                        .map(|value| value.unwrap_or(false))
                        .collect(),
                ));
            }
        }
    }
}

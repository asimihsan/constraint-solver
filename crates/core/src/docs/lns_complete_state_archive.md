# Complete-State Archive For LNS

Large Neighborhood Search (LNS) repeatedly chooses a neighborhood, repairs it,
applies the repaired solution to the domain, and asks the domain for the
authoritative score.

Some acceptance policies deliberately keep exploring after a good state is
found. That is useful, but it can leave the current search state in a local
basin. A **complete-state archive** gives the solver a small, deterministic set
of coherent retained states it can restart from when progress stalls.

## What The Archive Stores

An archive entry is a complete domain snapshot after the domain has already:

1. applied a repair assignment,
2. rebuilt any derived structures it owns,
3. recomputed the authoritative `EvaluatedScore`,
4. passed the independently configured archive-admission policy.

Trajectory acceptance decides whether a proposal becomes an applied step and
advances `current`. Archive admission is a later, separate solution-management
decision; acceptance alone never guarantees retention.

For a diagram domain, that means the entry is a whole coherent layout state. It
is not a route candidate generated on an old grid, not a raw CP assignment, and
not a fragment that the generic solver tries to recombine.

Each entry carries typed report metadata:

- `StateFingerprint`: a stable domain-owned identity for the retained state.
- `EvaluatedScore`: the canonical score and model-feasibility status recorded
  after apply/rescore.
- source selector and neighborhood names.
- accepted iteration and last selected iteration.
- optional `LnsArchiveDiversityKey` for keeping different trajectories.

Duplicate fingerprints are merged deterministically. Capacity is bounded by
`LnsArchiveOptions::capacity`.

## What The Domain Implements

Archive restart needs the same complete-state hooks used by best-state
restoration:

```ignore
impl LnsProblem for MyProblem {
    type StateSnapshot = MySnapshot;

    fn snapshot_state(&self) -> Option<Self::StateSnapshot> {
        Some(self.snapshot())
    }

    fn restore_state(
        &mut self,
        snapshot: Self::StateSnapshot,
    ) -> Result<(), LnsStateRestoreError> {
        self.restore(snapshot)
    }

    fn state_fingerprint(&self) -> Option<StateFingerprint> {
        Some(self.current_fingerprint())
    }

    fn archive_diversity_key(&self) -> Option<LnsArchiveDiversityKey> {
        self.current_region_or_phase_key()
    }
}
```

If snapshots or fingerprints are unavailable, archive mode fails closed with
typed `LnsArchiveStatus` evidence instead of storing partial repair artifacts.

## How Restarts Work

The default `LnsOptions::synthetic` configuration enables an opinionated small
archive:

- capacity: `DEFAULT_ARCHIVE_CAPACITY`
- restart trigger: `DEFAULT_ARCHIVE_RESTART_AFTER_NON_IMPROVING_ITERATIONS`
- insertion: `BestScoreThenDiversity`
- selection: `RoundRobinElite`

The archive restart policy chooses a saved complete state. The adaptive
operator policy still chooses which neighborhood or destroy/repair operator to
run. Those are intentionally separate decisions:

- archive selection answers: "which accepted state should search resume from?"
- operator selection answers: "which neighborhood should we repair next?"

When a restart restores a state, selector feedback receives the archive event.
The built-in compound selector uses that signal to avoid immediately rewarding
the operator that led into the non-improving restart.

## Debugging Archive Behavior

`LnsReport::archive` summarizes the final archive status and retained entries.
Each `LnsIterationReport::archive_events` row records insertions, duplicate
merges, evictions, restart selections, and restore outcomes.

For runtime artifacts, project the report through `LnsObservabilityRows`. The
stream includes `lns.archive` rows with typed fields such as:

- `archive-event`
- `archive-status`
- `state-fingerprint`
- `source-iteration`
- `archive-selection-policy`
- `archive-restart-kind`
- `archive-restore-outcome`
- `non-improving-iterations`
- `rng-stream`

Use those fields to answer practical questions:

- Did the domain provide snapshots and fingerprints?
- Which accepted state was inserted or evicted?
- Was a restart intensification or diversification?
- Did restore succeed, fail, or restore to a mismatched score?
- Which deterministic RNG stream drove randomized selection?

The archive is deliberately shallow and deterministic. It is not MCTS,
self-play, crossover, a genetic population, or a learned rollout policy.

# Runtime Observability Sinks

Solver observability has two layers:

1. A typed record such as `SolveSummaryRecord`,
   `SearchEventObservabilityRecord`, `LnsObservabilityRecord`, or a benchmark
   terminal row.
2. An optional sink that projects that typed record into JSONL, compact text, or
   `tracing`.

The typed record is the source of truth. Logs and traces are views of the same
record, not a second string-only evidence channel.

Use `NoopObservabilitySink` when a caller does not want runtime artifacts.
Use `CollectingObservabilitySink` in tests and examples. Use
`JsonlEventObservabilitySink` when a run should leave machine-readable event
rows, and `CompactLogObservabilitySink` when a human needs a quick text file to
scan.

The core crate does not install a global `tracing` subscriber. With the
`tracing` feature enabled, `TracingObservabilitySink` mirrors the same typed
event projection through the `tracing` facade; binaries, tests, or downstream
applications own subscriber setup. The tracing mirror emits stable event/span
fields, snake_case tracing fields for every known `ObservabilityFieldKey`, and
a compact `fields` payload for complete text search.

`crates/consumer-tests` exercises this contract like a downstream application:
it enables the optional tracing feature, installs its own `tracing_subscriber`,
runs a public solve workflow, and checks tracing, JSONL, and compact-log output
from the same typed record.

Typical debugging flow:

1. Run the solver or benchmark with an event sink enabled.
2. Filter by `run.manifest_row`, `span.seed`, `span.model_id`,
   `span.iteration`, `candidate-id`, `neighborhood`, `move-key`, `backend`,
   `checker-status`, `rejection-reason`, `archive-event`,
   `state-fingerprint`, or `search-event-kind`.
3. Inspect the typed row first, then use compact logs or tracing output for
   timeline-oriented reading.

For candidate debugging, start with the benchmark event JSONL row whose
`event_name` is `lns-candidate` and match on `span.iteration` plus
`span.candidate_id`. `selected`, `checker-status`, `memory-decision`, and
`rejection-reason` explain whether the candidate was chosen, invalid,
memory-blocked, acceptance-rejected, stale, or simply worse than the selected
candidate. For backend support debugging, inspect `benchmark` rows by
`backend`, `expected-status`, `observed-status`, and `checker-status`. For
local-minimum investigations, read `lns-iteration` rows by iteration and check
`improvement`, `stagnation`, and candidate count alongside the candidate rows.
If the run uses archive restarts, read `lns-archive` rows between the
iteration row and its candidate rows. `archive-event`, `archive-status`,
`state-fingerprint`, `source-iteration`, `archive-selection-policy`,
`archive-restart-kind`, `archive-restore-outcome`,
`non-improving-iterations`, and `rng-stream` explain which complete accepted
state was inserted, merged, evicted, selected, or restored.
For non-greedy LNS acceptance, read the typed `lns-run-summary` JSONL row and
compare `latest_accepted_score`, `best_score`, and `returned_score` with
`final_state.policy`, `final_state.snapshot_status`, and
`final_state.outcome`. In compact logs or tracing fields, the same facts are
projected with labels such as `latest-accepted-score-*`, `best-score-*`,
`returned-score-*`, `final-state-policy`, `snapshot-status`, and
`final-state-outcome`. This tells you whether the run left the latest
exploratory state installed, restored the best-known domain state, or could not
restore because the domain did not supply a snapshot.

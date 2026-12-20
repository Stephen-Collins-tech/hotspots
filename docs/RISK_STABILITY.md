# Risk Score Stability & Predictability

Hotspots exists to tell teams "this is the risky code" in a way they can
trust over time. That promise only holds if the score itself behaves
predictably — the same input always yields the same output, a score doesn't
drift for reasons unrelated to the code, and when a score *does* change, the
reason is attributable.

This document is written for everyone with a stake in the outcome, not just
engineers: product managers deciding whether to trust a "release readiness"
signal, customers relying on a report, salespeople describing the product
accurately, and the engineers who build and maintain it. The first section
explains the idea in plain language. The sections after it go into the
technical detail, for readers who want it.

## In plain terms

Think of Hotspots like a smoke detector for code. A good smoke detector
should:

- **Go off for the same reason every time.** If nothing changed in the room,
  it shouldn't suddenly start beeping.
- **Not go off just because someone moved furniture in a different room.**
  A change in one file shouldn't flip the alarm on an unrelated file.
- **Tell you when its own batteries or settings changed**, so you know if a
  new alarm is because something in the room got worse, or because the
  detector itself got more sensitive.

That's what "stability and predictability" means for a risk score: the
number attached to a piece of code should reflect *that code*, should stay
put when nothing about that code changed, and any real change in the number
should be explainable. If a score bounces around for reasons that have
nothing to do with the underlying code, people stop trusting it — and a
tool used to gate releases or prioritize work is only useful if people
trust it.

The good news, covered in detail below, is that a lot of this is already
built in: the core score (called LRS, for "Local Risk Score") is calculated
per function, from that function's own structure, and is unaffected by
what happens elsewhere in the codebase — so it behaves like a reliable
measurement rather than a floating popularity contest. The tool also
double-checks its own consistency (it runs its analysis twice and confirms
it gets the same answer), and it keeps a record of the reasoning that
produced a labelled version (e.g., "Critical") so a warning can be traced
back to a cause.

The gaps, also covered below, are mostly about *transparency when something
does change* — for example, right now there's no built-in way to tell "the
number changed because the tool was upgraded" apart from "the number
changed because the code got worse." Closing gaps like that doesn't change
what the tool measures — it makes it easier to trust and explain the
numbers it already produces.

## Why this matters

A risk score that moves for the wrong reasons is worse than no score at
all: it erodes trust in CI gates (checks that can block a pull request),
makes trend reports noisy, and makes engineers stop believing a label like
"Critical" means something specific. Two different failure modes threaten
this:

- **Non-determinism** — the same commit, analyzed twice, produces different
  numbers (randomness, iteration-order bugs, clock/thread dependence).
- **Unexplained drift** — the same function's score changes because of a
  tool upgrade, an unrelated file elsewhere in the repo, or a rolling time
  window, with no signal telling the user *why*.

## A third kind of trust: how much to weigh the score at all

Everything above is about the score behaving the same way for the same
reasons. There's a related but different question: even when a score is
perfectly stable and perfectly explainable, *how much should you lean on
it for this particular repo?*

Think back to the smoke detector. A smoke detector that's properly
calibrated and never gives a false reading for no reason is still only as
useful as the batteries and sensor it's built on. Two detectors can both be
behaving exactly as designed, and still deserve different amounts of trust
— one installed in a well-maintained building with regular inspections,
one that's been sitting untouched in a neglected one. The detector itself
isn't lying in either case; the surrounding conditions change how much
weight you should put on what it tells you.

Some signals Hotspots uses — like which files tend to be touched by the
same small group of people, a pattern called ownership concentration —
turn out to be more informative on some repos than others, depending on
things like how consistently the team writes commit messages. That's not
a flaw in the signal; it's a property of the repo it's being measured on.
`signal_confidence` in the JSON output (`"low"` or `"high"`) is Hotspots'
first attempt at surfacing that directly: a label, alongside the usual
score, that says "on this specific repo, lean on this ranking a bit more"
or "treat this one as a rougher hint." It's a population-level pattern —
real on average across many repos — not a guarantee about any one repo in
particular, and it's recomputed fresh every time, because a team's commit
habits can change over the life of a project. See
[evidence and limits](https://github.com/Stephen-Collins-tech/hotspots-public-research/blob/main/docs/findings/signal-confidence-tier.md).

---

## Technical detail

*The rest of this document is aimed at engineers working on or evaluating
the scoring internals. It references specific files and functions in the
codebase.*

### A. Existing mechanisms

**Determinism is a stated architectural invariant.** `docs/ARCHITECTURE.md`
enumerates it explicitly: no randomness/clocks/threads/async in analysis,
deterministic traversal order (files by path, functions by byte offset),
whitespace/formatting invariance, and byte-for-byte identical output for
identical input. CI runs dedicated "determinism tests" that execute analysis
twice and diff the result. Several core modules (`risk.rs`, `snapshot.rs`,
`delta.rs`, `trends.rs`, `policy.rs`, `suppression.rs`) restate the same
invariants in their own doc headers — pure functions, deterministic sort
order, no snapshot mutation.

**LRS is absolute, not relative.** The Local Risk Score is a per-function
weighted sum of log-scaled, capped structural metrics (cyclomatic complexity,
nesting depth, fan-out, non-structured exits). It does not depend on any
other function or file in the repo, so it cannot shift just because unrelated
code was added or removed elsewhere. This is a deliberate design choice
(`risk.rs`, `ARCHITECTURE.md`): "LRS is per-function and named 'Local'
deliberately."

**Population-relative signals are scoped away from the core score.**
Percentile flags (top 10/5/1%) and driver-label thresholds are intentionally
relative to the repo's own distribution (default P75) — this is documented
as a conscious trade-off, since fixed absolute thresholds would fire on
different functions in a 100-function repo versus a 100k-function one. The
important point is that this relativity is confined to labels/explanations
and does not leak into LRS or the risk bands, which use fixed absolute
cutoffs.

**Config validation rejects degenerate states.** `HotspotsConfig` uses
`deny_unknown_fields` so typos fail loudly instead of being silently
ignored, and `validate()` rejects things like all-zero LRS weights or
unordered thresholds that would collapse or corrupt scoring.

**Schema versioning catches stale-data misinterpretation.**
`SNAPSHOT_SCHEMA_VERSION` and `DELTA_SCHEMA_VERSION` are checked on load,
rather than silently scoring with mismatched fields.

**Randomness is seeded everywhere it appears.** The Isolation Forest anomaly
scorer used by `--cold-start`'s Anomaly route (`isolation_forest.rs`) takes an
explicit `seed: u64`, with the cold-start path using a fixed seed
(`COLD_START_SEED = 42`). Given the same input rows, forest structure and
scores are reproducible run-to-run.

**Delta/trend computation is order-independent by construction.** Functions
are matched by a stable `function_id` rather than file/line position, so
pure code moves don't register as delete+add. IDs and deltas are explicitly
sorted before serialization so JSON output order doesn't depend on
`HashMap` iteration order, and a rename-hint heuristic prevents pure renames
from being misread as "new Critical function" by policies like
`critical-introduction`.

**CI-facing gates are deterministic and auditable.** `policy.rs` evaluation
is pure and IO-free, with results sorted for stable diffs. Downgrading a
policy's severity below Block requires a mandatory `_reason` string in
config, forcing an auditable trail rather than a silent gate-weakening.
Separately, `gate.rs` is a self-check on the *ranker's* predictive validity
(P@10 against recent fix-commits) that recommends falling back to an
alternate classifier when the model itself isn't performing — a check on
whether the tool's notion of risk still matches reality for a given repo.

**The tool tracks its own ranking volatility as a feature.**
`trends.rs::compute_hotspot_stability` classifies functions as
Stable/Emerging/Volatile based on how consistently they land in the top-K
ranking across a snapshot window — stability of the *output* is treated as
a first-class signal, not an afterthought.

**Past instability has been actively corrected.** The `burst` weight
(`scoring.rs`) was validated, found to be a monotonic non-decaying ratchet —
a historical activity spike would keep a function looking "Critical"
forever — and removed from the live composite score, with the field kept
as a documented no-op for output-schema compatibility. The trained-ranker
feature set (`trainer.rs`'s now-removed `hotspots train`) deliberately
excluded `touch_count`, `days_since_last_change`, `activity_risk`, and
`convention_bug_fix_rate`/`convention_bug_fix_count` for the same reason —
temporal leakage and monotonic ratcheting — before the whole trained-ranker
feature was retired as not beating file size on ranking quality.

### B. Where predictability is weaker than it looks

- **Both gaps below are resolved as of hotspots 2.0** — `analysis.formula_version`
  (separate from `analysis.tool_version`, bumped only when a default weight or
  threshold changes — see REFERENCE.md's "JSON Schema" section) now lets tooling
  tell a score delta caused by a tool upgrade apart from one caused by a real
  code change, and config files carry their own `schema_version` for future
  weight/threshold-semantics migrations. Kept here as a historical note of what
  this doc previously flagged as missing, not as a current gap.
- **Population-relative labels sit right next to an absolute score.**
  The `tier` label is *designed* to move when the rest of
  the repo changes — but users diffing output commit-to-commit may not
  realize that a tier flip doesn't mean the function's own risk
  changed, since it's presented alongside the (stable) LRS number.
- **Cold-start routing has no hysteresis.** The Gini-coefficient thresholds
  that decide between Formula-based and Anomaly-based ranking are hardcoded
  with no dead zone, so a repo sitting near the boundary could flip ranking
  strategy on a marginal commit.
- **The suppression gate can be noisy.** `gate.rs`'s P@10 verdict is
  computed over a rolling fix-commit window with no smoothing, so a
  CI-facing Pass/Suppressed recommendation could oscillate week to week for
  repos with sparse or bursty fix-commit history.
- **Rename-hint matching is a first-match heuristic**, not a stable
  tie-break — correct today, but fragile if candidate ordering ever changes
  incidentally as a side effect of an unrelated refactor.

### C. Possible next steps

1. Add a `formula_version` (or `scoring_version`) field to snapshot
   `AnalysisInfo`, bumped whenever default weights/thresholds change, so
   `hotspots diff`/`trends` can separate "the tool changed" from "the code
   changed."
2. Add a `schema_version` field to `HotspotsConfig` with the same
   deny-unknown-fields discipline already used for keys.
3. Add a configurable dead zone/hysteresis band around the cold-start
   Gini-routing thresholds, mirroring the watch/attention bands
   `policy.rs` already uses elsewhere for boundary flicker.
4. Document, and consider visually separating in output, which fields are
   population-relative (tier) versus absolute (LRS,
   risk band) — so CI consumers can choose to key gates only on the stable
   subset.
5. Smooth the suppression gate's verdict (e.g. require N consecutive
   Suppressed readings, or a rolling average) instead of a single-window
   snapshot judgment.
6. Extend the audit that removed `burst_score` to other cumulative,
   full-history features (e.g. `convention_bug_fix_count`) to check for the
   same one-way-ratchet risk.

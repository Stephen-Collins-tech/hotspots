# `@hotspots/mcp-server` — Claude Code Rules

Scoped to this package. The root `CLAUDE.md` still applies (branch/PR rules, public-repo
no-private-references check, commit message format) — this file adds what's specific to a
TypeScript package that shells out to a separately-released Rust binary.

## The core risk: CLI-contract drift

This package's correctness depends entirely on matching whatever `hotspots`'s current CLI
surface actually is — flags, subcommands, JSON field names, output taxonomy. That surface
changes across CLI releases (subcommands get absorbed into flags, flags get removed, shipped
features get retracted after evaluation, output field names change) independently of changes
to this package. **A stale assumption here doesn't fail loudly — it produces wrong JSON or a
silent no-op**, not a crash, unless you specifically test against the real current binary.

**Before trusting any `args = ['analyze', ...]`/`['coordinate', ...]`/`['diff', ...]`
construction, or any assumption about output shape (`triage.fire`, `architecture.file_risk`
field names, `schema_version`), check it against `docs/REFERENCE.md` and
`hotspots --help-agent` on current `main` — not against this package's own existing code,
comments, or tests, which may already be stale in exactly the way you're trying to avoid.**

When a flag/subcommand is gone, find out *why* before deciding how to fix it:
- **Renamed/absorbed** (e.g. `hotspots coordinate` → `analyze --files/--diff/--staged`): swap
  the call site, output shape is usually unchanged. Check `docs/REFERENCE.md`'s "Flag → new
  home" table and `CHANGELOG.md` for the absorbing PR.
- **Retracted** (shipped, evaluated, found not to work, removed — e.g. `--blend-churn`): there
  is no current equivalent to redirect to. Strip the feature from this package entirely —
  schema, description, logic, tests — rather than silently no-op-ing it while the tool's own
  description still advertises it as the default behavior. A tool whose description doesn't
  match its behavior is worse than one that errors.
- **Output taxonomy changed** (e.g. 4 complexity bands `fire`/`debt`/`watch`/`ok` → 2
  activity-tier bands `active`/`quiet`): this is a type-level change, not a string swap —
  trace every consumer of the old field names (`AnalyzeSummary`, `topFunctions()`, test
  fixtures) before considering it done.

## Testing against the real binary

```bash
cargo build --release -p hotspots-cli   # from the Rust workspace root
cd packages/mcp-server
HOTSPOTS_PATH="$(pwd)/../../target/release/hotspots" npm run build && npm test
```

Running `npm test` without `HOTSPOTS_PATH` set falls back to whatever `hotspots` happens to be
on `PATH` — which may be an old global install and will pass tests that would fail against the
binary this exact commit actually produces. **Always set `HOTSPOTS_PATH` to a binary built from
the same commit/branch you're testing** before trusting a green test run as evidence the
package works against current `main`.

`hasBinary` (`test/helpers.ts`) gates integration tests on a binary being resolvable at all; it
does not guarantee that binary is new enough or that the CLI surface it exposes still matches
this package's assumptions. A passing `hasBinary`-gated suite against a stale binary is not
evidence of compatibility with current `main`.

## Version floor, not a pin

`MIN_HOTSPOTS_VERSION` in `cli-client.ts` is a compatibility *floor* ("works with this version
and anything newer that hasn't broken the contract again"), not a pin to one exact CLI release.
Bump it specifically when a CLI release breaks something this package depends on — not on every
CLI release automatically. This package and the CLI binary are installed independently (one via
npm/clone, one via Homebrew/cargo/etc.), so there's no guarantee they ever share a release
cadence on a given machine.

This package's own `package.json` version is read at runtime in `server.ts` (not hardcoded) —
keep that pattern if you touch the MCP server's advertised `name`/`version`.

## Not published

`packages/mcp-server` is not covered by `.github/workflows/release.yml`'s npm-publish step
(that only covers the CLI's binary-wrapper packages). Install is clone-and-build-locally only,
per this package's own `README.md` — do not assume triggering a CLI release also publishes
this package, and do not add that assumption to docs without actually adding the publish step.

## Avoid redundant subprocess spawns across composed tool calls

`hotspots_review_brief` calls `analyze.handler()` then `coordinate.handler()` internally; each
independently resolves repo root and HEAD sha (`git rev-parse`) via `recordSample`. `record.ts`
memoizes both with a short TTL (2s) specifically to collapse this kind of redundant spawn within
one logical operation — not to cache across a long-running server's whole lifetime. If you add
another tool that composes existing handlers, check whether it's re-deriving the same cheap
subprocess result the composed calls already derived, before assuming the overhead is just
"the CLI is slow."

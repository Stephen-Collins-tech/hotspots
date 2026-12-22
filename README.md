<p align="center">
  <img src="assets/logo.svg" alt="Hotspots" width="96" height="96" />
</p>

# Hotspots

[![CI](https://github.com/Stephen-Collins-tech/hotspots/actions/workflows/ci.yml/badge.svg)](https://github.com/Stephen-Collins-tech/hotspots/actions/workflows/ci.yml)
[![Security](https://github.com/Stephen-Collins-tech/hotspots/actions/workflows/security.yml/badge.svg)](https://github.com/Stephen-Collins-tech/hotspots/actions/workflows/security.yml)
[![npm downloads](https://img.shields.io/npm/dm/@stephencollinstech/hotspots.svg)](https://www.npmjs.com/package/@stephencollinstech/hotspots)

**Website:** https://hotspots.dev &nbsp;|&nbsp; **Docs:** https://docs.hotspots.dev &nbsp;|&nbsp; **Crates.io:** [![crates.io](https://img.shields.io/crates/v/hotspots-cli.svg)](https://crates.io/crates/hotspots-cli)

**Install:** `brew install Stephen-Collins-tech/tap/hotspots` &nbsp;|&nbsp; `npm install -g @stephencollinstech/hotspots` &nbsp;|&nbsp; `pip install hotspots-cli` &nbsp;|&nbsp; `cargo install hotspots-cli`

> **v7 is coming and removes most commands.** It will only rank files. [See what changes, how to stay on v6, and tell me what you use](https://docs.hotspots.dev/v7).

**Decide where to look first in a large codebase.**

Your codebase has thousands of functions, and you can't review them all. Hotspots ranks code by how often it changes, how recently it changed, and how big it is, and reports each function's structural complexity so you can see what you're dealing with.

---

## Install

```bash
brew install Stephen-Collins-tech/tap/hotspots   # macOS
npm install -g @stephencollinstech/hotspots       # any platform
pip install hotspots-cli                          # any platform
cargo install hotspots-cli                        # Rust toolchain
curl -fsSL https://raw.githubusercontent.com/Stephen-Collins-tech/hotspots/main/install.sh | sh  # Linux
```

Windows: download the binary from [GitHub Releases](https://github.com/Stephen-Collins-tech/hotspots/releases/latest).

**New here?** Start with the [Quick Start guide](https://docs.hotspots.dev/quickstart).

Verify: `hotspots --version`

**GitHub Action:**
```yaml
- uses: Stephen-Collins-tech/hotspots/action@v1
  with:
    github-token: ${{ secrets.GITHUB_TOKEN }}
```

---

## Quick Start

```bash
# Find your hotspots
hotspots analyze src/

# Critical (LRS ≥ 9.0):
# processPlanUpgrade    src/api/billing.ts:142    LRS 12.4  CC 15  ND 4  FO 8  NS 3
#
# High (6.0 ≤ LRS < 9.0):
# validateSession       src/auth/session.ts:67    LRS 9.8   CC 11  ND 3  FO 7  NS 2
```

**Critical** = refactor now. **High** = refactor next time you touch it. **Moderate** = block increases. **Low** = leave it alone.

### Common commands

```bash
# Per-function explanations with refactoring advice
hotspots analyze . --format text --explain --top 10

# Block complexity regressions in CI
hotspots diff --auto-analyze --policy

# Compare any two git refs
hotspots diff main HEAD --top 10 --policy

# Interactive HTML report
hotspots analyze src/ --format html

# JSON for tooling/AI
hotspots analyze src/ --format json

# Driving this CLI from a coding agent? Start here
hotspots analyze --help-agent
```

---

## How It Works

Hotspots computes a **Local Risk Score (LRS)** per function from four structural metrics:

| Metric | What it measures |
|---|---|
| **CC** — Cyclomatic Complexity | Independent decision paths (if/loop/catch/&&/\|\|) |
| **ND** — Nesting Depth | Maximum depth of nested control structures |
| **FO** — Fan-Out | Distinct functions called |
| **NS** — Non-Structured Exits | Early returns, throws, breaks |

```
LRS = 1.0×R_cc + 0.8×R_nd + 0.6×R_fo + 0.7×R_ns
```

where each component is log-scaled and capped to prevent outliers from dominating ([full formula, caps, and weight rationale](docs/REFERENCE.md#lrs-formula)).

Every `analyze` run also combines LRS with the file's git history (churn, touch frequency, recency) into an absolute **Activity Risk Score**, and marks each function `active` (its file is touched more than the repo median, or changed in the last 30 days) or `quiet`:

```
Activity Risk = LRS/20.2 + churn + touch + recency      (each term scaled to 0–1)
```

Activity Risk is reported for each function; the default lists are ordered by [exposure score](docs/REFERENCE.md#hotspots-analyze-path) (touch count, recency and size). Activity Risk is not a measure of how good the code is. Editing a file raises it for every function in the file and it decays as the file goes quiet, so use the risk **band** (from LRS) to judge structure and the ranked list to decide where to look first. See [Activity Risk](docs/REFERENCE.md#activity-risk-score-snapshot-mode) and [Activity tier](docs/REFERENCE.md#activity-tier).

**Risk bands:** Low (< 3) · Moderate (3–6) · High (6–9) · Critical (≥ 9)

**What the evidence supports.** In our evaluation on open-source repositories, files ranked by change
frequency, recency and size were much more likely than chance to receive later fixes. Complexity added
little to that ranking once size was accounted for, so read LRS and its bands as a description of
structure, not a bug prediction. The LRS weights and the default CI regression threshold are design
choices, not validated optimums. See the
[hotspots-public-research findings index](https://github.com/Stephen-Collins-tech/hotspots-public-research/blob/main/docs/findings/README.md)
for published results, including negative ones.

---

## Supported Languages

TypeScript · JavaScript · Go · Python · Rust · Java · C/C headers · C++ · C# · PHP · Vue · Astro

All supported file extensions (`.ts`, `.tsx`, `.mts`, `.cts`, `.js`, `.jsx`, `.mjs`, `.cjs`, `.go`, `.py`, `.rs`, `.java`, `.c`, `.h`, `.cpp`, `.cc`, `.cxx`, `.hpp`, `.hxx`, `.hh`, `.cs`, `.php`, `.vue`, `.astro`) work out of the box.

---

## CI/CD Integration

### GitHub Action (zero config)

```yaml
name: Hotspots
on: [pull_request, push]
jobs:
  analyze:
    runs-on: ubuntu-latest
    permissions:
      contents: read
      pull-requests: write
    steps:
      - uses: actions/checkout@v4
        with:
          fetch-depth: 0
      - uses: Stephen-Collins-tech/hotspots-action@v1
        with:
          github-token: ${{ secrets.GITHUB_TOKEN }}
```

Posts PR comments, generates HTML reports, fails builds on policy violations.

### Manual CI

```bash
# Fail CI if new critical functions introduced or LRS increases ≥ 1.0
hotspots diff --auto-analyze --policy
```

Exit code 1 on blocking violations, 0 on warnings only.

---

## Key Features

**Policy engine** — blocks: new critical-risk functions and LRS regressions ≥ 1.0.

**Suppression comments** — exclude functions from CI failures while keeping them visible:
```typescript
// hotspots-ignore: legacy payment processor, rewrite scheduled Q2 2026
function legacyBillingLogic() { ... }
```

**Output formats** — `text` (terminal), `json` (machine), `html` (interactive), `sarif` (GitHub Code Scanning).

**Configuration** — `.hotspotsrc.json` in project root (auto-discovered):
```json
{
  "include": ["src/**/*.ts"],
  "exclude": ["**/*.test.ts"],
  "min_lrs": 0.0,
  "policy": { "critical_introduction": "block" }
}
```

---

## Documentation

- [docs/COMMANDS.md](docs/COMMANDS.md) — every command: why it exists, when to use it, how to read its output
- [docs/USAGE.md](docs/USAGE.md) — workflows, CI setup, output formats, policy engine, suppression, snapshot management
- [docs/REFERENCE.md](docs/REFERENCE.md) — complete CLI reference, all flags, config options, JSON schema, metrics formula
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — system design, analysis pipeline, invariants, design decisions
- [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md) — dev setup, adding languages, release process
- [hotspots-public-research](https://github.com/Stephen-Collins-tech/hotspots-public-research) — published evaluation results: what was tested, what shipped, and what was rejected

---

## Telemetry (opt-in)

Off by default. If you choose to enable it (set `HOTSPOTS_TELEMETRY=on`), hotspots sends one anonymous ping a day (version, OS, architecture, install channel, subcommand name, random install id) so I can see real usage and decide what to improve. No code, paths or results. Run `hotspots analyze --show-config` to see whether it's currently on, and unset `HOTSPOTS_TELEMETRY` (or set it to anything other than `on`) to turn it off. Details: [docs/TELEMETRY.md](docs/TELEMETRY.md).

---

## Why Hotspots?

**vs ESLint complexity rules** — ESLint checks one metric in isolation with no git context. Hotspots combines four metrics, git history, and call graph topology into a single prioritized list.

**vs SonarQube / CodeClimate** — Enterprise platforms requiring server infrastructure. Hotspots is a single binary, zero config, works offline, results in seconds.

**vs code reviews** — Reviews catch complexity subjectively and miss gradual drift. Hotspots enforces objective thresholds automatically on every commit.

---

## Contributing

- Bug reports: [GitHub Issues](https://github.com/Stephen-Collins-tech/hotspots/issues)
- Feature requests: [GitHub Issues](https://github.com/Stephen-Collins-tech/hotspots/issues/new) (describe the use case)
- PRs: see [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md)

---

## License

MIT — see [LICENSE-MIT](LICENSE-MIT).

<p align="center">
  <img src="https://raw.githubusercontent.com/Stephen-Collins-tech/hotspots/main/assets/logo.svg" alt="Hotspots" width="96" height="96" />
</p>

# Hotspots

[![CI](https://github.com/Stephen-Collins-tech/hotspots/actions/workflows/ci.yml/badge.svg)](https://github.com/Stephen-Collins-tech/hotspots/actions/workflows/ci.yml)
[![Security](https://github.com/Stephen-Collins-tech/hotspots/actions/workflows/security.yml/badge.svg)](https://github.com/Stephen-Collins-tech/hotspots/actions/workflows/security.yml)
[![npm downloads](https://img.shields.io/npm/dm/@stephencollinstech/hotspots.svg?label=npm%20downloads)](https://www.npmjs.com/package/@stephencollinstech/hotspots)
[![PyPI downloads](https://img.shields.io/pypi/dm/hotspots-cli.svg?label=PyPI%20downloads)](https://pypi.org/project/hotspots-cli/)
[![crates.io](https://img.shields.io/crates/v/hotspots-cli.svg)](https://crates.io/crates/hotspots-cli)

**Shows which files in a git repository to look at first.**

```console
$ hotspots
SCORE  COMMITS/YR  LAST CHANGE    LINES  FILE
 2.69          14       3d ago     1840  src/server/session.ts
 2.63          22       today       610  src/api/billing.ts
```

Commit count finds the busy files, and line count finds the big ones. Hotspots combines both with how
recently each file changed into one ranked list. There is nothing to configure, and nothing leaves your
machine.

## Install

```bash
brew install Stephen-Collins-tech/tap/hotspots   # macOS, Linux
npm install -g @stephencollinstech/hotspots      # macOS (Apple silicon), Linux and Windows (x64)
pip install hotspots-cli
cargo install hotspots-cli
```

Or download a binary from [GitHub Releases](https://github.com/Stephen-Collins-tech/hotspots/releases/latest).
You also need `git`.

### Updating

Hotspots never checks for updates itself. Compare `hotspots --version` with the
[latest release](https://github.com/Stephen-Collins-tech/hotspots/releases/latest), then update the way
you installed it:

```bash
brew upgrade Stephen-Collins-tech/tap/hotspots
npm install -g @stephencollinstech/hotspots@latest
pip install --upgrade hotspots-cli
cargo install hotspots-cli
```

If you used the install script, run it again:

```bash
curl -fsSL https://raw.githubusercontent.com/Stephen-Collins-tech/hotspots/main/install.sh | sh
```

## Usage

```
hotspots [PATH] [--top N] [--json] [--exclude GLOB]
```

| Option | Meaning |
|---|---|
| `PATH` | A repository, or a directory inside one to rank on its own. Default: the current directory |
| `-n`, `--top N` | Number of files to show. Default 10; 0 shows all |
| `--json` | Print `{commit, files: [{path, score, commits_last_year, days_since_last_change, lines}]}`. `days_since_last_change` is null after three years |
| `--exclude GLOB` | Leave out matching paths, relative to the repository root. Repeatable: `--exclude 'build/**' --exclude '**/*.test.ts'` |

It exits with 0 on success, 1 on an error and 2 on bad arguments.

**What it reads.** Source files committed at `HEAD`, recognized by extension. Uncommitted changes are
ignored, and ages are measured from the `HEAD` commit. Merge commits aren't counted, and history isn't
followed across renames. Shallow clones have incomplete history, so use a full clone (`fetch-depth: 0`
in GitHub Actions).

**What it skips.** Common vendored and build directories, files whose header says they are generated,
and anything marked `linguist-generated` or `linguist-vendored` in `.gitattributes`. If committed build
output still shows up, mark it there or use `--exclude`.

## How the score works

```
score = commits / (commits + 3)  +  1 / (1 + days / 90)  +  lines / (lines + 200)
```

`commits` covers the last year and `days` is the time since the last change. Each part is between 0
and 1. The constants are fixed, so a file's score doesn't depend on the rest of the repository.

In our evaluation on open-source repositories, files at the top of this list were much more likely than
chance to receive later fixes. Structural complexity added little once size was counted, which is why
this version doesn't measure it. The score says where changes and fixes tend to land. It doesn't say
that a file is badly written, and we haven't tested whether using the list improves outcomes. More in
[hotspots-public-research](https://github.com/Stephen-Collins-tech/hotspots-public-research).

## Upgrading from v6

v7 does one thing. It removes `analyze` and `diff`, function-level and complexity analysis, the CI
policy gate, ownership reports, HTML and SARIF output, configuration files, snapshots, telemetry, the
GitHub Action and the MCP server.

- `hotspots analyze . --rank exposure` is now `hotspots`. Line counts are now whole files rather than
  function bodies, so scores differ slightly. The JSON format is new.
- If you need the removed features, stay on v6: `npm install -g @stephencollinstech/hotspots@6`,
  `pip install 'hotspots-cli<7'` or `cargo install hotspots-cli --version '^6'`. It gets no new features.
- The install script and the GitHub Action use the latest version by default. To stay on v6, set
  `HOTSPOTS_VERSION=v6.1.0` for the script or the `version: 6.1.0` input for the Action. Homebrew always
  installs the latest version.
- You can delete `.hotspots/` directories, `.hotspotsrc.json` and `hotspots-ignore` comments.
- If you miss something, [open an issue](https://github.com/Stephen-Collins-tech/hotspots/issues/new).

## License

[MIT](https://github.com/Stephen-Collins-tech/hotspots/blob/main/LICENSE-MIT)

# Contributing

Hotspots is one small Rust crate, `hotspots-cli`, that shells out to `git`:

- `src/git.rs` reads files and history from `HEAD`
- `src/rank.rs` picks source files and scores them
- `src/main.rs` is the command line
- `tests/cli.rs` runs the binary against temporary repositories

It is deliberately minimal. Please open an issue before adding an option or an output format.

```bash
make setup      # activate git hooks, once per clone
make lint test
cargo run -- path/to/repo
```

Branch from `main` as `<type>/<short-description>` and use `<type>: <description>` commit subjects. They
generate the changelog, so don't edit `CHANGELOG.md`.

## Changing the ranking

The score and file filters were evaluated together. A change to either needs a new comparison on real
repositories, not only passing tests, and it changes output for every user.

## Releases

Never bump versions by hand. Once `main` is green, run the release workflow:

```bash
gh workflow run release.yml -f level=patch|minor|major -f dry_run=false
```

It tags the release and publishes to GitHub, npm, PyPI, crates.io and Homebrew. Removing or renaming an
option or JSON field is a breaking change, and so needs a major version.

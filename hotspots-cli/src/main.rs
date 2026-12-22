//! `hotspots`: which files should I look at first?

mod git;
mod rank;

use anyhow::{bail, Context, Result};
use clap::Parser;
use globset::{Glob, GlobSet, GlobSetBuilder};
use std::fmt::Write as _;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Show which files in a git repository to look at first.
///
/// Files are ranked by how often they changed in the last year, how recently
/// they changed and how many lines they have. Only committed files are read.
#[derive(Parser)]
#[command(name = "hotspots", version)]
struct Args {
    /// Repository, or a directory inside one, to rank
    #[arg(default_value = ".")]
    path: PathBuf,

    /// Number of files to show (0 for all)
    #[arg(short = 'n', long, default_value_t = 10)]
    top: usize,

    /// Print JSON
    #[arg(long)]
    json: bool,

    /// Leave out files matching this glob, e.g. 'build/**' (repeatable)
    #[arg(long, value_name = "GLOB")]
    exclude: Vec<String>,
}

fn main() -> ExitCode {
    if let Some(command) = removed_command() {
        eprintln!(
            "error: `hotspots {command}` was removed in v7. Run `hotspots [PATH]` to rank files,\n\
             or stay on v6 for function-level analysis: \
             https://github.com/Stephen-Collins-tech/hotspots#upgrading-from-v6"
        );
        return ExitCode::from(2);
    }
    match run(&Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// A v6 subcommand used as the first argument, unless a directory has that name.
fn removed_command() -> Option<String> {
    std::env::args()
        .nth(1)
        .filter(|a| matches!(a.as_str(), "analyze" | "diff") && !Path::new(a).exists())
}

fn run(args: &Args) -> Result<()> {
    if !args.path.is_dir() {
        bail!("not a directory: {}", args.path.display());
    }
    let (repo, prefix) = git::Repo::open(&args.path)?;
    if repo.is_shallow()? {
        eprintln!(
            "warning: this is a shallow clone, so change history is incomplete; \
             run `git fetch --unshallow` for a reliable ranking"
        );
    }
    let mut ranking = rank::rank(&repo, &prefix, &globs(&args.exclude)?)?;
    if args.top > 0 {
        ranking.files.truncate(args.top);
    }
    let out = if args.json {
        serde_json::to_string_pretty(&ranking)? + "\n"
    } else {
        table(&ranking.files)
    };
    match std::io::stdout().write_all(out.as_bytes()) {
        // The reader (e.g. `head`) has seen enough.
        Err(e) if e.kind() == ErrorKind::BrokenPipe => Ok(()),
        result => Ok(result?),
    }
}

fn globs(patterns: &[String]) -> Result<GlobSet> {
    let mut set = GlobSetBuilder::new();
    for p in patterns {
        set.add(Glob::new(p).with_context(|| format!("bad --exclude pattern '{p}'"))?);
    }
    Ok(set.build()?)
}

fn table(files: &[rank::RankedFile]) -> String {
    if files.is_empty() {
        return "No source files found.\n".into();
    }
    let mut out = String::from("SCORE  COMMITS/YR  LAST CHANGE    LINES  FILE\n");
    for f in files {
        let age = match f.days_since_last_change {
            None => "over 3y ago".into(),
            Some(0) => "today".into(),
            Some(d) => format!("{d}d ago"),
        };
        let (score, commits, lines) = (f.score, f.commits_last_year, f.lines);
        let _ = writeln!(
            out,
            "{score:>5.2}  {commits:>10}  {age:>11}  {lines:>7}  {}",
            f.path
        );
    }
    out
}

//! `hotspots coordinate` — ownership risk for a caller-specified file set,
//! before work starts.
//!
//! v1 minimal baseline:
//! given an explicit `--files` list, reports per-file ownership signals.
//! Deliberately does not depend on any snapshot or AST/CFG analysis — this
//! command only needs git log.
//!
//! `knowledge_mode`:
//! `FileOwnership.knowledge_mode` fires `"concentrated"` for narrow-ownership
//! files, derived purely from already-shipped `author_entropy`/`author_count`.
//!
//! `--diff`/`--staged`:
//! alternate ways to derive the file set instead of `--files` — a unified
//! diff on stdin, or the current git staging area.
//!
//! hotspots 2.0: the coupling-triggered
//! `recommendation` field was removed (no validated finding supports its sole
//! trigger), and the output is now the `coordinate` section
//! of the unified master-schema envelope instead of a standalone
//! `schema_version: 1` struct.
//!
//! hotspots 2.0, "only fields proven to work": `within_set`/`hidden_dependencies`
//! (raw co-change coupling facts, with no recommendation derived from them)
//! were removed entirely once this stricter bar was adopted — they shipped on
//! *negative* evidence: in our evaluation `coupling_ratio >= 0.7` pairs collided
//! *less* than churn-matched baselines, and coupling added nothing
//! once ownership is controlled for. `ownership`/`knowledge_mode` stays — that
//! one has real positive backing.

use anyhow::{bail, Context, Result};
use hotspots_core::history_signals::compute_history_signals_for_repo;
use hotspots_core::snapshot::SNAPSHOT_SCHEMA_VERSION;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

/// `knowledge_mode` fires "concentrated" when a file's ownership is this
/// narrow. Values from `coordinate-knowledge-mode.md` — 100%
/// cross-check match on every repo tested, not re-derived here.
const CONCENTRATED_MAX_AUTHOR_COUNT: u32 = 3;
const CONCENTRATED_MAX_NORMALIZED_ENTROPY: f64 = 0.5;
/// `ownership_risk_band` boundaries: pooled terciles of normalized author entropy,
/// pre-registered and checked leave-one-repo-out. Below the first is "low", from the
/// second up is "high". Higher entropy means more diffuse ownership and a higher rate of
/// cross-author collisions.
const OWNERSHIP_RISK_LOW_MAX: f64 = 0.754;
const OWNERSHIP_RISK_HIGH_MIN: f64 = 0.907;

pub(crate) struct CoordinateArgs {
    pub files: Option<String>,
    /// Pre-read stdin contents from `--diff`; `None` if `--diff` wasn't passed.
    /// Read by `main.rs`, not here — keeps this module free of stdin I/O.
    pub diff: Option<String>,
    pub staged: bool,
    pub path: PathBuf,
}

#[derive(Debug, Serialize)]
struct FileOwnership {
    file: String,
    author_count: u32,
    author_entropy: f64,
    newcomer_rate: Option<f64>,
    knowledge_mode: Option<&'static str>,
    /// Normalized author entropy in [0, 1]; higher means more diffuse ownership.
    /// `None` when the file has one author or none.
    ownership_risk: Option<f64>,
    ownership_risk_band: Option<&'static str>,
}

#[derive(Debug, Serialize)]
struct CoordinateSection {
    input_files: Vec<String>,
    ownership: Vec<FileOwnership>,
}

#[derive(Debug, Serialize)]
struct CoordinateEnvelope {
    schema_version: u32,
    coordinate: CoordinateSection,
}

/// `knowledge_mode` classifier — fires "concentrated" only. "diffuse"
/// is deliberately unimplemented: it proved unreliable and repo-dependent
/// (5.9%-80% cross-check match), blocked on an author-identity-canonicalization
/// gap this brief does not attempt to fix.
fn classify_knowledge_mode(author_count: u32, author_entropy: f64) -> Option<&'static str> {
    let normalized_entropy = compute_ownership_risk(author_count, author_entropy)?;
    if author_count <= CONCENTRATED_MAX_AUTHOR_COUNT
        && normalized_entropy < CONCENTRATED_MAX_NORMALIZED_ENTROPY
    {
        Some("concentrated")
    } else {
        None
    }
}

/// Author entropy normalized by its maximum for the file's author count, so values are
/// comparable across files. `None` when there is no ownership signal (one author or none).
fn compute_ownership_risk(author_count: u32, author_entropy: f64) -> Option<f64> {
    if author_count <= 1 {
        return None;
    }
    Some(author_entropy / (author_count as f64).log2())
}

fn classify_ownership_risk_band(risk: Option<f64>) -> Option<&'static str> {
    let risk = risk?;
    Some(if risk < OWNERSHIP_RISK_LOW_MAX {
        "low"
    } else if risk < OWNERSHIP_RISK_HIGH_MIN {
        "medium"
    } else {
        "high"
    })
}

/// Extracts modified file paths from a unified diff via two rules: `+++ b/`
/// (additions, modifications, content-changing renames — new path only) and
/// `rename to` (pure renames with no content change, which emit no `+++`
/// line at all). Deduplicated, first-occurrence order preserved. Binary
/// files and deletions are intentionally excluded — verified against real
/// diffs in `coordinate-diff-input-pr-preflight.md`.
fn extract_files_from_diff(diff_text: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut files = Vec::new();
    for line in diff_text.lines() {
        let path = if let Some(rest) = line.strip_prefix("+++ b/") {
            Some(rest)
        } else {
            line.strip_prefix("rename to ")
        };
        if let Some(path) = path {
            if !path.is_empty() && seen.insert(path.to_string()) {
                files.push(path.to_string());
            }
        }
    }
    files
}

/// `--staged`: `git diff --cached --name-only` already lists a pure rename's
/// new path natively — no regex parsing needed on this path (verified
/// directly, separate simpler code path from `--diff`'s text parsing).
fn staged_files(repo_root: &Path) -> Result<Vec<String>> {
    let output = Command::new("git")
        .arg("diff")
        .arg("--cached")
        .arg("--name-only")
        .current_dir(repo_root)
        .output()
        .context("run git diff --cached --name-only")?;
    if !output.status.success() {
        bail!(
            "git diff --cached --name-only failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect())
}

/// Normalizes a `--files` path to the repo-root-relative, `./`-free form git
/// itself emits (and that `compute_history_signals_for_repo` keys its map
/// by). Without this, a caller-supplied `./foo.rs` or an absolute path
/// silently misses the lookup and reports as a zero-history file instead of
/// erroring — see `resolve_input_files`'s doc comment for why only `--files`
/// needs this (`--diff`/`--staged` get paths from git already).
fn normalize_file_path(file: &str, repo_root: &Path) -> String {
    let path = Path::new(file);
    let relative = if path.is_absolute() {
        match path
            .canonicalize()
            .ok()
            .and_then(|canon| canon.strip_prefix(repo_root).ok().map(Path::to_path_buf))
        {
            Some(rel) => rel,
            None => return file.to_string(),
        }
    } else {
        path.to_path_buf()
    };
    relative
        .components()
        .filter(|c| !matches!(c, std::path::Component::CurDir))
        .collect::<PathBuf>()
        .to_string_lossy()
        .replace(std::path::MAIN_SEPARATOR, "/")
}

/// Resolves the input file set from whichever of `--files`/`--diff`/`--staged`
/// was provided, enforcing mutual exclusion. Pure dispatch logic split out
/// from `handle_coordinate` so it's unit-testable without a real repo or git
/// history — `staged_files` is the only branch that still needs `repo_root`
/// for its own `git` invocation.
fn resolve_input_files(args: &CoordinateArgs, repo_root: &Path) -> Result<Vec<String>> {
    let provided = [args.files.is_some(), args.diff.is_some(), args.staged]
        .iter()
        .filter(|&&p| p)
        .count();
    if provided > 1 {
        bail!("--files, --diff, and --staged are mutually exclusive");
    }

    if let Some(files) = &args.files {
        Ok(files
            .split(',')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| normalize_file_path(s, repo_root))
            .collect())
    } else if let Some(diff_text) = &args.diff {
        Ok(extract_files_from_diff(diff_text))
    } else if args.staged {
        staged_files(repo_root)
    } else {
        bail!("one of --files, --diff, or --staged is required");
    }
}

pub(crate) fn handle_coordinate(args: CoordinateArgs) -> Result<()> {
    let repo_root = args.path.canonicalize().context("resolve repo path")?;
    let input_files = resolve_input_files(&args, &repo_root)?;

    let ownership_signals = compute_history_signals_for_repo(&repo_root);

    let ownership: Vec<FileOwnership> = input_files
        .iter()
        .map(|file| {
            let signals = ownership_signals.get(file);
            let author_count = signals.map(|s| s.author_count).unwrap_or(0);
            let author_entropy = signals.map(|s| s.author_entropy).unwrap_or(0.0);
            let ownership_risk = compute_ownership_risk(author_count, author_entropy);
            FileOwnership {
                file: file.clone(),
                author_count,
                author_entropy,
                newcomer_rate: signals.and_then(|s| s.newcomer_rate),
                knowledge_mode: classify_knowledge_mode(author_count, author_entropy),
                ownership_risk,
                ownership_risk_band: classify_ownership_risk_band(ownership_risk),
            }
        })
        .collect();

    let output = CoordinateEnvelope {
        schema_version: SNAPSHOT_SCHEMA_VERSION,
        coordinate: CoordinateSection {
            input_files,
            ownership,
        },
    };

    println!("{}", serde_json::to_string_pretty(&output)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // -- classify_knowledge_mode (coordinate-knowledge-mode.md) --

    #[test]
    fn knowledge_mode_fires_concentrated() {
        // 2 authors, entropy 1.0 (50/50 split) -> normalized_entropy = 1.0,
        // NOT concentrated (fails the < 0.5 bound) despite low author_count.
        assert_eq!(classify_knowledge_mode(2, 1.0), None);
        // 2 authors, entropy near 0 (one author dominates almost entirely).
        assert_eq!(classify_knowledge_mode(2, 0.1), Some("concentrated"));
        // 3 authors at the author_count boundary, low entropy.
        assert_eq!(classify_knowledge_mode(3, 0.2), Some("concentrated"));
    }

    #[test]
    fn knowledge_mode_does_not_fire_above_author_count_bound() {
        // 5 authors, even with low raw entropy, exceeds CONCENTRATED_MAX_AUTHOR_COUNT.
        assert_eq!(classify_knowledge_mode(5, 0.2), None);
    }

    #[test]
    fn ownership_risk_none_exactly_when_knowledge_mode_has_no_signal() {
        for (n, e) in [(0, 0.0), (1, 0.0)] {
            assert_eq!(compute_ownership_risk(n, e), None);
            assert_eq!(
                classify_ownership_risk_band(compute_ownership_risk(n, e)),
                None
            );
        }
        assert!(compute_ownership_risk(2, 0.1).unwrap() < CONCENTRATED_MAX_NORMALIZED_ENTROPY);
        assert!(compute_ownership_risk(3, 0.2).unwrap() < CONCENTRATED_MAX_NORMALIZED_ENTROPY);
    }

    #[test]
    fn ownership_risk_band_boundaries() {
        let band = |r| classify_ownership_risk_band(Some(r));
        assert_eq!(band(0.0), Some("low"));
        assert_eq!(band(OWNERSHIP_RISK_LOW_MAX - 0.001), Some("low"));
        assert_eq!(band(OWNERSHIP_RISK_LOW_MAX), Some("medium"));
        assert_eq!(band(OWNERSHIP_RISK_HIGH_MIN - 0.001), Some("medium"));
        assert_eq!(band(OWNERSHIP_RISK_HIGH_MIN), Some("high"));
        assert_eq!(band(1.0), Some("high"));
    }

    #[test]
    fn knowledge_mode_degenerate_single_author() {
        // author_count <= 1 must not panic on log2(1) == 0.0 division.
        assert_eq!(classify_knowledge_mode(1, 0.0), None);
        assert_eq!(classify_knowledge_mode(0, 0.0), None);
    }

    // -- extract_files_from_diff (coordinate-diff-mode.md) --

    #[test]
    fn extract_files_addition_or_modification() {
        let diff = "diff --git a/foo.rs b/foo.rs\n\
                     index 111..222 100644\n\
                     --- a/foo.rs\n\
                     +++ b/foo.rs\n\
                     @@ -1 +1 @@\n\
                     -old\n\
                     +new\n";
        assert_eq!(extract_files_from_diff(diff), vec!["foo.rs"]);
    }

    #[test]
    fn extract_files_excludes_deletion() {
        let diff = "diff --git a/gone.rs b/gone.rs\n\
                     deleted file mode 100644\n\
                     index 111..000\n\
                     --- a/gone.rs\n\
                     +++ /dev/null\n\
                     @@ -1 +0,0 @@\n\
                     -bye\n";
        assert!(extract_files_from_diff(diff).is_empty());
    }

    #[test]
    fn extract_files_content_changing_rename_uses_new_path_only() {
        let diff = "diff --git a/old_path.rs b/new_path.rs\n\
                     similarity index 90%\n\
                     rename from old_path.rs\n\
                     rename to new_path.rs\n\
                     index 111..222 100644\n\
                     --- a/old_path.rs\n\
                     +++ b/new_path.rs\n\
                     @@ -1 +1 @@\n\
                     -old\n\
                     +new\n";
        assert_eq!(extract_files_from_diff(diff), vec!["new_path.rs"]);
    }

    #[test]
    fn extract_files_pure_rename_has_no_plus_plus_plus_line() {
        // 100% similarity: git emits only rename from/to, no +++/--- at all.
        let diff = "diff --git a/old.rs b/new.rs\n\
                     similarity index 100%\n\
                     rename from old.rs\n\
                     rename to new.rs\n";
        assert_eq!(extract_files_from_diff(diff), vec!["new.rs"]);
    }

    #[test]
    fn extract_files_binary_addition_excluded() {
        let diff = "diff --git a/img.png b/img.png\n\
                     new file mode 100644\n\
                     index 000..111\n\
                     Binary files /dev/null and b/img.png differ\n";
        assert!(extract_files_from_diff(diff).is_empty());
    }

    #[test]
    fn extract_files_deduplicates_preserving_first_occurrence() {
        let diff = "+++ b/a.rs\n+++ b/a.rs\n+++ b/b.rs\n";
        assert_eq!(extract_files_from_diff(diff), vec!["a.rs", "b.rs"]);
    }

    #[test]
    fn extract_files_ignores_malformed_empty_path_line() {
        // A "+++ b/" line with nothing after the prefix must not produce an
        // empty-string entry in the file list.
        let diff = "+++ b/\n+++ b/real.rs\n";
        assert_eq!(extract_files_from_diff(diff), vec!["real.rs"]);
    }

    // -- resolve_input_files (mutual exclusion / dispatch, previously only
    // covered by CLI-level smoke testing, not a Rust unit test) --

    fn args_with(files: Option<&str>, diff: Option<&str>, staged: bool) -> CoordinateArgs {
        CoordinateArgs {
            files: files.map(str::to_string),
            diff: diff.map(str::to_string),
            staged,
            path: PathBuf::from("."),
        }
    }

    #[test]
    fn resolve_input_files_from_files() {
        let args = args_with(Some("a.rs, b.rs ,,c.rs"), None, false);
        let files = resolve_input_files(&args, Path::new(".")).unwrap();
        assert_eq!(files, vec!["a.rs", "b.rs", "c.rs"]);
    }

    #[test]
    fn resolve_input_files_strips_leading_curdir() {
        let args = args_with(Some("./a.rs"), None, false);
        let files = resolve_input_files(&args, Path::new(".")).unwrap();
        assert_eq!(files, vec!["a.rs"]);
    }

    #[test]
    fn resolve_input_files_makes_absolute_path_repo_relative() {
        let tmp = tempfile::tempdir().unwrap();
        let repo_root = tmp.path().canonicalize().unwrap();
        std::fs::create_dir(repo_root.join("src")).unwrap();
        std::fs::write(repo_root.join("src").join("a.rs"), "").unwrap();
        let abs = repo_root.join("src").join("a.rs");

        let args = args_with(Some(abs.to_str().unwrap()), None, false);
        let files = resolve_input_files(&args, &repo_root).unwrap();
        assert_eq!(files, vec!["src/a.rs"]);
    }

    #[test]
    fn resolve_input_files_from_diff() {
        let args = args_with(None, Some("+++ b/x.rs\n"), false);
        let files = resolve_input_files(&args, Path::new(".")).unwrap();
        assert_eq!(files, vec!["x.rs"]);
    }

    #[test]
    fn resolve_input_files_rejects_more_than_one_source() {
        let args = args_with(Some("a.rs"), Some("+++ b/x.rs\n"), false);
        let err = resolve_input_files(&args, Path::new(".")).unwrap_err();
        assert!(err.to_string().contains("mutually exclusive"));
    }

    #[test]
    fn resolve_input_files_rejects_none_provided() {
        let args = args_with(None, None, false);
        let err = resolve_input_files(&args, Path::new(".")).unwrap_err();
        assert!(err.to_string().contains("required"));
    }

    // -- staged_files (coordinate-diff-mode.md, acceptance criterion 3 —
    // integration-style against a real git repo with a staged rename) --

    fn run_git(repo: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args(args)
            .current_dir(repo)
            .status()
            .expect("run git");
        assert!(status.success(), "git {args:?} failed");
    }

    #[test]
    fn staged_files_lists_pure_rename_new_path_natively() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path();
        run_git(repo, &["init", "-q"]);
        run_git(repo, &["config", "user.email", "test@example.com"]);
        run_git(repo, &["config", "user.name", "Test"]);
        std::fs::write(repo.join("old.rs"), "fn main() {}\n").unwrap();
        run_git(repo, &["add", "old.rs"]);
        run_git(repo, &["commit", "-q", "-m", "init"]);
        run_git(repo, &["mv", "old.rs", "new.rs"]);

        let files = staged_files(repo).unwrap();
        assert_eq!(files, vec!["new.rs".to_string()]);
    }
}

//! Git context extraction
//!
//! Extracts git metadata for the current commit deterministically.
//!
//! Global invariants enforced:
//! - Commit hash is the sole identity
//! - Branch names are metadata only
//! - Missing parents produce baselines, not errors
//!
//! Uses git CLI directly (no libgit2) for portability.

use anyhow::{Context, Result};
use regex::Regex;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

static JIRA_RE: OnceLock<Regex> = OnceLock::new();
static GITHUB_RE: OnceLock<Regex> = OnceLock::new();
static CONVENTIONAL_PREFIX_RE: OnceLock<Regex> = OnceLock::new();

fn jira_re() -> &'static Regex {
    JIRA_RE.get_or_init(|| Regex::new(r"([A-Z]+-\d+)").unwrap())
}

fn github_re() -> &'static Regex {
    GITHUB_RE.get_or_init(|| Regex::new(r"(?:fixes|closes|fixed|closed)?\s*#(\d+)").unwrap())
}

fn conventional_prefix_re() -> &'static Regex {
    CONVENTIONAL_PREFIX_RE.get_or_init(|| {
        Regex::new(
            r"(?i)^(feat|fix|chore|docs|style|refactor|perf|test|build|ci|revert)(\([^)]*\))?!?:\s",
        )
        .unwrap()
    })
}

/// Git context for the current commit
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitContext {
    pub head_sha: String,
    pub parent_shas: Vec<String>,
    pub timestamp: i64,
    pub branch: Option<String>,
    pub is_detached: bool,
    pub message: Option<String>,
    pub author: Option<String>,
    pub is_fix_commit: Option<bool>,
    pub is_revert_commit: Option<bool>,
    pub ticket_ids: Vec<String>,
}

/// Trailing-window size for `windowed_churn_at`, validated in our evaluation.
/// Not user-configurable (no other window has been tested).
pub const CHURN_WINDOW_DAYS: u64 = 180;

/// File churn metrics (lines added/deleted)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChurn {
    pub file: String,
    pub lines_added: usize,
    pub lines_deleted: usize,
}

/// Batched touch metrics for all files in a repository.
///
/// Computed by two git log calls instead of one per file, reducing subprocess
/// overhead from O(files) to O(1).
#[derive(Debug, Clone)]
pub struct BatchedTouchMetrics {
    /// Number of commits touching each file in the 30-day window, keyed by relative path.
    pub touch_count: std::collections::HashMap<String, usize>,
    /// Days since last change for each file, keyed by relative path.
    pub days_since_last_change: std::collections::HashMap<String, u32>,
}

/// Environment variables git uses to locate a repository, bypassing normal
/// cwd-based discovery entirely when set. If the calling process inherits
/// these (e.g. hotspots-core is invoked from within a git hook, where git
/// sets `GIT_DIR` for the hook subprocess), a bare `git` invocation silently
/// operates on whatever repo `GIT_DIR` points at instead of the caller's
/// intended cwd/path -- `current_dir()`/`-C` are ignored once `GIT_DIR` is
/// present. Every git invocation below clears these first so behavior is
/// determined solely by the explicit cwd/path this module was given.
const GIT_DISCOVERY_ENV_VARS: [&str; 3] = ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"];

/// Execute a git command and return the trimmed stdout
fn git(args: &[&str]) -> Result<String> {
    let mut cmd = Command::new("git");
    for var in GIT_DISCOVERY_ENV_VARS {
        cmd.env_remove(var);
    }
    let output = cmd.args(args).output().context("failed to invoke git")?;

    if !output.status.success() {
        anyhow::bail!(
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Execute a git command in a specific directory and return the trimmed stdout
fn git_at(repo_path: &Path, args: &[&str]) -> Result<String> {
    let mut cmd = Command::new("git");
    for var in GIT_DISCOVERY_ENV_VARS {
        cmd.env_remove(var);
    }
    let output = cmd
        .current_dir(repo_path)
        .args(args)
        .output()
        .context("failed to invoke git")?;

    if !output.status.success() {
        anyhow::bail!(
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Extract git context for the current commit
///
/// Returns context including HEAD SHA, parent SHAs, timestamp, and branch name.
/// Handles detached HEAD (branch = None) and shallow clones gracefully.
///
/// # Errors
///
/// Returns error if:
/// - Not in a git repository
/// - Git commands fail for reasons other than shallow history
///
/// # Shallow Clone Handling
///
/// If parent SHAs cannot be resolved (shallow clone), this function warns
/// and continues. Missing parents are treated as baseline = true.
pub fn extract_git_context() -> Result<GitContext> {
    // Check if we're in a git repository
    // Use `rev-parse --git-dir` which returns non-zero exit code if not in a repo
    if git(&["rev-parse", "--git-dir"]).is_err() {
        anyhow::bail!("not in a git repository");
    }

    let head_sha = git(&["rev-parse", "HEAD"]).context("failed to extract HEAD SHA")?;

    // Extract parent SHAs
    // Use `rev-list --parents -n 1 HEAD` which outputs: HEAD_SHA PARENT1 PARENT2 ...
    let parents_raw = git(&["rev-list", "--parents", "-n", "1", "HEAD"])
        .context("failed to extract parent SHAs")?;

    // Parse parent SHAs (first token is HEAD, rest are parents)
    let mut parts = parents_raw.split_whitespace();
    let _ = parts.next(); // Skip HEAD SHA (we already have it)
    let parent_shas = parts.map(|s| s.to_string()).collect::<Vec<_>>();

    // Warn if no parents (shouldn't happen for normal commits, but handle gracefully)
    if parent_shas.is_empty() && head_sha != "4b825dc642cb6eb9a060e54bf8d69288fbee4904" {
        // The SHA above is git's empty tree, which is expected to have no parents
        // For other commits with no parents, this is likely an initial commit
        // which is valid, so we don't warn here
    }

    // Extract commit timestamp (%ct = Unix timestamp)
    let timestamp = git(&["show", "-s", "--format=%ct", "HEAD"])
        .context("failed to extract commit timestamp")?
        .parse::<i64>()
        .context("failed to parse commit timestamp")?;

    // Extract branch name (best effort, None if detached)
    let branch = git(&["symbolic-ref", "--short", "HEAD"]).ok();

    // Extract commit message and author
    let message = git(&["log", "-1", "--format=%B", "HEAD"]).ok();
    let author = git(&["log", "-1", "--format=%an", "HEAD"]).ok();

    // Detect fix and revert commits
    let is_fix_commit = message.as_ref().map(|m| detect_fix_commit(m));
    let is_revert_commit = message.as_ref().map(|m| detect_revert_commit(m));

    // Extract ticket IDs
    let ticket_ids = message
        .as_ref()
        .map(|m| extract_ticket_ids(m, branch.as_deref()))
        .unwrap_or_default();

    Ok(GitContext {
        head_sha,
        parent_shas,
        timestamp,
        is_detached: branch.is_none(),
        branch,
        message,
        author,
        is_fix_commit,
        is_revert_commit,
        ticket_ids,
    })
}

/// Extract git context for a specific repository path
///
/// This variant accepts a repository path instead of using the current working directory.
/// Useful for tests and scenarios where you don't want to change the process-wide directory.
///
/// # Arguments
///
/// * `repo_path` - Path to the git repository root
///
/// # Errors
///
/// Returns error if:
/// - Not in a git repository at the specified path
/// - Git commands fail for reasons other than shallow history
pub fn extract_git_context_at(repo_path: &Path) -> Result<GitContext> {
    // Check if we're in a git repository
    if git_at(repo_path, &["rev-parse", "--git-dir"]).is_err() {
        anyhow::bail!("not in a git repository at {}", repo_path.display());
    }

    let head_sha =
        git_at(repo_path, &["rev-parse", "HEAD"]).context("failed to extract HEAD SHA")?;

    // Extract parent SHAs
    let parents_raw = git_at(repo_path, &["rev-list", "--parents", "-n", "1", "HEAD"])
        .context("failed to extract parent SHAs")?;

    // Parse parent SHAs (first token is HEAD, rest are parents)
    let mut parts = parents_raw.split_whitespace();
    let _ = parts.next(); // Skip HEAD SHA (we already have it)
    let parent_shas = parts.map(|s| s.to_string()).collect::<Vec<_>>();

    // Extract commit timestamp (%ct = Unix timestamp)
    let timestamp = git_at(repo_path, &["show", "-s", "--format=%ct", "HEAD"])
        .context("failed to extract commit timestamp")?
        .parse::<i64>()
        .context("failed to parse commit timestamp")?;

    // Extract branch name (best effort, None if detached)
    let branch = git_at(repo_path, &["symbolic-ref", "--short", "HEAD"]).ok();

    // Extract commit message and author
    let message = git_at(repo_path, &["log", "-1", "--format=%B", "HEAD"]).ok();
    let author = git_at(repo_path, &["log", "-1", "--format=%an", "HEAD"]).ok();

    // Detect fix and revert commits
    let is_fix_commit = message.as_ref().map(|m| detect_fix_commit(m));
    let is_revert_commit = message.as_ref().map(|m| detect_revert_commit(m));

    // Extract ticket IDs
    let ticket_ids = message
        .as_ref()
        .map(|m| extract_ticket_ids(m, branch.as_deref()))
        .unwrap_or_default();

    Ok(GitContext {
        head_sha,
        parent_shas,
        timestamp,
        is_detached: branch.is_none(),
        branch,
        message,
        author,
        is_fix_commit,
        is_revert_commit,
        ticket_ids,
    })
}

/// PR context information
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrContext {
    pub is_pr: bool,
    pub merge_base: Option<String>,
}

/// Detect if we're in a PR context via CI environment variables
///
/// Checks CI environment variables (GitHub: `GITHUB_EVENT_NAME`, `GITHUB_REF`).
/// Best-effort detection - returns `is_pr=false` if context is ambiguous.
/// Never hard-fails on ambiguous context.
pub fn detect_pr_context() -> PrContext {
    // Check GitHub Actions environment variables
    let github_event_name = std::env::var("GITHUB_EVENT_NAME").ok();
    let github_ref = std::env::var("GITHUB_REF").ok();

    // Check if this looks like a PR (pull_request event)
    let is_pr = match (&github_event_name, &github_ref) {
        (Some(event), Some(ref_name)) => {
            // GitHub PR events have event_name = "pull_request" and ref starts with "refs/pull/"
            event == "pull_request" || ref_name.starts_with("refs/pull/")
        }
        _ => false,
    };

    PrContext {
        is_pr,
        merge_base: None, // Will be computed later if needed
    }
}

/// Resolve merge-base between current HEAD and target branch
///
/// For PRs, this finds the common ancestor with the base branch.
/// Falls back to direct parent if merge-base cannot be resolved.
///
/// # Arguments
///
/// * `target_branch` - Target branch (e.g., "main", "master")
///
/// # Returns
///
/// Returns merge-base SHA, or None if merge-base fails (falls back to parent)
pub fn resolve_merge_base(target_branch: &str) -> Result<Option<String>> {
    // Try to get merge-base with target branch
    // git merge-base HEAD <target_branch>
    match git(&["merge-base", "HEAD", target_branch]) {
        Ok(sha) => Ok(Some(sha)),
        Err(_) => {
            // Merge-base failed - fall back to direct parent
            // This is acceptable (best-effort), so we just return None
            // The caller will use direct parent instead
            Ok(None)
        }
    }
}

/// Resolve merge-base with common target branches
///
/// Tries local and remote-tracking names (main, origin/main, master, …) so
/// this works both locally (where `main` is checked out) and in CI shallow
/// clones (where only `origin/main` exists as a remote-tracking ref).
pub fn resolve_merge_base_auto() -> Option<String> {
    let base_names = ["main", "master", "develop", "trunk"];

    for base in &base_names {
        if let Ok(Some(sha)) = resolve_merge_base(base) {
            return Some(sha);
        }
        // In CI (GitHub Actions), local branch refs don't exist; only
        // remote-tracking refs like origin/main are available.
        let remote = format!("origin/{base}");
        if let Ok(Some(sha)) = resolve_merge_base(&remote) {
            return Some(sha);
        }
    }

    None
}

/// Resolve a git ref (branch, tag, SHA, HEAD~N, etc.) to a full 40-character SHA.
///
/// Runs `git rev-parse <ref>` in the given repository root.
///
/// # Errors
///
/// Returns an error if the ref does not exist or git fails.
pub fn resolve_ref_to_sha(repo_root: &Path, git_ref: &str) -> Result<String> {
    git_at(repo_root, &["rev-parse", "--verify", git_ref])
        .with_context(|| format!("failed to resolve git ref '{git_ref}'"))
}

/// A temporary git worktree that is removed when dropped.
///
/// Created by [`create_worktree`]. The worktree directory is cleaned up via
/// `git worktree remove --force` on drop, so it is always removed even if the
/// caller returns an error mid-analysis.
pub struct TempWorktree {
    /// Absolute path to the worktree root.
    pub path: std::path::PathBuf,
    /// Repo root used to issue `git worktree remove`.
    repo_root: std::path::PathBuf,
}

impl Drop for TempWorktree {
    fn drop(&mut self) {
        // Nothing to clean up if the worktree is already gone (e.g. removed
        // by an external process) — warning here would be noise, not
        // actionable.
        if !self.path.exists() {
            return;
        }
        remove_worktree_with_retry(&self.repo_root, &self.path);
    }
}

/// Removes a worktree, retrying once after a short delay before warning — a
/// transient lock (another git process briefly holding
/// `.git/worktrees/<name>/locked`) is the common recoverable case for a
/// first-attempt failure.
fn remove_worktree_with_retry(repo_root: &Path, path: &std::path::Path) {
    let path_str = path.to_string_lossy();
    let args = ["worktree", "remove", "--force", path_str.as_ref()];
    if let Err(first_err) = git_at(repo_root, &args) {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if let Err(retry_err) = git_at(repo_root, &args) {
            eprintln!(
                "warning: failed to remove temporary worktree {} \
                 (first attempt: {first_err}; retry: {retry_err})",
                path.display()
            );
        }
    }
}

/// Create a temporary detached worktree at `sha` and return a drop guard.
///
/// The directory name includes the current process ID so concurrent hotspots
/// processes analyzing the same SHA use separate paths. Any stale directory
/// left by an interrupted previous run with the same PID is removed before
/// creating the new worktree. The worktree is automatically torn down when
/// the returned [`TempWorktree`] is dropped.
pub fn create_worktree(repo_root: &Path, sha: &str) -> Result<TempWorktree> {
    let dir = std::env::temp_dir().join(format!("hotspots-worktree-{sha}-{}", std::process::id()));

    // Speculatively unregister a stale git worktree entry first — a temp
    // cleaner may have removed the directory while the .git/worktrees
    // metadata entry remains, which would otherwise make `git worktree add`
    // fail below even though `dir.exists()` returns false. This almost
    // always has nothing to clean up (the common case is simply that no
    // prior worktree was ever registered at this PID+sha path), so failure
    // here is expected and silent; only a failure from the real `worktree
    // add` call below is actionable.
    let _ = git_at(
        repo_root,
        &["worktree", "remove", "--force", &dir.to_string_lossy()],
    );
    // Remove the directory itself if it is still present.
    if dir.exists() {
        std::fs::remove_dir_all(&dir).with_context(|| {
            format!(
                "failed to remove existing worktree directory {}; \
                 try removing it manually and re-run",
                dir.display()
            )
        })?;
    }

    git_at(
        repo_root,
        &["worktree", "add", "--detach", &dir.to_string_lossy(), sha],
    )
    .with_context(|| format!("failed to create worktree for {sha} at {}", dir.display()))?;
    Ok(TempWorktree {
        path: dir,
        repo_root: repo_root.to_path_buf(),
    })
}

/// Find the merge-base SHA and Unix timestamp between HEAD and main/master.
/// Returns None when already on main (merge-base == HEAD) or no divergence found.
pub fn find_merge_base(repo_root: &Path) -> Option<(String, i64)> {
    for branch in &["main", "master", "origin/HEAD"] {
        if let Ok(sha) = git_at(repo_root, &["merge-base", "HEAD", branch]) {
            let sha = sha.trim().to_string();
            if sha.is_empty() {
                continue;
            }
            if let Ok(head) = git_at(repo_root, &["rev-parse", "HEAD"]) {
                if head.trim() == sha {
                    return None; // already on main
                }
            }
            if let Ok(ts_str) = git_at(repo_root, &["log", "-1", "--format=%ct", &sha]) {
                if let Ok(ts) = ts_str.trim().parse::<i64>() {
                    return Some((sha, ts));
                }
            }
        }
    }
    None
}

/// Days since the last change to `file` at or before `before_sha`.
/// Returns None if the file has no history before that SHA.
pub fn days_since_last_change_at_sha(
    repo_root: &Path,
    file: &str,
    before_sha: &str,
    as_of_timestamp: i64,
) -> Option<u32> {
    git_at(
        repo_root,
        &["log", "-1", "--format=%ct", before_sha, "--", file],
    )
    .ok()
    .and_then(|out| out.trim().parse::<i64>().ok())
    .map(|ts| ((as_of_timestamp - ts).max(0) / 86400) as u32)
}

/// Extract commit churn (lines added/deleted per file)
///
/// Uses `git show --numstat <sha>` to get churn data for all files in the commit.
/// Binary files (shown as `-\t-\t<file>`) are skipped.
///
/// # Arguments
///
/// * `sha` - Commit SHA to analyze
///
/// # Returns
///
/// Returns vector of FileChurn entries, one per changed file.
/// Returns empty vector for:
/// - Initial commits (no parent)
/// - Merge commits (uses first parent only)
/// - Commits with no file changes
///
/// # Errors
///
/// Returns error if git command fails or output cannot be parsed
pub fn extract_commit_churn(sha: &str) -> Result<Vec<FileChurn>> {
    // Use git show --numstat to get lines added/deleted per file
    // Format: <added>\t<deleted>\t<file>
    // Binary files show: -\t-\t<file>
    let output = match git(&["show", "--numstat", "--format=", sha]) {
        Ok(out) => out,
        Err(_) => {
            // If git show fails (e.g., initial commit with no parent), return empty
            return Ok(Vec::new());
        }
    };

    let mut churns = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 3 {
            continue; // Invalid line, skip
        }

        let added_str = parts[0];
        let deleted_str = parts[1];
        let file = parts[2].to_string();

        // Skip binary files (shown as -)
        if added_str == "-" || deleted_str == "-" {
            continue;
        }

        // Parse numbers
        let lines_added = added_str
            .parse::<usize>()
            .with_context(|| format!("Failed to parse lines added: {}", added_str))?;
        let lines_deleted = deleted_str
            .parse::<usize>()
            .with_context(|| format!("Failed to parse lines deleted: {}", deleted_str))?;

        churns.push(FileChurn {
            file,
            lines_added,
            lines_deleted,
        });
    }

    Ok(churns)
}

/// Extract commit churn at a specific repository path
///
/// Like `extract_commit_churn`, but operates on a repository at a specific path.
///
/// # Arguments
///
/// * `repo_path` - Path to git repository
/// * `sha` - Commit SHA to analyze
///
/// # Returns
///
/// Returns vector of FileChurn entries for the commit
pub fn extract_commit_churn_at(repo_path: &Path, sha: &str) -> Result<Vec<FileChurn>> {
    let output = match git_at(repo_path, &["show", "--numstat", "--format=", sha]) {
        Ok(out) => out,
        Err(_) => {
            return Ok(Vec::new());
        }
    };

    let mut churns = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 3 {
            continue;
        }

        let added_str = parts[0];
        let deleted_str = parts[1];
        let file = parts[2].to_string();

        if added_str == "-" || deleted_str == "-" {
            continue;
        }

        let lines_added = added_str
            .parse::<usize>()
            .with_context(|| format!("Failed to parse lines added: {}", added_str))?;
        let lines_deleted = deleted_str
            .parse::<usize>()
            .with_context(|| format!("Failed to parse lines deleted: {}", deleted_str))?;

        churns.push(FileChurn {
            file,
            lines_added,
            lines_deleted,
        });
    }

    Ok(churns)
}

/// Parse `--numstat` output (one or more commits' worth, each formatted with `--format=%x02`
/// or `--format=` to suppress commit headers), summing `lines_added`/`lines_deleted` per file
/// across every line in the output. Unlike the single-commit parsers above, malformed lines
/// (including the `%x02` separator lines themselves, which never contain two tabs) are skipped
/// rather than treated as an error — a windowed walk over many commits should not fail outright
/// on one unparseable line.
fn sum_numstat_lines(output: &str) -> Vec<FileChurn> {
    let mut totals: std::collections::HashMap<String, (usize, usize)> =
        std::collections::HashMap::new();

    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 3 {
            continue;
        }

        let (added_str, deleted_str, file) = (parts[0], parts[1], parts[2].to_string());
        if added_str == "-" || deleted_str == "-" {
            continue;
        }

        let (Ok(added), Ok(deleted)) = (added_str.parse::<usize>(), deleted_str.parse::<usize>())
        else {
            continue;
        };

        let entry = totals.entry(file).or_insert((0, 0));
        entry.0 += added;
        entry.1 += deleted;
    }

    totals
        .into_iter()
        .map(|(file, (lines_added, lines_deleted))| FileChurn {
            file,
            lines_added,
            lines_deleted,
        })
        .collect()
}

/// Extract churn (lines added/deleted per file) summed over a trailing window ending at
/// `sha`, rather than `sha`'s own single-commit diff.
///
/// `extract_commit_churn_at` (above) reflects only the most recent commit's change —
/// a signal validated as near-inert for defect-risk purposes in our evaluation, because a
/// single commit's diff rarely captures a file's actual
/// maintenance churn. This resolves that by summing `git log --numstat` over the
/// `window_days` preceding `sha`.
///
/// # Arguments
///
/// * `repo_path` - Path to git repository
/// * `sha` - Commit SHA to end the window at
/// * `window_days` - Number of days before `sha`'s commit time to include
///
/// # Returns
///
/// Returns vector of `FileChurn` entries, one per file touched in the window, each the
/// sum of lines added/deleted across every commit in that window (not a single diff).
/// Returns empty vector if `sha`'s commit time cannot be resolved or the window is empty.
///
/// # Errors
///
/// Returns error if the initial commit-time lookup's git invocation fails outright
/// (not found in an expected format); a failed `git log` for the window itself degrades
/// to an empty result, matching `extract_commit_churn_at`'s own soft-failure convention.
pub fn windowed_churn_at(repo_path: &Path, sha: &str, window_days: u64) -> Result<Vec<FileChurn>> {
    let commit_ts: i64 = match git_at(repo_path, &["show", "-s", "--format=%at", sha]) {
        Ok(out) => out
            .trim()
            .parse()
            .with_context(|| format!("Failed to parse commit timestamp for {}", sha))?,
        Err(_) => return Ok(Vec::new()),
    };
    let since_ts = commit_ts - (window_days as i64 * 86400);

    let since_arg = format!("--since=@{}", since_ts);
    let until_arg = format!("--until=@{}", commit_ts);
    let output = match git_at(
        repo_path,
        &[
            "log",
            sha,
            &since_arg,
            &until_arg,
            "--numstat",
            "--format=%x02",
        ],
    ) {
        Ok(out) => out,
        Err(_) => return Ok(Vec::new()),
    };

    Ok(sum_numstat_lines(&output))
}

/// Per-file changed-line numbers from a unified diff, split by old-file (deleted/context-shifted
/// lines) and new-file (added lines) line numbers. Keyed by the file's path as it appears in the
/// diff header (`b/<path>` for the new side, used as the map key; `--- /dev/null` new-file adds
/// and `+++ /dev/null` deletes are handled via whichever side has a real path).
#[derive(Debug, Default)]
pub struct DiffLineSet {
    pub old_lines: std::collections::BTreeSet<u32>,
    pub new_lines: std::collections::BTreeSet<u32>,
}

/// Parse `git diff -U0 base..head`'s hunk headers (`@@ -oldStart[,oldCount] +newStart[,newCount] @@`)
/// into per-file changed-line sets, old and new file line numbers kept separate.
///
/// `-U0` (zero context lines) means every line in a hunk's old/new range is an actual
/// addition/deletion, not surrounding context — exactly the "changed lines" this needs, with no
/// extra filtering required.
pub fn diff_line_sets_at(
    repo_path: &Path,
    base_sha: &str,
    head_sha: &str,
) -> Result<std::collections::HashMap<String, DiffLineSet>> {
    let range = format!("{base_sha}..{head_sha}");
    let output = match git_at(repo_path, &["diff", "-U0", "--no-color", &range]) {
        Ok(out) => out,
        Err(_) => return Ok(std::collections::HashMap::new()),
    };

    let mut result: std::collections::HashMap<String, DiffLineSet> =
        std::collections::HashMap::new();
    let mut current_file: Option<String> = None;

    for line in output.lines() {
        if let Some(path) = line.strip_prefix("+++ b/") {
            current_file = Some(path.to_string());
        } else if let Some(path) = line.strip_prefix("+++ ") {
            // "+++ /dev/null" (pure deletion) — keep the old-side path from the preceding "--- a/..."
            if path == "/dev/null" {
                // current_file already set from "--- a/<path>" handling below; leave as-is
            }
        } else if let Some(path) = line.strip_prefix("--- a/") {
            // Only used when the file is later deleted entirely (no "+++ b/..." line follows);
            // "+++ b/..." above takes precedence when both are present (the common case).
            current_file.get_or_insert_with(|| path.to_string());
        } else if let Some(hunk) = line.strip_prefix("@@ ") {
            let Some(file) = current_file.clone() else {
                continue;
            };
            if let Some((old_range, new_range)) = parse_hunk_header(hunk) {
                let entry = result.entry(file).or_default();
                entry.old_lines.extend(old_range);
                entry.new_lines.extend(new_range);
            }
        } else if line.starts_with("diff --git ") {
            current_file = None; // reset between files; next --- / +++ lines set it again
        }
    }

    Ok(result)
}

/// Parses one hunk header's body (everything after `"@@ "`, e.g. `"-12,3 +12,5 @@ fn foo() {"`)
/// into (old_line_numbers, new_line_numbers). A missing count (`-12` with no `,count`) means 1.
/// A count of 0 (pure add/delete at that side) contributes no lines on that side.
fn parse_hunk_header(hunk: &str) -> Option<(Vec<u32>, Vec<u32>)> {
    let end = hunk.find(" @@")?;
    let ranges = &hunk[..end];
    let mut parts = ranges.split_whitespace();
    let old = parts.next()?.strip_prefix('-')?;
    let new = parts.next()?.strip_prefix('+')?;

    let parse_range = |s: &str| -> Option<Vec<u32>> {
        let mut it = s.splitn(2, ',');
        let start: u32 = it.next()?.parse().ok()?;
        let count: u32 = match it.next() {
            Some(c) => c.parse().ok()?,
            None => 1,
        };
        Some((start..start + count).collect())
    };

    Some((parse_range(old)?, parse_range(new)?))
}

/// `fn_changed_lines`: the number of diff-changed lines that
/// fall inside a function touched by this PR — restricted to functions, not the whole file
/// (tests/docs/config changes elsewhere in the same file don't count). The strongest
/// tested predictor of which PRs later need a defect fix in our evaluation: it beat every
/// LRS-weighted composite tried, including `pr_risk_score` itself (none of 20 tested variants
/// beat this size-matched baseline).
///
/// For each New/Modified function, counts new-file changed lines inside its `[line, line+loc-1]`
/// span (using the head snapshot's line numbers, since that's the version those lines exist in).
/// For each Deleted function, counts old-file changed lines inside its base-snapshot span. This
/// mirrors the evaluated method (restricted to functions overlapping a changed
/// hunk) using whichever side of the diff a function's lines actually exist on, avoiding
/// double-counting between the old/new line sets for the same function.
///
/// Function spans are estimated as `[line, line + loc - 1]`, the same approximation used in our
/// evaluation, where the CLI gives start line and `loc`, not end line — this can
/// overshoot on functions with trailing blank lines or undershoot on ones the parser measures
/// `loc` for differently than raw line count, but it's the same measure `hotspots analyze`
/// already reports, not a new approximation invented for this feature.
pub fn compute_fn_changed_lines(
    repo_root: &Path,
    deltas: &[crate::delta::FunctionDeltaEntry],
    head_snapshot: &crate::snapshot::Snapshot,
    base_snapshot: &crate::snapshot::Snapshot,
    diff_lines: &std::collections::HashMap<String, DiffLineSet>,
) -> usize {
    use crate::delta::FunctionStatus;
    use std::collections::HashMap;

    // FunctionSnapshot.file is absolute; diff_lines is keyed by the repo-relative path git
    // diff prints (`+++ b/<path>`). Same abs->rel conversion this crate already uses
    // elsewhere (e.g. snapshot.rs's touch-metrics file matching) — without it every lookup
    // below misses and this silently returns 0 (caught live via this feature's own dogfood
    // test on this repo: a 9-function, 400+ line PR reported fn_changed_lines=0).
    let rel = |abs: &str| -> String {
        Path::new(abs)
            .strip_prefix(repo_root)
            .map(|r| r.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| abs.to_string())
    };

    let head_by_id: HashMap<&str, &crate::snapshot::FunctionSnapshot> = head_snapshot
        .functions
        .iter()
        .map(|f| (f.function_id.as_str(), f))
        .collect();
    let base_by_id: HashMap<&str, &crate::snapshot::FunctionSnapshot> = base_snapshot
        .functions
        .iter()
        .map(|f| (f.function_id.as_str(), f))
        .collect();

    let mut total = 0usize;
    for entry in deltas {
        let (snapshot_func, side_lines) = match entry.status {
            FunctionStatus::New | FunctionStatus::Modified => {
                let func = head_by_id.get(entry.function_id.as_str());
                let lines = func
                    .and_then(|f| diff_lines.get(&rel(&f.file)))
                    .map(|d| &d.new_lines);
                (func, lines)
            }
            FunctionStatus::Deleted => {
                let func = base_by_id.get(entry.function_id.as_str());
                let lines = func
                    .and_then(|f| diff_lines.get(&rel(&f.file)))
                    .map(|d| &d.old_lines);
                (func, lines)
            }
            FunctionStatus::Unchanged => continue,
        };
        let (Some(func), Some(lines)) = (snapshot_func, side_lines) else {
            continue;
        };
        let start = func.line;
        let end = start + func.metrics.loc.saturating_sub(1);
        total += lines.range(start..=end).count();
    }
    total
}

/// The touch window, in days, for `batch_touch_metrics_at`'s `touch_count` /
/// `days_since_last_change` pair.
///
/// Widened from 30 to 365 based on a pre-registered
/// 13-repo cutoff-safe evaluation: substituting a 365-day window for the 30-day one raised
/// mean rho by +0.029 and mean P@10% by +0.015 with both bootstrap CI lower bounds
/// positive, monotonically across the whole tested grid with no peak — and a paired
/// size-confound check (partial correlation controlling for loc) found the gain is
/// not just "counting more commits." The `touch_count` field/struct names are kept
/// as-is for JSON/schema compatibility with existing consumers (dashboards, `--compare`,
/// external pipelines) even though they now measure a 365-day window. The added cost was
/// not separately measured (the git walk here is still one process call, just scanning a
/// wider `--since` range).
pub const TOUCH_WINDOW_DAYS: i64 = 365;

/// Days of history mined for file co-change pairs.
pub const CO_CHANGE_WINDOW_DAYS: u64 = 90;

/// Minimum number of co-changes before a file pair is reported.
pub const CO_CHANGE_MIN_COUNT: usize = 3;

/// Compute touch metrics for all files in a repository using two git log calls.
///
/// Replaces the previous O(files) approach (one subprocess per file) with two
/// batched calls, reducing overhead from ~7.5 ms × N to ~40 ms total.
///
/// # Algorithm
///
/// Call 1: `git log --format="COMMIT %ct" --name-only --since=X --until=Y`
///   → builds `touch_count` (a `TOUCH_WINDOW_DAYS`-wide window, see its doc
///   comment) and finds last-change timestamp for files in window.
///
/// Call 2 (fallback): for any file not seen in call 1, a single `git log -1 --format=%ct`
///   call per file (typically very few files; most active files appear in the window).
pub fn batch_touch_metrics_at(
    repo_root: &Path,
    as_of_timestamp: i64,
    window_days: u32,
) -> Result<BatchedTouchMetrics> {
    use std::collections::HashMap;

    let thirty_days_ago = as_of_timestamp - (window_days as i64 * 24 * 60 * 60);
    let since_arg = format!("--since={}", thirty_days_ago);
    let until_arg = format!("--until={}", as_of_timestamp);

    // Call 1: all commits in the 30-day window
    let window_output = git_at(
        repo_root,
        &[
            "log",
            "--format=COMMIT %ct",
            "--name-only",
            &since_arg,
            &until_arg,
        ],
    )
    .unwrap_or_default();

    let mut touch_count: HashMap<String, usize> = HashMap::new();
    let mut last_touch_ts: HashMap<String, i64> = HashMap::new();
    let mut current_ts: i64 = 0;

    for line in window_output.lines() {
        if let Some(ts_str) = line.strip_prefix("COMMIT ") {
            current_ts = ts_str.trim().parse().unwrap_or(0);
        } else if !line.trim().is_empty() {
            let file = line.trim().to_string();
            *touch_count.entry(file.clone()).or_insert(0) += 1;
            // First occurrence = most recent (git log is newest-first)
            last_touch_ts.entry(file).or_insert(current_ts);
        }
    }

    // Build days_since map from what we have so far
    let days_since: HashMap<String, u32> = last_touch_ts
        .iter()
        .map(|(file, &ts)| {
            let days = ((as_of_timestamp - ts).max(0) / (24 * 60 * 60)) as u32;
            (file.clone(), days)
        })
        .collect();

    Ok(BatchedTouchMetrics {
        touch_count,
        days_since_last_change: days_since,
    })
}

/// For files absent from the 30-day window, find the most recent commit timestamp
/// for each using a single unrestricted `git log --name-only` walk.
///
/// This replaces one full-history, path-limited `git log -- <500 paths>` per 500
/// files: each of those walked the entire history, so cost grew with history length
/// times stale files / 500 (minutes on large repos). One walk with no pathspec
/// resolves every file at once. It also sees commits that reached a file through a
/// merged side branch, which path-limited history simplification can prune, so a
/// value is never older than the old method's and is occasionally more recent.
pub fn batch_last_touch_for_files(
    repo_path: &Path,
    stale_files: &std::collections::HashSet<&str>,
    as_of_timestamp: i64,
) -> std::collections::HashMap<String, u32> {
    use std::collections::HashMap;
    if stale_files.is_empty() {
        return HashMap::new();
    }

    let until_arg = format!("--until={}", as_of_timestamp);
    let output = match git_at(
        repo_path,
        &["log", "--format=COMMIT %ct", "--name-only", &until_arg],
    ) {
        Ok(o) => o,
        Err(_) => return HashMap::new(),
    };

    let mut result: HashMap<String, u32> = HashMap::new();
    let mut current_ts: i64 = 0;
    for line in output.lines() {
        if let Some(ts_str) = line.strip_prefix("COMMIT ") {
            current_ts = ts_str.trim().parse().unwrap_or(0);
        } else if current_ts > 0 && !line.trim().is_empty() {
            let file = line.trim();
            if stale_files.contains(file) {
                // entry() only inserts on first (= most recent) occurrence
                result.entry(file.to_string()).or_insert_with(|| {
                    ((as_of_timestamp - current_ts).max(0) / (24 * 60 * 60)) as u32
                });
                if result.len() == stale_files.len() {
                    break;
                }
            }
        }
    }

    result
}

/// Per-function touch metrics using `git log -L start,end:file`.
///
/// Returns `(touch_count, days_since_last_change)` for the specific line range.
/// More accurate than file-level metrics but ~50× slower per function.
///
/// # Arguments
///
/// * `repo_path` - Path to git repository
/// * `file` - Relative path to file from repository root
/// * `start_line` - First line of function (1-based)
/// * `end_line` - Last line of function (1-based)
/// * `as_of_timestamp` - Unix timestamp to use as "now"
pub fn function_touch_metrics_at(
    repo_path: &Path,
    file: &str,
    start_line: u32,
    end_line: u32,
    as_of_timestamp: i64,
) -> Result<(usize, Option<u32>)> {
    let thirty_days_ago = as_of_timestamp - (30 * 24 * 60 * 60);
    let since_arg = format!("--since={}", thirty_days_ago);
    let until_arg = format!("--until={}", as_of_timestamp);
    let range_arg = format!("-L{},{}:{}", start_line, end_line, file);

    // Count touches in 30-day window; filter diff output by looking for "COMMIT <ts>" markers
    let window_output = git_at(
        repo_path,
        &[
            "log",
            &range_arg,
            "--format=COMMIT %ct",
            &since_arg,
            &until_arg,
        ],
    )
    .unwrap_or_default();

    let window_timestamps: Vec<i64> = window_output
        .lines()
        .filter_map(|l| l.strip_prefix("COMMIT "))
        .filter_map(|ts| ts.trim().parse::<i64>().ok())
        .collect();

    let touch_count = window_timestamps.len();

    let days_since = if let Some(&ts) = window_timestamps.first() {
        Some(((as_of_timestamp - ts).max(0) / (24 * 60 * 60)) as u32)
    } else {
        // Not in 30-day window: find most recent commit touching this range
        let recent_until = format!("--until={}", as_of_timestamp);
        let recent_output = git_at(
            repo_path,
            &[
                "log",
                &range_arg,
                "--format=COMMIT %ct",
                "-1",
                &recent_until,
            ],
        )
        .unwrap_or_default();

        recent_output
            .lines()
            .filter_map(|l| l.strip_prefix("COMMIT "))
            .filter_map(|ts| ts.trim().parse::<i64>().ok())
            .next()
            .map(|ts| ((as_of_timestamp - ts).max(0) / (24 * 60 * 60)) as u32)
    };

    Ok((touch_count, days_since))
}

/// Count how many commits touched a file in the last 30 days
///
/// Counts commits relative to a specific timestamp (typically the commit timestamp),
/// not wall clock time. This allows deterministic analysis of historical commits.
///
/// Returns count of commits in the 30 days before `as_of_timestamp`, or 0 if none.
pub fn count_file_touches_30d(file: &str, as_of_timestamp: i64) -> Result<usize> {
    // Calculate 30 days before the reference timestamp
    let thirty_days_ago = as_of_timestamp - (30 * 24 * 60 * 60);

    // Use git log with --since and --until to get commits in the window
    // Format: --since=<timestamp> --until=<timestamp>
    let since_arg = format!("--since={}", thirty_days_ago);
    let until_arg = format!("--until={}", as_of_timestamp);

    let output = match git(&["log", &since_arg, &until_arg, "--oneline", "--", file]) {
        Ok(out) => out,
        Err(_) => {
            // File doesn't exist or no commits in window
            return Ok(0);
        }
    };

    // Count non-empty lines
    let count = output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();
    Ok(count)
}

/// Count file touches at a specific repository path
pub fn count_file_touches_30d_at(
    repo_path: &Path,
    file: &str,
    as_of_timestamp: i64,
) -> Result<usize> {
    let thirty_days_ago = as_of_timestamp - (30 * 24 * 60 * 60);
    let since_arg = format!("--since={}", thirty_days_ago);
    let until_arg = format!("--until={}", as_of_timestamp);

    let output = match git_at(
        repo_path,
        &["log", &since_arg, &until_arg, "--oneline", "--", file],
    ) {
        Ok(out) => out,
        Err(_) => {
            return Ok(0);
        }
    };

    let count = output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();
    Ok(count)
}

/// Calculate days since last change to a file
///
/// Returns number of days between the file's last modification and the reference timestamp.
///
/// # Arguments
///
/// * `file` - Relative path to file from repository root
/// * `as_of_timestamp` - Unix timestamp to use as "now" (typically commit timestamp)
///
/// # Returns
///
/// Returns days since last change, or 0 if file was just modified.
/// Returns 0 if file doesn't exist or has no history.
pub fn days_since_last_change(file: &str, as_of_timestamp: i64) -> Result<u32> {
    // Get the timestamp of the most recent commit that modified this file
    // Use: git log -1 --format=%ct -- <file>
    let output = match git(&["log", "-1", "--format=%ct", "--", file]) {
        Ok(out) => out,
        Err(_) => {
            // File doesn't exist or has no history
            return Ok(0);
        }
    };

    let last_change_timestamp = output
        .trim()
        .parse::<i64>()
        .context("failed to parse last change timestamp")?;

    // Calculate days difference
    let seconds_diff = as_of_timestamp - last_change_timestamp;
    let days = (seconds_diff / (24 * 60 * 60)).max(0) as u32;

    Ok(days)
}

/// Calculate days since last change at a specific repository path
pub fn days_since_last_change_at(
    repo_path: &Path,
    file: &str,
    as_of_timestamp: i64,
) -> Result<u32> {
    let output = match git_at(repo_path, &["log", "-1", "--format=%ct", "--", file]) {
        Ok(out) => out,
        Err(_) => {
            return Ok(0);
        }
    };

    let last_change_timestamp = output
        .trim()
        .parse::<i64>()
        .context("failed to parse last change timestamp")?;

    let seconds_diff = as_of_timestamp - last_change_timestamp;
    let days = (seconds_diff / (24 * 60 * 60)).max(0) as u32;

    Ok(days)
}

/// Detect if a commit message indicates a fix/bug fix
///
/// Looks for common keywords: "fix", "bug", "hotfix", "bugfix", etc.
pub fn detect_fix_commit(message: &str) -> bool {
    let lower = message.to_lowercase();
    lower.contains("fix")
        || lower.contains("bug")
        || lower.contains("hotfix")
        || lower.contains("bugfix")
}

/// Detect if a commit is a revert
///
/// Looks for "revert" keyword in the message
pub fn detect_revert_commit(message: &str) -> bool {
    let lower = message.to_lowercase();
    lower.contains("revert")
}

/// Extract ticket IDs from commit message and branch name
///
/// Supports formats:
/// - JIRA-1234
/// - ABC-123
/// - #123
/// - fixes #123
/// - closes #123
pub fn extract_ticket_ids(message: &str, branch: Option<&str>) -> Vec<String> {
    let mut tickets = Vec::new();

    // Pattern for JIRA-style tickets: PROJECT-123
    for cap in jira_re().captures_iter(message) {
        if let Some(ticket) = cap.get(1) {
            let ticket_str = ticket.as_str().to_string();
            if !tickets.contains(&ticket_str) {
                tickets.push(ticket_str);
            }
        }
    }

    // Pattern for GitHub issues: #123, fixes #123, closes #123
    for cap in github_re().captures_iter(message) {
        if let Some(number) = cap.get(1) {
            let ticket_str = format!("#{}", number.as_str());
            if !tickets.contains(&ticket_str) {
                tickets.push(ticket_str);
            }
        }
    }

    // Also extract from branch name if provided
    if let Some(branch_name) = branch {
        for cap in jira_re().captures_iter(branch_name) {
            if let Some(ticket) = cap.get(1) {
                let ticket_str = ticket.as_str().to_string();
                if !tickets.contains(&ticket_str) {
                    tickets.push(ticket_str);
                }
            }
        }

        for cap in github_re().captures_iter(branch_name) {
            if let Some(number) = cap.get(1) {
                let ticket_str = format!("#{}", number.as_str());
                if !tickets.contains(&ticket_str) {
                    tickets.push(ticket_str);
                }
            }
        }
    }

    tickets
}

/// A pair of files that frequently change together in the same commit
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub struct CoChangePair {
    pub file_a: String,
    pub file_b: String,
    /// Number of commits where both files changed
    pub co_change_count: usize,
    /// co_change_count / min(total_changes_a, total_changes_b)
    pub coupling_ratio: f64,
    /// "high" if ratio > 0.5 and no static dep, "moderate" if > 0.25 and no static dep,
    /// "expected" if a direct import exists between the two files, else "low"
    pub risk: String,
    /// Whether a direct import relationship exists between file_a and file_b
    pub has_static_dep: bool,
}

/// Returns true for pairs that are trivially expected to co-change (test+source,
/// mod.rs+sibling) and should be excluded from coupling analysis.
fn is_trivial_pair(file_a: &str, file_b: &str) -> bool {
    // foo.rs + foo_test.rs or foo_tests.rs (same dir, same stem)
    let dir_a = std::path::Path::new(file_a)
        .parent()
        .unwrap_or(std::path::Path::new(""));
    let dir_b = std::path::Path::new(file_b)
        .parent()
        .unwrap_or(std::path::Path::new(""));
    let stem_a = std::path::Path::new(file_a)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let stem_b = std::path::Path::new(file_b)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");

    if dir_a == dir_b {
        // Test file paired with its source: foo + foo_test or foo_tests
        if stem_b == format!("{}_test", stem_a) || stem_b == format!("{}_tests", stem_a) {
            return true;
        }
        if stem_a == format!("{}_test", stem_b) || stem_a == format!("{}_tests", stem_b) {
            return true;
        }
        // mod.rs paired with any sibling in the same directory
        if stem_a == "mod" || stem_b == "mod" {
            return true;
        }
    }
    false
}

/// Mine co-change pairs from git log over the last `window_days` days.
///
/// Returns pairs that co-changed at least `min_count` times, ranked by
/// coupling_ratio descending. Pairs where both files are the same are excluded.
pub fn extract_co_change_pairs(
    repo_root: &Path,
    window_days: u64,
    min_count: usize,
) -> Result<Vec<CoChangePair>> {
    let since = format!("{} days ago", window_days);
    let output = git_at(
        repo_root,
        &[
            "log",
            "--name-only",
            "--format=COMMIT:%H",
            &format!("--since={}", since),
            "--diff-filter=AM",
        ],
    )
    .unwrap_or_default();

    // Parse into per-commit file sets
    let mut commit_files: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for line in output.lines() {
        if line.starts_with("COMMIT:") {
            if !current.is_empty() {
                commit_files.push(std::mem::take(&mut current));
            }
        } else if !line.trim().is_empty() {
            current.push(line.trim().to_string());
        }
    }
    if !current.is_empty() {
        commit_files.push(current);
    }

    // Count per-file total appearances and per-pair co-occurrences
    let mut file_counts: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    let mut pair_counts: std::collections::HashMap<(String, String), usize> =
        std::collections::HashMap::new();

    // Skip commits that touch more than this many files — they are mass-change
    // commits (version bumps, renames, reformats) that produce O(n²) pairs and
    // dominate memory without adding meaningful co-change signal.
    const MAX_FILES_PER_COMMIT: usize = 200;

    for files in &commit_files {
        for f in files {
            *file_counts.entry(f.clone()).or_insert(0) += 1;
        }
        if files.len() > MAX_FILES_PER_COMMIT {
            continue;
        }
        // All unique pairs in this commit
        let mut sorted = files.clone();
        sorted.sort();
        sorted.dedup();
        for i in 0..sorted.len() {
            for j in (i + 1)..sorted.len() {
                let key = (sorted[i].clone(), sorted[j].clone());
                *pair_counts.entry(key).or_insert(0) += 1;
            }
        }
    }

    let mut pairs: Vec<CoChangePair> = pair_counts
        .into_iter()
        .filter(|(_, count)| *count >= min_count)
        .filter(|((file_a, file_b), _)| {
            // Skip pairs where either file no longer exists (e.g. renamed/deleted files)
            repo_root.join(file_a).exists() && repo_root.join(file_b).exists()
        })
        .filter(|((file_a, file_b), _)| !is_trivial_pair(file_a, file_b))
        .map(|((file_a, file_b), co_change_count)| {
            let count_a = file_counts.get(&file_a).copied().unwrap_or(1);
            let count_b = file_counts.get(&file_b).copied().unwrap_or(1);
            let coupling_ratio = co_change_count as f64 / count_a.min(count_b) as f64;
            let risk = if coupling_ratio > 0.5 {
                "high".to_string()
            } else if coupling_ratio > 0.25 {
                "moderate".to_string()
            } else {
                "low".to_string()
            };
            CoChangePair {
                file_a,
                file_b,
                co_change_count,
                coupling_ratio: (coupling_ratio * 1000.0).round() / 1000.0,
                risk,
                has_static_dep: false, // annotated later in compute_snapshot_aggregates
            }
        })
        .collect();

    pairs.sort_by(|a, b| {
        b.coupling_ratio
            .partial_cmp(&a.coupling_ratio)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.file_a.cmp(&b.file_a))
            .then(a.file_b.cmp(&b.file_b))
    });

    Ok(pairs)
}

/// Fraction of a repo's most recent commits whose subject line matches a
/// Conventional-Commits-style prefix (`feat:`, `fix(scope)!:`, etc.), used as
/// a proxy for how reliable the repo's other signals are likely to be. In
/// our evaluation, this trailing-window rate (not a full-history rate --
/// repos tend to adopt consistent commit-message conventions partway
/// through their life, so a full-history average both over- and
/// under-states current practice depending on when you ask) correlates
/// with how well file-level authorship patterns predict future fixes.
///
/// Returns `None` if the repo has fewer than 20 commits, or if `git log`
/// fails for any reason (e.g. not a git repository).
pub fn conventional_prefix_rate(repo_path: &Path) -> Option<f64> {
    let output = git_at(repo_path, &["log", "HEAD", "-n", "500", "--format=%s"]).ok()?;
    let lines: Vec<&str> = output.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() < 20 {
        return None;
    }
    let re = conventional_prefix_re();
    let n_matching = lines.iter().filter(|l| re.is_match(l)).count();
    Some(n_matching as f64 / lines.len() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── parse_hunk_header ────────────────────────────────────────────────────

    #[test]
    fn hunk_header_both_sides_with_counts() {
        let (old, new) = parse_hunk_header("-12,3 +12,5 @@ fn foo() {").unwrap();
        assert_eq!(old, vec![12, 13, 14]);
        assert_eq!(new, vec![12, 13, 14, 15, 16]);
    }

    #[test]
    fn hunk_header_missing_count_means_one() {
        // "-12 +12" (no ",count") is git's shorthand for a single-line hunk.
        let (old, new) = parse_hunk_header("-12 +14 @@").unwrap();
        assert_eq!(old, vec![12]);
        assert_eq!(new, vec![14]);
    }

    #[test]
    fn hunk_header_zero_count_is_pure_add_or_delete() {
        // Pure addition: old side has 0 lines (insertion point only).
        let (old, new) = parse_hunk_header("-5,0 +6,3 @@").unwrap();
        assert_eq!(old, Vec::<u32>::new());
        assert_eq!(new, vec![6, 7, 8]);
    }

    #[test]
    fn hunk_header_malformed_returns_none() {
        assert!(parse_hunk_header("not a hunk header").is_none());
        assert!(parse_hunk_header("-12,3 @@").is_none()); // missing new side
    }

    // ── diff_line_sets_at (hunk parsing over a real unified diff) ───────────

    #[test]
    fn diff_line_sets_parses_multi_file_multi_hunk_output() {
        // A hand-written unified diff (-U0 shape) covering two files, to test the
        // line-level parser without needing a real git repo.
        let diff = "\
diff --git a/src/a.rs b/src/a.rs
index 1111111..2222222 100644
--- a/src/a.rs
+++ b/src/a.rs
@@ -10,2 +10,1 @@ fn a() {
-old line 1
-old line 2
+new line 1
@@ -20,0 +19,2 @@ fn b() {
+added line 1
+added line 2
diff --git a/src/c.rs b/src/c.rs
index 3333333..4444444 100644
--- a/src/c.rs
+++ b/src/c.rs
@@ -5,1 +5,0 @@ fn c() {
-removed line
";
        let sets = parse_diff_output_for_test(diff);

        let a = sets.get("src/a.rs").expect("src/a.rs present");
        // Second hunk (@@ -20,0 +19,2 @@) has a zero-count old side (pure insertion) — 20
        // correctly does not appear in old_lines.
        assert_eq!(a.old_lines, [10, 11].into_iter().collect());
        assert_eq!(a.new_lines, [10, 19, 20].into_iter().collect());

        let c = sets.get("src/c.rs").expect("src/c.rs present");
        assert_eq!(c.old_lines, [5].into_iter().collect());
        assert_eq!(c.new_lines, Default::default());
    }

    /// Test-only helper: runs `diff_line_sets_at`'s parsing logic over a literal diff string
    /// instead of shelling out to git, by duplicating just the line-loop (kept in sync by the
    /// test above exercising the same hunk-header format `diff_line_sets_at` parses from git).
    fn parse_diff_output_for_test(output: &str) -> std::collections::HashMap<String, DiffLineSet> {
        let mut result: std::collections::HashMap<String, DiffLineSet> =
            std::collections::HashMap::new();
        let mut current_file: Option<String> = None;
        for line in output.lines() {
            if let Some(path) = line.strip_prefix("+++ b/") {
                current_file = Some(path.to_string());
            } else if let Some(path) = line.strip_prefix("--- a/") {
                current_file.get_or_insert_with(|| path.to_string());
            } else if let Some(hunk) = line.strip_prefix("@@ ") {
                let Some(file) = current_file.clone() else {
                    continue;
                };
                if let Some((old_range, new_range)) = parse_hunk_header(hunk) {
                    let entry = result.entry(file).or_default();
                    entry.old_lines.extend(old_range);
                    entry.new_lines.extend(new_range);
                }
            } else if line.starts_with("diff --git ") {
                current_file = None;
            }
        }
        result
    }

    // ── compute_fn_changed_lines ─────────────────────────────────────────────

    fn make_fn_snapshot(
        id: &str,
        file: &str,
        line: u32,
        loc: u32,
    ) -> crate::snapshot::FunctionSnapshot {
        crate::snapshot::FunctionSnapshot {
            function_id: id.to_string(),
            file: file.to_string(),
            line,
            language: crate::language::Language::Rust,
            metrics: crate::report::MetricsReport {
                cc: 1,
                nd: 0,
                fo: 0,
                ns: 0,
                loc,
                missing_docstring: false,
            },
            lrs: 1.0,
            band: crate::risk::RiskBand::Low,
            suppression_reason: None,
            churn: None,
            touch_count: None,
            days_since_last_change: None,
            callgraph: None,
            activity_risk: None,
            risk_factors: None,
            tier: None,
            subsystem: None,
            authors_90d: None,
            directed_coupling: None,
            convention_bug_fix_count: None,
            burst_score: None,
            commit_count: None,
            author_count: None,
            author_entropy: None,
            isolation_rate: None,
            age_days: None,
            last_touch_days: None,
            newcomer_rate: None,
            explanation: None,
        }
    }

    fn make_snapshot(
        functions: Vec<crate::snapshot::FunctionSnapshot>,
    ) -> crate::snapshot::Snapshot {
        crate::snapshot::Snapshot {
            schema_version: 1,
            commit: crate::snapshot::CommitInfo {
                sha: "head".to_string(),
                parents: vec!["base".to_string()],
                timestamp: 0,
                branch: None,
                message: None,
                author: None,
                is_fix_commit: None,
                is_revert_commit: None,
                ticket_ids: vec![],
            },
            analysis: crate::snapshot::AnalysisInfo {
                scope: "full".to_string(),
                tool_version: "test".to_string(),
                formula_version: 1,
                touch_window_days: 365,
                scoped_files: None,
            },
            functions,
            summary: None,
            aggregates: None,
            triage: None,
            architecture: None,
            co_change: None,
        }
    }

    fn make_delta_entry(
        id: &str,
        status: crate::delta::FunctionStatus,
    ) -> crate::delta::FunctionDeltaEntry {
        crate::delta::FunctionDeltaEntry {
            function_id: id.to_string(),
            status,
            before: None,
            after: None,
            delta: None,
            band_transition: None,
            suppression_reason: None,
            rename_hint: None,
        }
    }

    #[test]
    fn fn_changed_lines_counts_new_function_lines_from_new_side() {
        // Function spans lines 10..=14 (line=10, loc=5) in the head snapshot; new-side diff
        // touched lines 12 and 20 — only 12 falls inside the span.
        let head = make_snapshot(vec![make_fn_snapshot("f.rs::foo", "f.rs", 10, 5)]);
        let base = make_snapshot(vec![]);
        let mut diff_lines = std::collections::HashMap::new();
        diff_lines.insert(
            "f.rs".to_string(),
            DiffLineSet {
                old_lines: Default::default(),
                new_lines: [12u32, 20].into_iter().collect(),
            },
        );
        let deltas = vec![make_delta_entry(
            "f.rs::foo",
            crate::delta::FunctionStatus::New,
        )];
        assert_eq!(
            compute_fn_changed_lines(Path::new("/repo"), &deltas, &head, &base, &diff_lines),
            1
        );
    }

    #[test]
    fn fn_changed_lines_counts_deleted_function_lines_from_old_side() {
        // Deleted function only exists in the base snapshot — must use the old-side line set.
        let head = make_snapshot(vec![]);
        let base = make_snapshot(vec![make_fn_snapshot("f.rs::gone", "f.rs", 100, 3)]);
        let mut diff_lines = std::collections::HashMap::new();
        diff_lines.insert(
            "f.rs".to_string(),
            DiffLineSet {
                old_lines: [100u32, 101, 999].into_iter().collect(),
                new_lines: Default::default(),
            },
        );
        let deltas = vec![make_delta_entry(
            "f.rs::gone",
            crate::delta::FunctionStatus::Deleted,
        )];
        // 100 and 101 fall in [100, 102]; 999 does not.
        assert_eq!(
            compute_fn_changed_lines(Path::new("/repo"), &deltas, &head, &base, &diff_lines),
            2
        );
    }

    #[test]
    fn fn_changed_lines_ignores_unchanged_and_missing_functions() {
        let head = make_snapshot(vec![make_fn_snapshot("f.rs::foo", "f.rs", 1, 5)]);
        let base = make_snapshot(vec![]);
        let mut diff_lines = std::collections::HashMap::new();
        diff_lines.insert(
            "f.rs".to_string(),
            DiffLineSet {
                old_lines: Default::default(),
                new_lines: [1u32, 2, 3].into_iter().collect(),
            },
        );
        let deltas = vec![
            make_delta_entry("f.rs::foo", crate::delta::FunctionStatus::Unchanged),
            make_delta_entry("f.rs::missing", crate::delta::FunctionStatus::New), // not in any snapshot
        ];
        assert_eq!(
            compute_fn_changed_lines(Path::new("/repo"), &deltas, &head, &base, &diff_lines),
            0
        );
    }

    #[test]
    fn fn_changed_lines_zero_when_file_has_no_diff_entry() {
        let head = make_snapshot(vec![make_fn_snapshot("f.rs::foo", "f.rs", 1, 5)]);
        let base = make_snapshot(vec![]);
        let diff_lines = std::collections::HashMap::new(); // no entry for f.rs at all
        let deltas = vec![make_delta_entry(
            "f.rs::foo",
            crate::delta::FunctionStatus::New,
        )];
        assert_eq!(
            compute_fn_changed_lines(Path::new("/repo"), &deltas, &head, &base, &diff_lines),
            0
        );
    }

    /// Serializes tests that depend on (or mutate) the process' ambient working
    /// directory. `git()` (as opposed to `git_at()`) always runs relative to
    /// `std::env::current_dir()`, and `cargo test` runs tests in parallel
    /// threads within one process — CWD is shared, global, mutable state.
    /// `resolve_merge_base_auto_returns_none_in_no_git_repo` below temporarily
    /// points CWD at a git-free tempdir; without this lock, any other test in
    /// this module that shells out to `git()` expecting to be in the repo can
    /// race against that window and fail nondeterministically.
    static CWD_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock_cwd() -> std::sync::MutexGuard<'static, ()> {
        CWD_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[test]
    fn test_extract_git_context() {
        let _guard = lock_cwd();
        // This test requires a git repository
        // Skip if not in a git repo (e.g., in CI without git context)
        if git(&["rev-parse", "--git-dir"]).is_err() {
            eprintln!("Skipping test: not in a git repository");
            return;
        }

        let context = extract_git_context().expect("should extract git context");

        // HEAD SHA should be 40 characters (full SHA) or 7+ characters (short SHA)
        assert!(!context.head_sha.is_empty(), "HEAD SHA should not be empty");

        // Timestamp should be reasonable (after 2005-04-07, before year 2100)
        assert!(
            context.timestamp > 1112832000,
            "timestamp should be after 2005"
        );
        assert!(
            context.timestamp < 4102444800,
            "timestamp should be before 2100"
        );

        // is_detached should be consistent with branch
        assert_eq!(
            context.is_detached,
            context.branch.is_none(),
            "is_detached should match branch presence"
        );
    }

    #[test]
    fn test_extract_commit_churn() {
        let _guard = lock_cwd();
        // Skip if not in a git repo
        if git(&["rev-parse", "--git-dir"]).is_err() {
            eprintln!("Skipping test: not in a git repository");
            return;
        }

        let context = match extract_git_context() {
            Ok(ctx) => ctx,
            Err(_) => {
                eprintln!("Skipping test: could not extract git context");
                return;
            }
        };

        // Skip if this is an initial commit (no parents)
        if context.parent_shas.is_empty() {
            eprintln!("Skipping test: initial commit has no churn");
            return;
        }

        // Extract churn for HEAD
        let churns = extract_commit_churn(&context.head_sha).expect("should extract churn");

        // Churn should be a list (may be empty for commits with no changes)
        // We just verify it doesn't error
        println!("Extracted {} file churns for HEAD", churns.len());

        // Validate structure if we have any churns
        for churn in &churns {
            assert!(!churn.file.is_empty(), "file path should not be empty");
            // lines_added and lines_deleted can be 0, so just check they parse
        }
    }

    #[test]
    fn test_resolve_ref_to_sha_head() {
        let _guard = lock_cwd();
        let cwd = std::env::current_dir().expect("failed to get cwd");
        if git_at(&cwd, &["rev-parse", "--git-dir"]).is_err() {
            eprintln!("Skipping test: not in a git repository");
            return;
        }

        let sha = resolve_ref_to_sha(&cwd, "HEAD").expect("should resolve HEAD");

        // Full SHA is 40 hex characters
        assert_eq!(sha.len(), 40, "resolved SHA should be 40 characters");
        assert!(
            sha.chars().all(|c| c.is_ascii_hexdigit()),
            "resolved SHA should be hex"
        );
    }

    #[test]
    fn test_resolve_ref_to_sha_abbreviated() {
        let _guard = lock_cwd();
        let cwd = std::env::current_dir().expect("failed to get cwd");
        if git_at(&cwd, &["rev-parse", "--git-dir"]).is_err() {
            eprintln!("Skipping test: not in a git repository");
            return;
        }

        // Get HEAD SHA, then resolve its first 8 characters as an abbreviated ref
        let full_sha = resolve_ref_to_sha(&cwd, "HEAD").expect("should resolve HEAD");
        let abbrev = &full_sha[..8];
        let resolved = resolve_ref_to_sha(&cwd, abbrev).expect("should resolve abbreviated SHA");

        assert_eq!(
            resolved, full_sha,
            "abbreviated SHA should resolve to the same full SHA as HEAD"
        );
    }

    #[test]
    fn test_resolve_ref_to_sha_invalid_ref() {
        let _guard = lock_cwd();
        let cwd = std::env::current_dir().expect("failed to get cwd");
        if git_at(&cwd, &["rev-parse", "--git-dir"]).is_err() {
            eprintln!("Skipping test: not in a git repository");
            return;
        }

        let result = resolve_ref_to_sha(&cwd, "refs/heads/this-branch-definitely-does-not-exist");
        assert!(result.is_err(), "invalid ref should return an error");
    }

    #[test]
    fn resolve_merge_base_auto_does_not_panic() {
        let _guard = lock_cwd();
        // This function returns None when no common branch exists — that is
        // the expected outcome in environments where the repo has no main/master
        // branch (e.g., a detached shallow clone with only origin/* refs).
        // The important invariant: it must not panic regardless of git state.
        let _result: Option<String> = resolve_merge_base_auto();
        // No assertion on value — just verifying no panic and correct return type.
    }

    #[test]
    fn resolve_merge_base_auto_returns_none_in_no_git_repo() {
        let _guard = lock_cwd();
        // In a tempdir with no git repo every merge-base attempt fails → None.
        let tmp = tempfile::tempdir().unwrap();
        let old_dir = std::env::current_dir().unwrap();
        std::env::set_current_dir(tmp.path()).unwrap();

        let result = resolve_merge_base_auto();

        std::env::set_current_dir(old_dir).unwrap();
        assert!(
            result.is_none(),
            "should return None when not in a git repo"
        );
    }

    // -- batch_last_touch_for_files (single unrestricted walk) --

    const DAY: i64 = 24 * 60 * 60;

    fn run_git_dated(dir: &Path, ts: i64, args: &[&str]) {
        let date = format!("{ts} +0000");
        let mut cmd = Command::new("git");
        for var in GIT_DISCOVERY_ENV_VARS {
            cmd.env_remove(var);
        }
        let out = cmd
            .current_dir(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn write_commit(dir: &Path, ts: i64, files: &[(&str, &str)]) {
        for (name, content) in files {
            std::fs::write(dir.join(name), content).unwrap();
        }
        run_git_dated(dir, ts, &["add", "-A"]);
        run_git_dated(dir, ts, &["commit", "-q", "-m", "c"]);
    }

    /// The pre-change implementation (one path-limited full-history walk per 500
    /// files), kept only to assert equivalence on linear history.
    fn last_touch_reference_pathspec(
        repo_path: &Path,
        stale_files: &std::collections::HashSet<&str>,
        as_of_timestamp: i64,
    ) -> std::collections::HashMap<String, u32> {
        let until_arg = format!("--until={}", as_of_timestamp);
        let files: Vec<&str> = stale_files.iter().copied().collect();
        let mut result = std::collections::HashMap::new();
        for chunk in files.chunks(500) {
            let mut args: Vec<&str> = vec![
                "log",
                "--format=COMMIT %ct",
                "--name-only",
                &until_arg,
                "--",
            ];
            args.extend_from_slice(chunk);
            let output = git_at(repo_path, &args).unwrap();
            let mut current_ts: i64 = 0;
            for line in output.lines() {
                if let Some(ts_str) = line.strip_prefix("COMMIT ") {
                    current_ts = ts_str.trim().parse().unwrap_or(0);
                } else if current_ts > 0 && !line.trim().is_empty() {
                    let file = line.trim();
                    if stale_files.contains(file) {
                        result.entry(file.to_string()).or_insert_with(|| {
                            ((as_of_timestamp - current_ts).max(0) / DAY) as u32
                        });
                    }
                }
            }
        }
        result
    }

    #[test]
    fn last_touch_single_walk_matches_reference_on_linear_history() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let x = 1_600_000_000;
        run_git_dated(dir, x, &["init", "-q", "-b", "main"]);
        write_commit(dir, x, &[("a.txt", "1"), ("b.txt", "1")]);
        write_commit(dir, x + DAY, &[("a.txt", "2"), ("c.txt", "1")]);
        std::fs::rename(dir.join("c.txt"), dir.join("d.txt")).unwrap();
        write_commit(dir, x + 2 * DAY, &[]);

        let stale: std::collections::HashSet<&str> =
            ["a.txt", "b.txt", "c.txt", "d.txt"].into_iter().collect();
        let as_of = x + 10 * DAY;
        let new = batch_last_touch_for_files(dir, &stale, as_of);
        let reference = last_touch_reference_pathspec(dir, &stale, as_of);

        assert_eq!(new, reference);
        assert_eq!(new["a.txt"], 9);
        assert_eq!(new["b.txt"], 10);
        assert_eq!(new["d.txt"], 8);
    }

    #[test]
    fn last_touch_single_walk_ignores_commits_after_as_of() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let x = 1_600_000_000;
        run_git_dated(dir, x, &["init", "-q", "-b", "main"]);
        write_commit(dir, x, &[("a.txt", "1")]);
        write_commit(dir, x + 20 * DAY, &[("a.txt", "2")]);

        let stale: std::collections::HashSet<&str> = ["a.txt"].into_iter().collect();
        let new = batch_last_touch_for_files(dir, &stale, x + 10 * DAY);

        assert_eq!(new["a.txt"], 10);
    }

    #[test]
    fn last_touch_single_walk_empty_input_spawns_no_git() {
        let stale: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let new = batch_last_touch_for_files(Path::new("/nonexistent/not-a-repo"), &stale, 0);
        assert!(new.is_empty());
    }

    #[test]
    fn last_touch_single_walk_omits_files_absent_from_history() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let x = 1_600_000_000;
        run_git_dated(dir, x, &["init", "-q", "-b", "main"]);
        write_commit(dir, x, &[("a.txt", "1")]);

        let stale: std::collections::HashSet<&str> =
            ["a.txt", "never-committed.txt"].into_iter().collect();
        let new = batch_last_touch_for_files(dir, &stale, x + 5 * DAY);

        assert!(new.contains_key("a.txt"));
        assert!(!new.contains_key("never-committed.txt"));
    }

    #[test]
    fn last_touch_single_walk_sees_side_branch_commits_the_old_method_pruned() {
        // A side-branch commit touches f.txt; the merge keeps the first parent's
        // tree (`-s ours`), so the merge is TREESAME to the first parent and the
        // old path-limited walk prunes the side branch: it reports f.txt as last
        // touched at the base commit. The single walk sees the side commit.
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let x = 1_600_000_000;
        run_git_dated(dir, x, &["init", "-q", "-b", "main"]);
        write_commit(dir, x, &[("f.txt", "base"), ("g.txt", "base")]);
        run_git_dated(dir, x, &["checkout", "-q", "-b", "side"]);
        write_commit(dir, x + 2 * DAY, &[("f.txt", "side")]);
        run_git_dated(dir, x + 2 * DAY, &["checkout", "-q", "main"]);
        write_commit(dir, x + DAY, &[("g.txt", "main")]);
        run_git_dated(
            dir,
            x + 3 * DAY,
            &["merge", "-q", "-s", "ours", "--no-edit", "side"],
        );

        let stale: std::collections::HashSet<&str> = ["f.txt", "g.txt"].into_iter().collect();
        let as_of = x + 10 * DAY;
        let new = batch_last_touch_for_files(dir, &stale, as_of);
        let reference = last_touch_reference_pathspec(dir, &stale, as_of);

        for file in ["f.txt", "g.txt"] {
            assert!(
                new[file] <= reference[file],
                "{file}: new must never be older"
            );
        }
        assert_eq!(new["g.txt"], reference["g.txt"]);
        assert_eq!(reference["f.txt"], 10);
        assert_eq!(new["f.txt"], 8);
    }

    // -- conventional_prefix_rate --

    fn write_commit_with_message(dir: &Path, ts: i64, name: &str, content: &str, message: &str) {
        std::fs::write(dir.join(name), content).unwrap();
        run_git_dated(dir, ts, &["add", "-A"]);
        run_git_dated(dir, ts, &["commit", "-q", "-m", message]);
    }

    #[test]
    fn conventional_prefix_rate_none_under_commit_floor() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let x = 1_600_000_000;
        run_git_dated(dir, x, &["init", "-q", "-b", "main"]);
        for i in 0..5 {
            write_commit_with_message(dir, x + i * DAY, "a.txt", &i.to_string(), "feat: x");
        }
        assert_eq!(conventional_prefix_rate(dir), None);
    }

    #[test]
    fn conventional_prefix_rate_none_outside_git_repo() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(conventional_prefix_rate(tmp.path()), None);
    }

    #[test]
    fn conventional_prefix_rate_counts_matching_prefixes() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let x = 1_600_000_000;
        run_git_dated(dir, x, &["init", "-q", "-b", "main"]);
        // 20 commits: 5 conventional-prefixed, 15 not.
        for i in 0..20 {
            let message = if i < 5 {
                format!("fix({i}): a bug")
            } else {
                format!("did a thing {i}")
            };
            write_commit_with_message(dir, x + i * DAY, "a.txt", &i.to_string(), &message);
        }
        let rate = conventional_prefix_rate(dir).expect("should have enough commits");
        assert!((rate - 0.25).abs() < 1e-9, "rate was {rate}");
    }
}

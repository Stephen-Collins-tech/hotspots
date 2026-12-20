//! Fix-commit label extraction and Gini-gated cold-start ranking.
//!
//! # Feature set (9 features, index-stable)
//!
//! 0  lrs                        composite complexity score
//! 1  cc                         cyclomatic complexity
//! 2  nd                         nesting depth
//! 3  loc                        lines of code
//! 4  fo                         fan-out
//! 5  fan_in                     call-graph fan-in
//! 6  total_churn                lifetime lines added + deleted (non-windowed structural signal)
//! 7  authors_90d                distinct commit authors in last 90 days (ownership diversity)
//! 8  directed_coupling          co-change weighted by partner defect score
//!
//! Used only by `--explain`'s percentile phrases now — the trained-ranker
//! consumer this feature set was built for (`hotspots train`) was removed; see
//! the research finding that motivated it (no trained model reliably beat
//! function size/the existing formula).

use crate::isolation_forest::IsolationForest;
use crate::snapshot::{FunctionSnapshot, Snapshot};
use anyhow::{bail, Context, Result};
use std::collections::HashSet;
use std::path::Path;

pub use crate::repo_paths::{make_rel, repo_prefixes};

// ── Feature extraction ────────────────────────────────────────────────────────

pub const FEATURE_NAMES: [&str; 9] = [
    "lrs",
    "cc",
    "nd",
    "loc",
    "fo",
    "fan_in",
    "total_churn",
    "authors_90d",
    "directed_coupling",
];

pub fn extract_features(func: &FunctionSnapshot) -> [f64; 9] {
    let cg = func.callgraph.as_ref();
    let total_churn = func
        .churn
        .as_ref()
        .map(|c| (c.lines_added + c.lines_deleted) as f64)
        .unwrap_or(0.0);
    [
        func.lrs,
        f64::from(func.metrics.cc),
        f64::from(func.metrics.nd),
        f64::from(func.metrics.loc),
        f64::from(func.metrics.fo),
        cg.map(|c| c.fan_in as f64).unwrap_or(0.0),
        total_churn,
        func.authors_90d.unwrap_or(0) as f64,
        func.directed_coupling.unwrap_or(0.0),
    ]
}

/// Cold-start feature vector — distinct from `extract_features()`'s 9
/// structural/activity features. Order: commit_count, author_count, author_entropy,
/// burst_score, isolation_rate, age_days, last_touch_days, authors_90d. All fields
/// default to `0.0` via `.unwrap_or(0.0)` — never panics on `None`.
pub fn cold_start_features(func: &FunctionSnapshot) -> [f64; 8] {
    [
        func.commit_count.unwrap_or(0) as f64,
        func.author_count.unwrap_or(0) as f64,
        func.author_entropy.unwrap_or(0.0),
        func.burst_score.unwrap_or(0.0),
        func.isolation_rate.unwrap_or(0.0),
        func.age_days.unwrap_or(0.0),
        func.last_touch_days.unwrap_or(0.0),
        func.authors_90d.unwrap_or(0) as f64,
    ]
}

// ── Label extraction from git ─────────────────────────────────────────────────

/// Returns the set of file paths touched by fix-keyword commits in the last
/// `window_days` days.  Uses `git log` via subprocess; tolerates missing git.
pub fn collect_fix_files(
    repo_root: &Path,
    window_days: u32,
    before: Option<&str>,
) -> Result<HashSet<String>> {
    use std::process::Command;

    let after = format!("{}.days.ago", window_days);
    let mut git_args = vec![
        "log",
        "--after",
        &after,
        "--name-only",
        "--pretty=format:%s",
        "--diff-filter=M",
    ];
    if let Some(b) = before {
        git_args.push("--before");
        git_args.push(b);
    }
    let out = Command::new("git")
        .args(&git_args)
        .current_dir(repo_root)
        .output()
        .context("git log failed")?;

    if !out.status.success() {
        bail!(
            "git log exited {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let text = String::from_utf8_lossy(&out.stdout);
    let mut fix_files = HashSet::new();
    let mut in_fix_commit = false;

    for line in text.lines() {
        if line.is_empty() {
            in_fix_commit = false;
            continue;
        }
        // First non-empty line after blank is the commit subject
        if !in_fix_commit && is_fix_message(line) {
            in_fix_commit = true;
            continue;
        }
        if in_fix_commit && !line.is_empty() {
            // Normalize path separator
            fix_files.insert(line.replace('\\', "/"));
        }
    }

    Ok(fix_files)
}

fn is_fix_message(msg: &str) -> bool {
    let lower = msg.to_lowercase();
    lower.contains("fix")
        || lower.contains("bug")
        || lower.contains("patch")
        || lower.contains("regression")
        || lower.contains("defect")
        || lower.contains("hotfix")
}

/// Blame-based label extraction.
///
/// For each fix commit in the window, parse `git diff-tree` hunk headers to get
/// the old (pre-fix) line ranges that changed.  Map each changed line to the
/// snapshot function whose `start_line` is closest above that line.  Only that
/// function is labelled positive — not every function in the file.
///
/// Returns `(file_path, start_line)` pairs.  Falls back silently to an empty set
/// on any git subprocess error (caller should fall back to file-level labels).
pub fn collect_fix_functions(
    snapshot: &Snapshot,
    repo_root: &Path,
    window_days: u32,
    before: Option<&str>,
) -> Result<HashSet<(String, u32)>> {
    use std::process::Command;

    // Build a per-file sorted index of function start lines from the snapshot.
    // Snapshot stores absolute paths; git diff-tree emits repo-relative paths.
    // Strip the repo_root prefix so lookup keys match diff-tree output.
    // On macOS /tmp is a symlink to /private/tmp — canonicalize both sides so the
    // prefix strip works regardless of which form the snapshot recorded.
    let (repo_prefix_canonical, repo_prefix_raw) = repo_prefixes(repo_root);

    let mut file_index: std::collections::HashMap<String, Vec<(u32, String)>> =
        std::collections::HashMap::new();
    for func in &snapshot.functions {
        let rel = make_rel(&func.file, &repo_prefix_canonical, &repo_prefix_raw);
        file_index
            .entry(rel)
            .or_default()
            .push((func.line, func.function_id.clone()));
    }
    for entries in file_index.values_mut() {
        entries.sort_by_key(|(line, _)| *line);
    }

    // Collect fix commit SHAs and their touched files in one git log pass.
    // Format: "<sha>|<subject>" followed by filenames, separated by blank lines.
    let after = format!("{}.days.ago", window_days);
    let mut git_args = vec![
        "log",
        "--after",
        &after,
        "--name-only",
        "--pretty=format:%H|%s",
        "--diff-filter=M",
    ];
    if let Some(b) = before {
        git_args.push("--before");
        git_args.push(b);
    }
    let out = Command::new("git")
        .args(&git_args)
        .current_dir(repo_root)
        .output()
        .context("git log failed")?;

    if !out.status.success() {
        bail!(
            "git log exited {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let text = String::from_utf8_lossy(&out.stdout);
    let mut fix_shas: Vec<String> = Vec::new();
    let mut current_sha: Option<String> = None;

    for line in text.lines() {
        if line.is_empty() {
            current_sha = None;
            continue;
        }
        if let Some((sha, subject)) = line.split_once('|') {
            if is_fix_message(subject) {
                current_sha = Some(sha.to_string());
                fix_shas.push(sha.to_string());
            }
            continue;
        }
        // If we have an active fix commit, this is a touched filename — we only
        // need the SHA list; skip the per-file tracking here.
        let _ = current_sha.as_ref();
    }

    fix_shas.dedup();

    let mut labelled: HashSet<(String, u32)> = HashSet::new();

    for sha in &fix_shas {
        // Get the unified diff for this commit with zero context lines.
        let diff_out = Command::new("git")
            .args(["diff-tree", "--no-commit-id", "-r", "--unified=0", sha])
            .current_dir(repo_root)
            .output();

        let diff_out = match diff_out {
            Ok(o) if o.status.success() => o,
            _ => continue,
        };

        let diff_text = String::from_utf8_lossy(&diff_out.stdout);
        let mut current_file: Option<String> = None;
        for dline in diff_text.lines() {
            // "--- a/path" or "+++ b/path" lines
            if let Some(rest) = dline.strip_prefix("+++ b/") {
                current_file = Some(rest.replace('\\', "/"));
                continue;
            }
            // Hunk header: @@ -<old_start>[,<old_count>] +<new_start>[,<new_count>] @@
            if let Some(rest) = dline.strip_prefix("@@ ") {
                if let Some(file) = &current_file {
                    if let Some(old_start) = parse_hunk_old_start(rest) {
                        if let Some(func_line) = nearest_function_above(
                            file_index.get(file).map(Vec::as_slice).unwrap_or(&[]),
                            old_start,
                        ) {
                            labelled.insert((file.clone(), func_line));
                        }
                    }
                }
            }
        }
    }

    Ok(labelled)
}

/// Parse the old-file start line from a hunk header suffix like "-42,5 +50,3 @@".
pub(crate) fn parse_hunk_old_start(rest: &str) -> Option<u32> {
    // rest begins with "-<start>[,<count>] ..."
    let after_minus = rest.strip_prefix('-')?;
    let num_str = after_minus.split([',', ' ']).next()?;
    num_str.parse::<u32>().ok()
}

/// Given a sorted list of (start_line, function_id) for a file, return the
/// start_line of the function whose start_line is the largest value ≤ `line`.
pub(crate) fn nearest_function_above(entries: &[(u32, String)], line: u32) -> Option<u32> {
    if entries.is_empty() {
        return None;
    }
    // Binary search for the last entry with start_line <= line
    let pos = entries.partition_point(|(start, _)| *start <= line);
    if pos == 0 {
        return None;
    }
    Some(entries[pos - 1].0)
}

// ── Training ──────────────────────────────────────────────────────────────────

/// Configuration for Gini-gated cold-start ranking.
#[derive(Debug, Clone)]
pub struct TrainConfig {
    /// Days of git history to scan for fix-commit labels.
    pub label_window_days: u32,
    /// Optional upper bound for the label window (ISO date string, e.g. "2025-01-01").
    /// When set, only commits before this date are used as training labels.
    /// Useful for matching a specific benchmark label window.
    pub label_before: Option<String>,
    /// Dead-zone width (in Gini points) subtracted from `LOW_GINI` before
    /// `cold_start_rank()` switches from the `Formula` route to the `Anomaly`
    /// route (default: 0.0, no dead zone). See `cold_start_rank` for details.
    pub gini_dead_zone: f64,
}

impl Default for TrainConfig {
    fn default() -> Self {
        Self {
            label_window_days: 365,
            label_before: None,
            gini_dead_zone: 0.0,
        }
    }
}

// ── P@K evaluation ───────────────────────────────────────────────────────────

pub type FunctionId = String;

/// A function scored by `cold_start_rank`.
pub struct ScoredFunction {
    pub function_id: FunctionId,
    pub score: f64,
}

// ── Cold-start routing ─────────────────────────────────────────────

/// Gini ≥ this on `commit_count` → the existing formula score is a sufficient
/// day-one ranking. Matches the validated threshold.
pub const HIGH_GINI: f64 = 0.60;

/// Gini < this on `commit_count` → route to the label-free IsolationForest anomaly
/// score. Between `LOW_GINI` and `HIGH_GINI` is an ungated middle zone that
/// defaults to the formula path — no third bucket is defined.
pub const LOW_GINI: f64 = 0.55;

/// Uniform-prior guard: if the top 10% of files by `commit_count` account for less
/// than this share of total commits, no file stands out even by raw count — return
/// a uniform prior instead of a manufactured ranking. Adapted from the `pos_rate`
/// guard used in evaluation, which does not apply at true cold-start (no labels exist yet).
const UNIFORM_PRIOR_TOP_DECILE_SHARE: f64 = 0.20;

const COLD_START_N_TREES: usize = 100;
const COLD_START_SUBSAMPLE_SIZE: usize = 256;
const COLD_START_SEED: u64 = 42;

/// Low-label-density gate: function-level positive rate lower bound.
/// Repos with `pos_rate` in `[LOWLABEL_POS_RATE_MIN, LOWLABEL_POS_RATE_MAX)` have fix
/// history but too few confirmed fixes relative to total files for a supervised model
/// to be trustworthy — route to the same label-free anomaly score as the Gini-low branch.
pub const LOWLABEL_POS_RATE_MIN: f64 = 0.05;
/// Low-label-density gate: function-level positive rate upper bound (exclusive).
pub const LOWLABEL_POS_RATE_MAX: f64 = 0.30;
/// Low-label-density gate: binary label-entropy floor. Separates 4
/// confirmed-good repos (entropy 0.391-0.932) from the rejected `dotnet__aspnetcore`
/// case (entropy 0.198).
pub const LOWLABEL_ENTROPY_MIN: f64 = 0.3;

/// Standard binary Shannon entropy of a positive rate `p`. Returns `0.0` at the
/// degenerate extremes (`p == 0.0` or `p == 1.0`) rather than `NaN`.
fn binary_entropy(p: f64) -> f64 {
    if p <= 0.0 || p >= 1.0 {
        return 0.0;
    }
    -p * p.log2() - (1.0 - p) * (1.0 - p).log2()
}

/// Which cold-start ranking strategy was used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColdStartRoute {
    /// Gini ≥ `HIGH_GINI` (or the ungated middle zone) — existing formula score.
    Formula,
    /// Gini < `LOW_GINI` — label-free IsolationForest anomaly score.
    Anomaly,
    /// No file stands out by commit-count concentration — uniform prior.
    UniformPrior,
}

/// Result of `cold_start_rank()`: the routing decision plus the ranked functions.
pub struct ColdStartResult {
    pub route: ColdStartRoute,
    pub ranked: Vec<ScoredFunction>,
}

/// Standard Gini coefficient: `sum((2*i - n - 1) * v_i) / (n * sum(v))` over
/// ascending-sorted `values`, `i` 1-indexed. Matches the evaluated formula. Returns
/// `0.0` for empty input or when all values are zero (no concentration to measure).
pub fn gini_coefficient(values: &[f64]) -> f64 {
    let n = values.len();
    if n == 0 {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let total: f64 = sorted.iter().sum();
    if total == 0.0 {
        return 0.0;
    }
    let numerator: f64 = sorted
        .iter()
        .enumerate()
        .map(|(idx, &v)| {
            let i = (idx + 1) as f64;
            (2.0 * i - n as f64 - 1.0) * v
        })
        .sum();
    numerator / (n as f64 * total)
}

/// Rank a snapshot for a repo with zero (or unreliable) label history.
///
/// Routes via the Gini coefficient of `commit_count` across all functions:
/// - `Gini >= HIGH_GINI` (or the 0.55-0.60 middle zone) → `Formula`: rank by the
///   existing `activity_risk`/`lrs` score, no new model needed.
/// - `Gini < LOW_GINI - cfg.gini_dead_zone` → `Anomaly`: fit a label-free
///   `IsolationForest` on the 8-feature cold-start vector (`cold_start_features`)
///   and rank by anomaly score.
/// - Uniform-prior guard (checked first): if the top 10% of files by `commit_count`
///   account for less than 20% of total commits, no file stands out even by raw count
///   — return a uniform prior rather than a manufactured ranking.
///
/// `cfg.gini_dead_zone` (default `0.0`) widens the ambiguous middle zone that
/// already defaults to `Formula` by lowering the effective `Anomaly` boundary:
/// a repo whose Gini sits inside `[LOW_GINI - gini_dead_zone, LOW_GINI)` now
/// routes to `Formula` instead of flipping to `Anomaly`, damping boundary
/// flicker from marginal commits. `HIGH_GINI` and `LOW_GINI` themselves are
/// unchanged — the dead zone only shrinks the `Anomaly` region.
///
/// Two streaming passes over `snapshot.functions` on the `Anomaly` route (fit, then
/// score) — no intermediate full-matrix structure is built at any point.
pub fn cold_start_rank(
    snapshot: &Snapshot,
    repo_root: &Path,
    cfg: &TrainConfig,
) -> ColdStartResult {
    let commit_counts: Vec<f64> = snapshot
        .functions
        .iter()
        .map(|f| f.commit_count.unwrap_or(0) as f64)
        .collect();

    if commit_counts.is_empty() {
        return ColdStartResult {
            route: ColdStartRoute::UniformPrior,
            ranked: vec![],
        };
    }

    let total_commits: f64 = commit_counts.iter().sum();
    if total_commits > 0.0 {
        let mut sorted_desc = commit_counts.clone();
        sorted_desc.sort_by(|a, b| b.partial_cmp(a).unwrap());
        let top_decile_n = ((sorted_desc.len() as f64 * 0.10).ceil() as usize).max(1);
        let top_decile_share: f64 = sorted_desc[..top_decile_n].iter().sum::<f64>() / total_commits;
        if top_decile_share < UNIFORM_PRIOR_TOP_DECILE_SHARE {
            return ColdStartResult {
                route: ColdStartRoute::UniformPrior,
                ranked: vec![],
            };
        }
    }

    let anomaly_route = || -> ColdStartResult {
        let forest = IsolationForest::fit(
            snapshot.functions.iter().map(cold_start_features),
            COLD_START_N_TREES,
            COLD_START_SUBSAMPLE_SIZE,
            COLD_START_SEED,
        );
        let mut ranked: Vec<ScoredFunction> = snapshot
            .functions
            .iter()
            .map(|f| ScoredFunction {
                function_id: f.function_id.clone(),
                score: forest.anomaly_score(&cold_start_features(f)),
            })
            .collect();
        ranked.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap());
        ColdStartResult {
            route: ColdStartRoute::Anomaly,
            ranked,
        }
    };

    // Low-label-density gate, evaluated before the Gini branch. Always uses
    // function-level (blame-based) labels regardless of `cfg.blame_labels` — the
    // file-level path inflates pos_rate on repos where one fix commit touches a
    // file with many functions (e.g. measured 0.751 vs true 0.133 on
    // apache__spark in the research corpus), which would prevent this gate from
    // ever firing on the exact repos it was built for.
    if let Ok(fix_funcs) = collect_fix_functions(
        snapshot,
        repo_root,
        cfg.label_window_days,
        cfg.label_before.as_deref(),
    ) {
        let n_pos = fix_funcs.len();
        if n_pos > 0 {
            let pos_rate = n_pos as f64 / snapshot.functions.len() as f64;
            let label_entropy = binary_entropy(pos_rate);
            if (LOWLABEL_POS_RATE_MIN..LOWLABEL_POS_RATE_MAX).contains(&pos_rate)
                && label_entropy > LOWLABEL_ENTROPY_MIN
            {
                return anomaly_route();
            }
        }
    }

    let gini = gini_coefficient(&commit_counts);
    let effective_low_gini = LOW_GINI - cfg.gini_dead_zone;

    if gini < effective_low_gini {
        return anomaly_route();
    }

    let mut ranked: Vec<ScoredFunction> = snapshot
        .functions
        .iter()
        .map(|f| ScoredFunction {
            function_id: f.function_id.clone(),
            score: f.activity_risk.unwrap_or(f.lrs),
        })
        .collect();
    ranked.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap());
    ColdStartResult {
        route: ColdStartRoute::Formula,
        ranked,
    }
}

// ── Unit tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── Feature names ─────────────────────────────────────────────────────────

    #[test]
    fn feature_names_count_matches_array() {
        assert_eq!(FEATURE_NAMES.len(), 9);
        assert!(
            !FEATURE_NAMES.contains(&"convention_bug_fix_count"),
            "convention_bug_fix_count ratchets the trained ranker — removed in model_version 6"
        );
    }

    #[test]
    fn no_leaky_windowed_features() {
        for name in FEATURE_NAMES {
            assert_ne!(name, "touch_count", "leaky feature still present");
            assert_ne!(
                name, "days_since_last_change",
                "leaky feature still present"
            );
            assert_ne!(name, "activity_risk", "leaky feature still present");
        }
        assert!(FEATURE_NAMES.contains(&"total_churn"));
    }

    // ── parse_hunk_old_start ──────────────────────────────────────────────────

    #[test]
    fn parse_hunk_simple() {
        assert_eq!(parse_hunk_old_start("-42,5 +50,3 @@"), Some(42));
    }

    #[test]
    fn parse_hunk_no_count() {
        assert_eq!(parse_hunk_old_start("-10 +10 @@"), Some(10));
    }

    #[test]
    fn parse_hunk_wrong_prefix() {
        assert_eq!(parse_hunk_old_start("+42,5 -50,3 @@"), None);
        assert_eq!(parse_hunk_old_start(""), None);
    }

    // ── nearest_function_above ────────────────────────────────────────────────

    #[test]
    fn nearest_exact_match() {
        let entries = vec![
            (1u32, "a".to_string()),
            (10u32, "b".to_string()),
            (20u32, "c".to_string()),
        ];
        assert_eq!(nearest_function_above(&entries, 10), Some(10));
    }

    #[test]
    fn nearest_between_funcs() {
        let entries = vec![
            (1u32, "a".to_string()),
            (10u32, "b".to_string()),
            (20u32, "c".to_string()),
        ];
        assert_eq!(nearest_function_above(&entries, 15), Some(10));
    }

    #[test]
    fn nearest_before_first_func() {
        let entries = vec![(10u32, "a".to_string())];
        assert_eq!(nearest_function_above(&entries, 5), None);
    }

    #[test]
    fn nearest_empty_entries() {
        assert_eq!(nearest_function_above(&[], 42), None);
    }

    #[test]
    fn nearest_after_last_func() {
        let entries = vec![
            (1u32, "a".to_string()),
            (10u32, "b".to_string()),
            (50u32, "c".to_string()),
        ];
        assert_eq!(nearest_function_above(&entries, 999), Some(50));
    }

    // ── cold-start routing ────────────────────────────────────────────

    #[test]
    fn gini_uniform_distribution_is_zero() {
        assert_eq!(gini_coefficient(&[1.0, 1.0, 1.0, 1.0]), 0.0);
    }

    #[test]
    fn gini_single_dominant_value_matches_hand_computation() {
        let g = gini_coefficient(&[0.0, 0.0, 0.0, 10.0]);
        assert!((g - 0.75).abs() < 1e-9, "got {g}");
    }

    #[test]
    fn gini_ascending_series_matches_hand_computation() {
        let g = gini_coefficient(&[1.0, 2.0, 3.0, 4.0]);
        assert!((g - 0.25).abs() < 1e-9, "got {g}");
    }

    #[test]
    fn gini_empty_is_zero() {
        assert_eq!(gini_coefficient(&[]), 0.0);
    }

    fn make_snapshot_with_commit_counts(counts: &[u32]) -> Snapshot {
        use crate::language::Language;
        use crate::report::MetricsReport;
        use crate::risk::RiskBand;
        use crate::snapshot::{AnalysisInfo, CommitInfo, FunctionSnapshot};

        let functions = counts
            .iter()
            .enumerate()
            .map(|(i, &cc)| FunctionSnapshot {
                function_id: format!("f{i}"),
                file: format!("src/f{i}.rs"),
                line: 1,
                language: Language::Rust,
                metrics: MetricsReport {
                    cc: 1,
                    nd: 0,
                    fo: 0,
                    ns: 0,
                    loc: 10,
                    missing_docstring: false,
                },
                lrs: (i as f64) / (counts.len() as f64),
                band: RiskBand::Low,
                suppression_reason: None,
                churn: None,
                touch_count: None,
                days_since_last_change: None,
                callgraph: None,
                activity_risk: Some((i as f64) / (counts.len() as f64)),
                risk_factors: None,
                tier: None,
                subsystem: None,
                authors_90d: Some(1),
                directed_coupling: None,
                convention_bug_fix_count: None,
                burst_score: Some(1.0),
                commit_count: Some(cc),
                author_count: Some(1),
                author_entropy: Some(0.0),
                isolation_rate: Some(0.5),
                age_days: Some(30.0),
                last_touch_days: Some(1.0),
                newcomer_rate: None,
                explanation: None,
            })
            .collect();

        Snapshot {
            schema_version: 1,
            commit: CommitInfo {
                sha: "test".into(),
                parents: vec![],
                timestamp: 0,
                branch: None,
                message: None,
                author: None,
                is_fix_commit: None,
                is_revert_commit: None,
                ticket_ids: vec![],
            },
            analysis: AnalysisInfo {
                scope: "test".into(),
                tool_version: "0.0.0".into(),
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

    #[test]
    fn cold_start_uniform_prior_when_no_file_stands_out() {
        // Flat distribution: top-decile share = 0.10 < 0.20 guard.
        let counts = vec![1u32; 20];
        let snap = make_snapshot_with_commit_counts(&counts);
        let dir = tempfile::tempdir().expect("tempdir");
        let result = cold_start_rank(&snap, dir.path(), &TrainConfig::default());
        assert_eq!(result.route, ColdStartRoute::UniformPrior);
        assert!(result.ranked.is_empty());
    }

    #[test]
    fn cold_start_formula_route_ranks_by_activity_risk() {
        // One dominant file: gini ≈ 0.56 (>= HIGH_GINI's neighborhood), top-decile
        // share ≈ 0.63 (passes the guard).
        let mut counts = vec![1u32; 20];
        counts[0] = 30;
        let snap = make_snapshot_with_commit_counts(&counts);
        let dir = tempfile::tempdir().expect("tempdir");
        let result = cold_start_rank(&snap, dir.path(), &TrainConfig::default());
        assert_eq!(result.route, ColdStartRoute::Formula);
        assert_eq!(result.ranked.len(), 20);
        // Ranked descending by activity_risk (lrs proxy: i/20, so f19 has the highest).
        assert_eq!(result.ranked[0].function_id, "f19");
        for w in result.ranked.windows(2) {
            assert!(w[0].score >= w[1].score);
        }
    }

    #[test]
    fn cold_start_anomaly_route_when_gini_below_low_threshold() {
        // Low-concentration distribution (gini ≈ 0.31 < LOW_GINI) with top-decile
        // share ≈ 0.41 (passes the guard) — routes to Anomaly.
        let mut counts = vec![2u32; 30];
        counts[0] = 15;
        counts[1] = 12;
        counts[2] = 10;
        let snap = make_snapshot_with_commit_counts(&counts);
        let dir = tempfile::tempdir().expect("tempdir");
        let result = cold_start_rank(&snap, dir.path(), &TrainConfig::default());
        assert_eq!(result.route, ColdStartRoute::Anomaly);
        assert_eq!(result.ranked.len(), 30);
        for w in result.ranked.windows(2) {
            assert!(w[0].score >= w[1].score);
        }
    }

    #[test]
    fn cold_start_regression_boundaries_unchanged_with_zero_dead_zone() {
        // gini ≈ 0.518, just under LOW_GINI (0.55) — with the default (0.0) dead
        // zone this must still route to Anomaly exactly as before the hysteresis
        // change (LOW_GINI/HIGH_GINI values themselves are untouched by this issue).
        let mut counts = vec![1u32; 19];
        counts.push(25);
        let snap = make_snapshot_with_commit_counts(&counts);
        let gini = gini_coefficient(&counts.iter().map(|&c| c as f64).collect::<Vec<_>>());
        assert!(
            gini < LOW_GINI && gini > LOW_GINI - 0.05,
            "test fixture gini {gini} out of expected range"
        );

        let dir = tempfile::tempdir().expect("tempdir");
        let result = cold_start_rank(&snap, dir.path(), &TrainConfig::default());
        assert_eq!(result.route, ColdStartRoute::Anomaly);
    }

    #[test]
    fn cold_start_dead_zone_routes_boundary_gini_to_formula() {
        // Same fixture as above (gini ≈ 0.518, just under LOW_GINI), but with a
        // dead zone wide enough to pull the effective Anomaly threshold below the
        // fixture's gini — the boundary value should now route to Formula instead
        // of flipping to Anomaly.
        let mut counts = vec![1u32; 19];
        counts.push(25);
        let snap = make_snapshot_with_commit_counts(&counts);
        let gini = gini_coefficient(&counts.iter().map(|&c| c as f64).collect::<Vec<_>>());
        let dead_zone = (LOW_GINI - gini) + 0.01;

        let dir = tempfile::tempdir().expect("tempdir");
        let cfg = TrainConfig {
            gini_dead_zone: dead_zone,
            ..Default::default()
        };
        let result = cold_start_rank(&snap, dir.path(), &cfg);
        assert_eq!(result.route, ColdStartRoute::Formula);
    }

    #[test]
    fn cold_start_high_gini_route_unaffected_by_dead_zone() {
        // gini ≈ 0.56, already >= LOW_GINI — a dead zone only shrinks the Anomaly
        // region below LOW_GINI, so this must remain Formula regardless.
        let mut counts = vec![1u32; 20];
        counts[0] = 30;
        let snap = make_snapshot_with_commit_counts(&counts);
        let dir = tempfile::tempdir().expect("tempdir");
        let cfg = TrainConfig {
            gini_dead_zone: 0.1,
            ..Default::default()
        };
        let result = cold_start_rank(&snap, dir.path(), &cfg);
        assert_eq!(result.route, ColdStartRoute::Formula);
    }

    #[test]
    fn cold_start_empty_snapshot_is_uniform_prior_and_does_not_panic() {
        let snap = make_snapshot_with_commit_counts(&[]);
        let dir = tempfile::tempdir().expect("tempdir");
        let result = cold_start_rank(&snap, dir.path(), &TrainConfig::default());
        assert_eq!(result.route, ColdStartRoute::UniformPrior);
        assert!(result.ranked.is_empty());
    }

    #[test]
    fn cold_start_features_never_panics_on_none_fields() {
        use crate::language::Language;
        use crate::report::MetricsReport;
        use crate::risk::RiskBand;
        use crate::snapshot::FunctionSnapshot;

        let func = FunctionSnapshot {
            function_id: "f0".into(),
            file: "src/f0.rs".into(),
            line: 1,
            language: Language::Rust,
            metrics: MetricsReport {
                cc: 1,
                nd: 0,
                fo: 0,
                ns: 0,
                loc: 10,
                missing_docstring: false,
            },
            lrs: 0.0,
            band: RiskBand::Low,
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
        };
        assert_eq!(cold_start_features(&func), [0.0; 8]);
    }
}

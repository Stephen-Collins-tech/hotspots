//! Ranks a repository's source files by how often they change, how recently
//! they changed and how big they are.

use crate::git::Repo;
use anyhow::Result;
use globset::GlobSet;
use serde::Serialize;

const DAY: i64 = 24 * 60 * 60;
/// Window for counting commits.
const COMMIT_DAYS: i64 = 365;
/// How far back to look for a file's last change; older files are treated alike.
const HISTORY_DAYS: i64 = 3 * 365;

/// Extensions treated as source code.
const SOURCE_EXTENSIONS: &[&str] = &[
    "asm", "astro", "bash", "c", "cc", "cjs", "clj", "cljs", "cpp", "cr", "cs", "cts", "cxx",
    "dart", "erl", "ex", "exs", "fs", "go", "groovy", "h", "hh", "hpp", "hrl", "hs", "hxx", "java",
    "jl", "js", "jsx", "kt", "kts", "lua", "m", "mjs", "ml", "mli", "mm", "mts", "nim", "php",
    "pl", "pm", "ps1", "py", "pyx", "r", "rb", "rs", "s", "scala", "sh", "sol", "sql", "svelte",
    "swift", "ts", "tsx", "vb", "vue", "zig", "zsh",
];

/// Directories holding vendored or built code.
const SKIPPED_DIRS: &[&str] = &[
    "/node_modules/",
    "/vendor/",
    "/third_party/",
    "/thirdparty/",
    "/dist/",
    "/build/generated/",
    "/.yarn/",
];

const GENERATED_SUFFIXES: &[&str] = &[
    ".min.js",
    ".pb.go",
    ".pb.cc",
    ".pb.h",
    "_pb2.py",
    "_pb2_grpc.py",
    ".g.cs",
    ".g.dart",
];

#[derive(Debug, Serialize)]
pub struct RankedFile {
    pub path: String,
    pub score: f64,
    pub commits_last_year: u64,
    /// `None` if the file hasn't changed in the last three years.
    pub days_since_last_change: Option<i64>,
    pub lines: u64,
}

#[derive(Debug, Serialize)]
pub struct Ranking {
    pub commit: String,
    pub files: Vec<RankedFile>,
}

/// Each input saturates, so none can dominate; the constants are fixed, so a
/// file's score doesn't depend on the rest of the repository.
fn score(commits: u64, days: i64, lines: u64) -> f64 {
    let (c, d, l) = (commits as f64, days as f64, lines as f64);
    c / (c + 3.0) + 1.0 / (1.0 + d / 90.0) + l / (l + 200.0)
}

fn is_source(path: &str) -> bool {
    let path = format!("/{}", path.to_ascii_lowercase());
    let extension = path.rsplit('.').next().unwrap_or_default();
    SOURCE_EXTENSIONS.contains(&extension)
        && !SKIPPED_DIRS.iter().any(|d| path.contains(d))
        && !GENERATED_SUFFIXES.iter().any(|s| path.ends_with(s))
        && !path.contains(".generated.")
        && !path.contains("_generated.")
}

/// Ranks source files at `HEAD` under `prefix`, highest score first. Ages are
/// measured from `HEAD`'s commit time, so the same commit always ranks the same.
pub fn rank(repo: &Repo, prefix: &str, exclude: &GlobSet) -> Result<Ranking> {
    let (commit, now) = repo.head()?;
    let mut blobs = repo.blobs(&commit)?;
    blobs
        .retain(|b| b.path.starts_with(prefix) && is_source(&b.path) && !exclude.is_match(&b.path));
    let marked = repo.marked_generated(&blobs)?;
    blobs.retain(|b| !marked.contains(&b.path));

    let contents = repo.contents(&blobs)?;
    let activity = repo.activity(&commit, now - HISTORY_DAYS * DAY, now - COMMIT_DAYS * DAY)?;

    let mut files: Vec<RankedFile> = blobs
        .into_iter()
        .zip(contents)
        .filter(|(_, content)| !content.generated)
        .map(|(blob, content)| {
            let seen = activity.get(&blob.path);
            let commits = seen.map_or(0, |a| a.commits);
            let days = seen.map(|a| ((now - a.last_change) / DAY).max(0));
            RankedFile {
                score: score(commits, days.unwrap_or(HISTORY_DAYS), content.lines),
                path: blob.path,
                commits_last_year: commits,
                days_since_last_change: days,
                lines: content.lines,
            }
        })
        .collect();
    files.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.path.cmp(&b.path))
    });
    Ok(Ranking { commit, files })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn score_uses_fixed_constants() {
        // 3/6 + 1/2 + 200/400
        assert!((score(3, 90, 200) - 1.5).abs() < 1e-12);
        assert_eq!(score(0, 0, 0), 1.0);
    }

    #[test]
    fn source_filter() {
        for path in ["a.rs", "src/App.TSX", "distance/x.py", "build/x.js"] {
            assert!(is_source(path), "{path}");
        }
        for path in [
            "Cargo.lock",
            "README.md",
            "rs",
            "vendor/a.go",
            "web/node_modules/x/i.js",
            "app.min.js",
            "api/v1.pb.go",
            "x_pb2.py",
            "schema.generated.ts",
        ] {
            assert!(!is_source(path), "{path}");
        }
    }
}

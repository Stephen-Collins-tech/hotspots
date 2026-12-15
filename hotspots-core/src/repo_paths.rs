//! Repo-relative path helpers shared by analysis, gating, snapshots and training.

use std::path::Path;

/// Strip `repo_root` prefix from an absolute snapshot path to produce a
/// repo-relative key matching `git diff-tree` / `git log --name-only` output.
///
/// Handles three sources of mismatch:
/// - macOS `/tmp` → `/private/tmp` symlink: tries both canonical and raw prefix forms
/// - Snapshot path itself may be a symlink: canonicalises as a last resort
/// - `hotspots analyze .` stores paths with a leading `./` component: strips it
pub fn make_rel(path: &str, prefix_can: &str, prefix_raw: &str) -> String {
    let p = path.replace('\\', "/");
    let rel = if let Some(r) = p.strip_prefix(prefix_can) {
        r.to_string()
    } else if let Some(r) = p.strip_prefix(prefix_raw) {
        r.to_string()
    } else if let Some(r) = Path::new(&p).canonicalize().ok().and_then(|cp| {
        cp.to_str()
            .and_then(|s| s.strip_prefix(prefix_can))
            .map(str::to_string)
    }) {
        r
    } else {
        return p;
    };
    rel.strip_prefix("./").unwrap_or(&rel).to_string()
}

/// Build the canonical and raw prefix strings for a repo root.
pub fn repo_prefixes(repo_root: &Path) -> (String, String) {
    let canonical = repo_root
        .canonicalize()
        .unwrap_or_else(|_| repo_root.to_path_buf());
    let prefix_can = format!(
        "{}/",
        canonical.to_str().unwrap_or("").trim_end_matches('/')
    );
    let prefix_raw = repo_root
        .to_str()
        .map(|s| format!("{}/", s.trim_end_matches('/')))
        .unwrap_or_default();
    (prefix_can, prefix_raw)
}

/// Strip `repo_root` from `file`, returning the remainder with `/` separators,
/// or `None` if `file` does not start with `repo_root`.
pub(crate) fn strip_repo_root(file: &str, repo_root: &Path) -> Option<String> {
    Path::new(file)
        .strip_prefix(repo_root)
        .ok()
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
}

/// Normalize a file path relative to `repo_root`.
///
/// Paths under `repo_root` are stripped; relative paths are returned unchanged;
/// absolute paths outside `repo_root` return `None` so callers can filter them out.
pub(crate) fn normalize_path_relative_to_repo(file: &str, repo_root: &Path) -> Option<String> {
    strip_repo_root(file, repo_root).or_else(|| {
        if Path::new(file).is_absolute() {
            None
        } else {
            Some(file.to_string())
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_repo_root_strips_prefix() {
        let root = Path::new("/repo");
        assert_eq!(
            strip_repo_root("/repo/src/a.rs", root).as_deref(),
            Some("src/a.rs")
        );
        assert_eq!(strip_repo_root("/other/a.rs", root), None);
        assert_eq!(strip_repo_root("src/a.rs", root), None);
    }

    #[test]
    fn normalize_keeps_relative_and_drops_outside_absolute() {
        let root = Path::new("/repo");
        assert_eq!(
            normalize_path_relative_to_repo("/repo/src/a.rs", root).as_deref(),
            Some("src/a.rs")
        );
        assert_eq!(
            normalize_path_relative_to_repo("src/a.rs", root).as_deref(),
            Some("src/a.rs")
        );
        assert_eq!(
            normalize_path_relative_to_repo("./src/a.rs", root).as_deref(),
            Some("./src/a.rs")
        );
        assert_eq!(normalize_path_relative_to_repo("/other/a.rs", root), None);
    }
}

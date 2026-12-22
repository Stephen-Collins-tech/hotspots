//! Advance notice that v7 removes most of what v6 does. Goes to stderr, so it can't change
//! stdout or the exit code.

use crate::user_dirs;
use std::path::Path;
use std::time::{Duration, SystemTime};

const NOTICE: &str = "\
note: hotspots v7 will only rank files. It removes `analyze`, `diff`, function-level analysis,
      the CI policy gate, HTML/SARIF output, the GitHub Action and the MCP server.
      Need any of these? Pin v6 and tell me what you use: https://docs.hotspots.dev/v7
      (hide this: HOTSPOTS_NO_V7_NOTICE=1)";

const MARKER_FILE: &str = "v7-notice-shown";
const REPEAT_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// Prints the notice at most once a day per user. CI runners usually start with an empty home
/// directory, so there it shows in every job, which is where an unpinned v7 would break things.
pub(crate) fn maybe_print() {
    if std::env::var_os("HOTSPOTS_NO_V7_NOTICE").is_some_and(|v| !v.is_empty()) {
        return;
    }
    let marker = user_dirs::state_file(MARKER_FILE);
    if marker.as_deref().is_some_and(shown_recently) {
        return;
    }
    eprintln!("{NOTICE}\n");
    if let Some(marker) = marker {
        if let Some(parent) = marker.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(marker, "");
    }
}

fn shown_recently(marker: &Path) -> bool {
    std::fs::metadata(marker)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < REPEAT_AFTER)
}

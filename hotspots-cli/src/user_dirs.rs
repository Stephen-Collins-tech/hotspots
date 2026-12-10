//! Where hotspots keeps its own per-user state (install id, one-time notice markers).
//!
//! This is separate from the project-level `.hotspots/` directory (reports, snapshots),
//! which always lives inside the analyzed repo.
//!
//! Locations, in order of precedence:
//! 1. `$HOTSPOTS_HOME` (any platform; useful for CI, containers and read-only home dirs)
//! 2. Linux: `$XDG_STATE_HOME/hotspots`, else `~/.local/state/hotspots`
//! 3. macOS: `~/Library/Application Support/hotspots`
//! 4. Windows: `%LOCALAPPDATA%\hotspots`
//!
//! Files from the legacy `~/.hotspots/` directory are copied over on first use (never
//! deleted), so an existing install id survives the move.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Platform {
    Linux,
    MacOs,
    Windows,
}

fn current_platform() -> Platform {
    if cfg!(target_os = "macos") {
        Platform::MacOs
    } else if cfg!(windows) {
        Platform::Windows
    } else {
        Platform::Linux
    }
}

fn env_get(k: &str) -> Option<String> {
    std::env::var(k).ok()
}

fn nonempty(get: &dyn Fn(&str) -> Option<String>, key: &str) -> Option<PathBuf> {
    get(key).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn home(get: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    nonempty(get, "HOME").or_else(|| nonempty(get, "USERPROFILE"))
}

fn state_dir_for(os: Platform, get: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    if let Some(dir) = nonempty(get, "HOTSPOTS_HOME") {
        return Some(dir);
    }
    match os {
        Platform::Linux => nonempty(get, "XDG_STATE_HOME")
            // The XDG spec says relative values must be ignored.
            .filter(|p| p.is_absolute())
            .or_else(|| home(get).map(|h| h.join(".local").join("state")))
            .map(|d| d.join("hotspots")),
        Platform::MacOs => home(get).map(|h| {
            h.join("Library")
                .join("Application Support")
                .join("hotspots")
        }),
        Platform::Windows => nonempty(get, "LOCALAPPDATA")
            .or_else(|| home(get).map(|h| h.join("AppData").join("Local")))
            .map(|d| d.join("hotspots")),
    }
}

fn state_file_for(
    os: Platform,
    get: &dyn Fn(&str) -> Option<String>,
    name: &str,
) -> Option<PathBuf> {
    let path = state_dir_for(os, get)?.join(name);
    // An explicit HOTSPOTS_HOME is a deliberate fresh location: don't pull legacy files in.
    if !path.exists() && nonempty(get, "HOTSPOTS_HOME").is_none() {
        if let Some(legacy) = home(get).map(|h| h.join(".hotspots").join(name)) {
            migrate(&legacy, &path);
        }
    }
    Some(path)
}

/// Best-effort copy of a legacy file; failures are ignored (the caller just starts fresh).
fn migrate(legacy: &Path, new: &Path) {
    if !legacy.is_file() {
        return;
    }
    if let Some(parent) = new.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::copy(legacy, new);
}

/// Path of a state file (not created) inside the per-user state directory.
pub(crate) fn state_file(name: &str) -> Option<PathBuf> {
    state_file_for(current_platform(), &env_get, name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn linux_defaults_to_xdg_state_fallback() {
        let get = env(&[("HOME", "/home/a")]);
        assert_eq!(
            state_dir_for(Platform::Linux, &get),
            Some(PathBuf::from("/home/a/.local/state/hotspots"))
        );
    }

    #[test]
    fn linux_honors_absolute_xdg_state_home_only() {
        let get = env(&[("HOME", "/home/a"), ("XDG_STATE_HOME", "/x/state")]);
        assert_eq!(
            state_dir_for(Platform::Linux, &get),
            Some(PathBuf::from("/x/state/hotspots"))
        );
        let get = env(&[("HOME", "/home/a"), ("XDG_STATE_HOME", "relative/dir")]);
        assert_eq!(
            state_dir_for(Platform::Linux, &get),
            Some(PathBuf::from("/home/a/.local/state/hotspots"))
        );
    }

    #[test]
    fn macos_uses_application_support() {
        let get = env(&[("HOME", "/Users/a")]);
        assert_eq!(
            state_dir_for(Platform::MacOs, &get),
            Some(PathBuf::from(
                "/Users/a/Library/Application Support/hotspots"
            ))
        );
    }

    #[test]
    fn windows_prefers_localappdata_then_profile() {
        let get = env(&[("LOCALAPPDATA", "C:\\L"), ("USERPROFILE", "C:\\U")]);
        assert_eq!(
            state_dir_for(Platform::Windows, &get),
            Some(PathBuf::from("C:\\L").join("hotspots"))
        );
        let get = env(&[("USERPROFILE", "C:\\U")]);
        assert_eq!(
            state_dir_for(Platform::Windows, &get),
            Some(
                PathBuf::from("C:\\U")
                    .join("AppData")
                    .join("Local")
                    .join("hotspots")
            )
        );
    }

    #[test]
    fn hotspots_home_overrides_everywhere() {
        for os in [Platform::Linux, Platform::MacOs, Platform::Windows] {
            let get = env(&[("HOTSPOTS_HOME", "/custom"), ("HOME", "/home/a")]);
            assert_eq!(state_dir_for(os, &get), Some(PathBuf::from("/custom")));
        }
    }

    #[test]
    fn no_home_and_no_override_means_no_state() {
        assert_eq!(state_dir_for(Platform::Linux, &env(&[])), None);
        assert_eq!(state_dir_for(Platform::MacOs, &env(&[("HOME", "")])), None);
    }

    #[test]
    fn legacy_file_is_copied_not_moved() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_str().unwrap();
        let legacy = tmp.path().join(".hotspots");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("telemetry.json"), "{\"iid\":\"abc\"}").unwrap();

        let get = env(&[("HOME", home), ("XDG_STATE_HOME", "")]);
        let path = state_file_for(Platform::Linux, &get, "telemetry.json").unwrap();

        assert_eq!(
            path,
            tmp.path()
                .join(".local")
                .join("state")
                .join("hotspots")
                .join("telemetry.json")
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"iid\":\"abc\"}");
        assert!(legacy.join("telemetry.json").exists(), "legacy file kept");
    }

    #[test]
    fn existing_new_file_is_not_overwritten_by_legacy() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_str().unwrap();
        let legacy = tmp.path().join(".hotspots");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("telemetry.json"), "old").unwrap();
        let new_dir = tmp.path().join(".local").join("state").join("hotspots");
        std::fs::create_dir_all(&new_dir).unwrap();
        std::fs::write(new_dir.join("telemetry.json"), "new").unwrap();

        let get = env(&[("HOME", home)]);
        let path = state_file_for(Platform::Linux, &get, "telemetry.json").unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "new");
    }

    #[test]
    fn hotspots_home_skips_legacy_migration() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_str().unwrap();
        let legacy = tmp.path().join(".hotspots");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("telemetry.json"), "old").unwrap();
        let custom = tmp.path().join("custom");

        let get = env(&[("HOME", home), ("HOTSPOTS_HOME", custom.to_str().unwrap())]);
        let path = state_file_for(Platform::Linux, &get, "telemetry.json").unwrap();
        assert!(!path.exists());
    }
}

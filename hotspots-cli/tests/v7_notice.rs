use std::path::Path;
use std::process::{Command, Output};
use std::time::{Duration, SystemTime};

fn run(home: &Path, args: &[&str], hide: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hotspots"))
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env("HOTSPOTS_HOME", home)
        .env("HOTSPOTS_NO_V7_NOTICE", hide)
        .env_remove("HOTSPOTS_TELEMETRY")
        .output()
        .unwrap()
}

/// JSON output needs a repository with a commit.
fn commit_all(dir: &Path) {
    for args in [
        &["init", "-q"][..],
        &["add", "a.ts"],
        &["commit", "-qm", "test"],
    ] {
        let status = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath="])
            .args(args)
            .current_dir(dir)
            .env_remove("GIT_DIR")
            .env_remove("GIT_INDEX_FILE")
            .status()
            .unwrap();
        assert!(status.success(), "{args:?}");
    }
}

fn has_notice(out: &Output) -> bool {
    String::from_utf8_lossy(&out.stderr).contains("https://docs.hotspots.dev/v7")
}

#[test]
fn shows_once_a_day_and_leaves_output_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let source = tmp.path().join("a.ts");
    std::fs::write(
        &source,
        "function f(x) { if (x) { return 1; } return 2; }\n",
    )
    .unwrap();
    commit_all(tmp.path());
    let source = source.to_str().unwrap();
    let args = ["analyze", source, "--format", "json", "--no-persist"];

    let first = run(&home, &args, "");
    let second = run(&home, &args, "");
    assert!(has_notice(&first), "{first:?}");
    assert!(!has_notice(&second), "{second:?}");
    assert!(!first.stdout.is_empty());
    assert_eq!(first.stdout, second.stdout);
    assert_eq!(first.status.code(), second.status.code());

    let yesterday = SystemTime::now() - Duration::from_secs(25 * 60 * 60);
    let marker = std::fs::File::options()
        .write(true)
        .open(home.join("v7-notice-shown"))
        .unwrap();
    marker.set_modified(yesterday).unwrap();
    assert!(has_notice(&run(&home, &args, "")));
}

#[test]
fn can_be_hidden() {
    let tmp = tempfile::tempdir().unwrap();
    let missing = tmp.path().join("missing");
    let args = ["analyze", missing.to_str().unwrap()];
    assert!(!has_notice(&run(tmp.path(), &args, "1")));
    assert!(has_notice(&run(tmp.path(), &args, "")));
}

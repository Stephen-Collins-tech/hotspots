//! Thin wrappers around the `git` binary. Everything is read from `HEAD`, so
//! uncommitted changes never affect the ranking.

use anyhow::{bail, Context, Result};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub struct Blob {
    pub path: String,
    pub oid: String,
}

/// What a file's content tells us: its line count and whether its header says
/// it was generated.
pub struct Content {
    pub lines: u64,
    pub generated: bool,
}

/// Commit activity for one file.
#[derive(Clone, Copy, Default)]
pub struct Activity {
    pub commits: u64,
    pub last_change: i64,
}

pub struct Repo {
    root: PathBuf,
}

/// How much of a file to search for a "generated" marker.
const HEADER_BYTES: usize = 1000;

impl Repo {
    /// Opens the repository containing `dir`, returning it with `dir`'s path
    /// inside it (empty at the root, otherwise ending in `/`).
    pub fn open(dir: &Path) -> Result<(Self, String)> {
        let at = Repo { root: dir.into() };
        let prefix = at.text(&["rev-parse", "--show-prefix"])?;
        let up = at.text(&["rev-parse", "--show-cdup"])?;
        let repo = Repo {
            root: dir.join(up.trim_end_matches('\n')),
        };
        Ok((repo, prefix.trim_end_matches('\n').to_string()))
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new("git");
        cmd.arg("-C").arg(&self.root);
        // Read .gitattributes from HEAD too; git versions without support ignore this.
        cmd.env("GIT_ATTR_SOURCE", "HEAD");
        cmd
    }

    fn output(&self, args: &[&str]) -> Result<Vec<u8>> {
        let out = self
            .command()
            .args(args)
            .output()
            .context("could not run git; is it installed?")?;
        if !out.status.success() {
            bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(out.stdout)
    }

    fn text(&self, args: &[&str]) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.output(args)?).into_owned())
    }

    /// Runs git with `input` on stdin, handing its stdout to `read`.
    fn pipe<T>(
        &self,
        args: &[&str],
        input: Vec<u8>,
        read: impl FnOnce(&mut dyn BufRead) -> Result<T>,
    ) -> Result<T> {
        let mut child = self
            .command()
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut stdin = child.stdin.take().context("git stdin")?;
        let stdout = child.stdout.take().context("git stdout")?;
        // Write from another thread: git blocks once its stdout pipe fills.
        let writer = std::thread::spawn(move || stdin.write_all(&input));
        let result = read(&mut BufReader::with_capacity(1 << 16, stdout));
        let status = child.wait()?;
        let written = writer.join().expect("git stdin writer panicked");
        let value = result?;
        written?;
        if !status.success() {
            bail!("git {} failed", args[0]);
        }
        Ok(value)
    }

    /// HEAD's commit id and commit time.
    pub fn head(&self) -> Result<(String, i64)> {
        let out = self
            .text(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])
            .context("the repository has no commits yet")?;
        let id = out.trim().to_string();
        let time = self.text(&[
            "-c",
            "log.showSignature=false",
            "show",
            "-s",
            "--format=%ct",
            &id,
        ])?;
        Ok((id, time.trim().parse().context("unexpected commit time")?))
    }

    pub fn is_shallow(&self) -> Result<bool> {
        Ok(self.text(&["rev-parse", "--is-shallow-repository"])?.trim() == "true")
    }

    /// Regular files at `rev` (no symlinks or submodules).
    pub fn blobs(&self, rev: &str) -> Result<Vec<Blob>> {
        let out = self.output(&["ls-tree", "-r", "-z", "--full-tree", rev])?;
        let mut blobs = Vec::new();
        for entry in out.split(|&b| b == 0) {
            let entry = String::from_utf8_lossy(entry);
            let Some((meta, path)) = entry.split_once('\t') else {
                continue;
            };
            let mut meta = meta.split(' ');
            if let (Some("100644" | "100755" | "100664"), Some("blob"), Some(oid)) =
                (meta.next(), meta.next(), meta.next())
            {
                blobs.push(Blob {
                    path: path.to_string(),
                    oid: oid.to_string(),
                });
            }
        }
        Ok(blobs)
    }

    /// Paths marked `linguist-generated` or `linguist-vendored` in `.gitattributes`.
    pub fn marked_generated(&self, blobs: &[Blob]) -> Result<HashSet<String>> {
        let input = blobs.iter().flat_map(|b| [b.path.as_bytes(), b"\0"]);
        let args = [
            "check-attr",
            "-z",
            "--stdin",
            "linguist-generated",
            "linguist-vendored",
        ];
        let out = self.pipe(&args, input.flatten().copied().collect(), |r| {
            let mut buf = Vec::new();
            r.read_to_end(&mut buf)?;
            Ok(buf)
        })?;
        let fields: Vec<_> = out.split(|&b| b == 0).collect();
        Ok(fields
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|f| matches!(f[2], b"set" | b"true"))
            .map(|f| String::from_utf8_lossy(f[0]).into_owned())
            .collect())
    }

    /// Reads each blob's content, in order, without holding files in memory.
    pub fn contents(&self, blobs: &[Blob]) -> Result<Vec<Content>> {
        let input = blobs.iter().flat_map(|b| [b.oid.as_bytes(), b"\n"]);
        let input = input.flatten().copied().collect();
        self.pipe(&["cat-file", "--batch"], input, |r| {
            blobs.iter().map(|b| read_blob(r, &b.path)).collect()
        })
    }

    /// Commit activity per path: commits since `commits_since` and the most
    /// recent change since `history_since`. Merge commits are not counted.
    pub fn activity(
        &self,
        rev: &str,
        history_since: i64,
        commits_since: i64,
    ) -> Result<HashMap<String, Activity>> {
        let since = format!("--since={history_since}");
        // Options override user config that would change the output.
        let args = [
            "-c",
            "log.showRoot=true",
            "-c",
            "log.showSignature=false",
            "log",
            "--no-merges",
            "--no-renames",
            "--no-relative",
            "--no-color",
            "--name-only",
            "-z",
            "--format=%x01%ct",
            &since,
            rev,
        ];
        self.pipe(&args, Vec::new(), |r| {
            let mut activity: HashMap<String, Activity> = HashMap::new();
            let mut time = 0i64;
            for token in r.split(0) {
                let token = token?;
                let token = token.strip_prefix(b"\n").unwrap_or(&token);
                if let Some(t) = token.strip_prefix(b"\x01") {
                    time = std::str::from_utf8(t)?.trim().parse()?;
                } else if !token.is_empty() {
                    let entry = activity
                        .entry(String::from_utf8_lossy(token).into_owned())
                        .or_default();
                    entry.last_change = entry.last_change.max(time);
                    entry.commits += u64::from(time >= commits_since);
                }
            }
            Ok(activity)
        })
    }
}

/// Reads one `cat-file --batch` record: a `<oid> <type> <size>` line, the
/// content, then a newline.
fn read_blob(r: &mut dyn BufRead, path: &str) -> Result<Content> {
    let mut header = String::new();
    r.read_line(&mut header)?;
    let size: u64 = header
        .split(' ')
        .nth(2)
        .and_then(|s| s.trim().parse().ok())
        .with_context(|| format!("git could not read {path}"))?;

    let mut body = r.take(size);
    let mut head = Vec::with_capacity(HEADER_BYTES);
    let (mut newlines, mut last) = (0u64, b'\n');
    loop {
        let chunk = body.fill_buf()?;
        let Some(&end) = chunk.last() else { break };
        let want = HEADER_BYTES.saturating_sub(head.len()).min(chunk.len());
        head.extend_from_slice(&chunk[..want]);
        newlines += chunk.iter().filter(|&&b| b == b'\n').count() as u64;
        last = end;
        let used = chunk.len();
        body.consume(used);
    }
    if body.limit() != 0 {
        bail!("git stopped while reading {path}");
    }
    r.read_exact(&mut [0u8])?;

    let head = String::from_utf8_lossy(&head).to_ascii_lowercase();
    Ok(Content {
        lines: newlines + u64::from(last != b'\n'),
        generated: ["@generated", "do not edit", "code generated by"]
            .iter()
            .any(|m| head.contains(m)),
    })
}

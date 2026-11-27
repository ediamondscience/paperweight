//! Everything the builder asks git, via the system `git` binary (DECISIONS #6).

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub struct Git {
    repo: PathBuf,
}

#[derive(Debug)]
pub enum GitError {
    /// `git` couldn't be started at all (usually: not installed).
    Spawn(io::Error),
    Failed { command: String, stderr: String },
    BadOutput { command: String, detail: String },
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GitError::Spawn(err) => write!(f, "can't run git ({err}); is it installed?"),
            GitError::Failed { command, stderr } => write!(f, "`git {command}` failed: {stderr}"),
            GitError::BadOutput { command, detail } => {
                write!(f, "unexpected output from `git {command}`: {detail}")
            }
        }
    }
}

impl std::error::Error for GitError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Symlink,
    Submodule,
}

/// One file tracked at `HEAD`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub kind: EntryKind,
    /// The blob hash: identical contents have identical hashes.
    pub object: String,
    /// Path from the repo root, `/`-separated.
    pub path: String,
}

/// A point in time, pre-formatted the ways the builder needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    pub unix: i64,
    /// Strict ISO 8601, for `<time datetime>`.
    pub iso: String,
    /// RFC 2822, for RSS `<pubDate>`.
    pub rfc2822: String,
}

impl Stamp {
    /// `YYYY-MM-DD`, as shown on pages.
    pub fn date(&self) -> &str {
        self.iso.get(..10).unwrap_or(&self.iso)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dates {
    pub published: Stamp,
    pub edited: Stamp,
}

impl Git {
    pub fn new(repo: impl Into<PathBuf>) -> Self {
        Self { repo: repo.into() }
    }

    fn run(&self, args: &[&str]) -> Result<Vec<u8>, GitError> {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.repo)
            .args(args)
            // Never sit waiting for a password on a timer.
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .output()
            .map_err(GitError::Spawn)?;
        if !output.status.success() {
            return Err(GitError::Failed {
                command: args.join(" "),
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
            });
        }
        Ok(output.stdout)
    }

    /// Fetches and moves the clone to exactly match its upstream branch. Force-pushes
    /// are followed; local changes in the clone are discarded (it's paperweight's copy).
    pub fn update(&self) -> Result<(), GitError> {
        self.run(&["fetch", "--quiet", "--prune"])?;
        self.run(&["reset", "--quiet", "--hard", "@{upstream}"])?;
        Ok(())
    }

    pub fn head(&self) -> Result<String, GitError> {
        let out = self.run(&["rev-parse", "--verify", "HEAD"])?;
        Ok(String::from_utf8_lossy(&out).trim().to_string())
    }

    /// Every file tracked at `HEAD`.
    pub fn files(&self) -> Result<Vec<Entry>, GitError> {
        const ARGS: &[&str] = &["ls-tree", "-r", "-z", "--full-tree", "HEAD"];
        let out = self.run(ARGS)?;
        parse_ls_tree(&out).map_err(|detail| GitError::BadOutput { command: ARGS.join(" "), detail })
    }

    /// Published and last-edited author dates for every post folder under `posts/`,
    /// from a single walk of the history (DECISIONS #7).
    pub fn post_dates(&self) -> Result<HashMap<String, Dates>, GitError> {
        const ARGS: &[&str] = &["log", "--format=%x01%at %aI %aD", "--name-only", "-z", "--", "posts/"];
        let out = self.run(ARGS)?;
        parse_post_dates(&out).map_err(|detail| GitError::BadOutput { command: ARGS.join(" "), detail })
    }
}

/// Parses `git ls-tree -r -z` output: `<mode> <type> <object>\t<path>\0` per entry.
fn parse_ls_tree(out: &[u8]) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    for record in out.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let record = std::str::from_utf8(record)
            .map_err(|_| format!("non-UTF-8 path: {}", String::from_utf8_lossy(record)))?;
        let (meta, path) = record.split_once('\t').ok_or_else(|| format!("no tab in {record:?}"))?;
        let mut meta = meta.split(' ');
        let (Some(mode), Some(_type), Some(object)) = (meta.next(), meta.next(), meta.next()) else {
            return Err(format!("bad entry {record:?}"));
        };
        let kind = match mode {
            "120000" => EntryKind::Symlink,
            "160000" => EntryKind::Submodule,
            _ => EntryKind::File,
        };
        entries.push(Entry { kind, object: object.to_string(), path: path.to_string() });
    }
    Ok(entries)
}

/// Parses `git log --format=%x01... --name-only -z` output. Each commit is a `\x01`
/// header record followed by one record per changed path (the first prefixed by `\n`).
fn parse_post_dates(out: &[u8]) -> Result<HashMap<String, Dates>, String> {
    let mut dates: HashMap<String, Dates> = HashMap::new();
    let mut current: Option<Stamp> = None;
    for record in out.split(|b| *b == 0) {
        let record = String::from_utf8_lossy(record);
        if let Some(header) = record.strip_prefix('\u{1}') {
            let mut parts = header.splitn(3, ' ');
            let (Some(unix), Some(iso), Some(rfc2822)) = (parts.next(), parts.next(), parts.next()) else {
                return Err(format!("bad commit header {header:?}"));
            };
            let unix = unix.parse().map_err(|_| format!("bad timestamp {unix:?}"))?;
            current = Some(Stamp { unix, iso: iso.to_string(), rfc2822: rfc2822.to_string() });
            continue;
        }
        let path = record.trim_start_matches('\n');
        let Some(slug) = path.strip_prefix("posts/").and_then(|rest| rest.split_once('/')).map(|(slug, _)| slug)
        else {
            continue;
        };
        let Some(stamp) = &current else {
            return Err(format!("path {path:?} before any commit"));
        };
        match dates.get_mut(slug) {
            None => {
                dates.insert(slug.to_string(), Dates { published: stamp.clone(), edited: stamp.clone() });
            }
            // History order isn't author-date order (rebases, merges), so compare.
            Some(d) => {
                if stamp.unix < d.published.unix {
                    d.published = stamp.clone();
                }
                if stamp.unix > d.edited.unix {
                    d.edited = stamp.clone();
                }
            }
        }
    }
    Ok(dates)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ls_tree() {
        let out = b"100644 blob aaa\tposts/a b/index.md\x00120000 blob bbb\tposts/x/link\x00160000 commit ccc\tvendor/sub\x00";
        let entries = parse_ls_tree(out).unwrap();
        assert_eq!(
            entries,
            vec![
                Entry { kind: EntryKind::File, object: "aaa".into(), path: "posts/a b/index.md".into() },
                Entry { kind: EntryKind::Symlink, object: "bbb".into(), path: "posts/x/link".into() },
                Entry { kind: EntryKind::Submodule, object: "ccc".into(), path: "vendor/sub".into() },
            ]
        );
    }

    #[test]
    fn parses_post_dates() {
        // Newest commit first, as git prints it. Real output captured from git 2.53.
        let out = b"\x011769936400 2026-02-01T10:00:00+01:00 Sun, 1 Feb 2026 10:00:00 +0100\0\nposts/a b/index.md\0posts/c/index.md\0\x011767261600 2026-01-01T10:00:00Z Thu, 1 Jan 2026 10:00:00 +0000\0\nposts/a b/index.md\0";
        let dates = parse_post_dates(out).unwrap();
        let ab = &dates["a b"];
        assert_eq!(ab.published.unix, 1767261600);
        assert_eq!(ab.published.rfc2822, "Thu, 1 Jan 2026 10:00:00 +0000");
        assert_eq!(ab.edited.unix, 1769936400);
        assert_eq!(ab.edited.date(), "2026-02-01");
        assert_eq!(dates["c"].published, dates["c"].edited);
        assert_eq!(dates.len(), 2);
    }

    #[test]
    fn files_directly_in_posts_have_no_dates() {
        let out = b"\x011 2026-01-01T00:00:00Z Thu, 1 Jan 2026 00:00:00 +0000\0\nposts/stray.md\0";
        assert!(parse_post_dates(out).unwrap().is_empty());
    }

    #[test]
    fn author_dates_win_over_history_order() {
        // A rebase can put an older author date on a newer commit.
        let out = b"\x01100 1970-01-01T00:01:40Z a\0\nposts/p/index.md\0\x01200 1970-01-01T00:03:20Z b\0\nposts/p/index.md\0";
        let p = &parse_post_dates(out).unwrap()["p"];
        assert_eq!(p.published.unix, 100);
        assert_eq!(p.edited.unix, 200);
    }
}

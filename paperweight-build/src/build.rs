//! Turning the repo at `HEAD` into a fresh build directory, then swapping it in.
//!
//! ```text
//! <data>/builds/
//! ├── lock              held for the duration of a build
//! ├── state             what the current build was made from
//! ├── cache/<blob>/     rendered Markdown, keyed by the source file's git blob hash
//! └── <commit>-<time>/  build outputs; <data>/site points at the newest one
//! ```
//!
//! Markdown is parsed once per distinct file version and reused from the cache after
//! that. Files that haven't changed since the previous build are hard-linked from it
//! rather than copied. When `HEAD` hasn't moved, nothing happens at all.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use paperweight::config::{self, Config, ConfigError};
use paperweight::data_dir::DataDir;

use crate::feed;
use crate::git::{Dates, Entry, EntryKind, Git, GitError};
use crate::html::{self, Listing, Site};
use crate::links::{self, FeedBase};
use crate::markdown::{self, Rendered};

/// Bumping the version invalidates the render cache and forces a full rebuild, so any
/// change to the generated output must come with a version bump.
const VERSION: &str = env!("CARGO_PKG_VERSION");
const HOME_POSTS: usize = 10;
const FEED_POSTS: usize = 20;

#[derive(Debug)]
pub enum Outcome {
    /// `HEAD` hasn't changed since the current build.
    UpToDate { commit: String },
    /// Another build holds the lock.
    Busy,
    Built(Report),
}

#[derive(Debug)]
pub struct Report {
    pub commit: String,
    pub posts: usize,
    /// Markdown files parsed during this build.
    pub rendered: usize,
    /// Markdown files whose rendering came from the cache.
    pub cached: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug)]
pub enum BuildError {
    NoRepo(PathBuf),
    SiteNotSymlink(PathBuf),
    Git(GitError),
    Config(ConfigError),
    Io { action: &'static str, path: PathBuf, source: io::Error },
    /// The repo's contents can't be turned into a site as-is (e.g. two files would be
    /// written to the same place).
    Content(String),
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BuildError::NoRepo(path) => write!(
                f,
                "no git repo at {}; clone your posts repo there first (git clone <remote> {})",
                path.display(),
                path.display()
            ),
            BuildError::SiteNotSymlink(path) => write!(
                f,
                "{} exists but isn't a symlink; paperweight-build manages it. Move it out of the way and run again.",
                path.display()
            ),
            BuildError::Git(err) => write!(f, "{err}"),
            BuildError::Config(err) => write!(f, "{err}"),
            BuildError::Io { action, path, source } => write!(f, "can't {action} {}: {source}", path.display()),
            BuildError::Content(problem) => write!(f, "{problem}"),
        }
    }
}

impl std::error::Error for BuildError {}

impl From<GitError> for BuildError {
    fn from(err: GitError) -> Self {
        BuildError::Git(err)
    }
}

impl From<ConfigError> for BuildError {
    fn from(err: ConfigError) -> Self {
        BuildError::Config(err)
    }
}

fn io_err<'a>(action: &'static str, path: &'a Path) -> impl FnOnce(io::Error) -> BuildError + 'a {
    move |source| BuildError::Io { action, path: path.to_path_buf(), source }
}

/// What the timer runs: take the lock, update the clone from its upstream, build.
pub fn update_and_build(data: &DataDir) -> Result<Outcome, BuildError> {
    let repo = data.repo();
    if !repo.join(".git").exists() {
        return Err(BuildError::NoRepo(repo));
    }
    let builds = data.builds();
    fs::create_dir_all(&builds).map_err(io_err("create", &builds))?;
    let lock_path = builds.join("lock");
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .map_err(io_err("open", &lock_path))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(Outcome::Busy),
        Err(TryLockError::Error(err)) => return Err(io_err("lock", &lock_path)(err)),
    }
    let git = Git::new(repo);
    git.update()?;
    build(data, &git)
    // The lock is released when `lock` is dropped (or the process exits).
}

/// Builds whatever the clone has checked out at `HEAD`. Doesn't fetch or lock; see
/// [`update_and_build`].
pub fn build(data: &DataDir, git: &Git) -> Result<Outcome, BuildError> {
    let site_link = data.site();
    if let Ok(meta) = fs::symlink_metadata(&site_link)
        && !meta.file_type().is_symlink()
    {
        return Err(BuildError::SiteNotSymlink(site_link));
    }
    let builds = data.builds();
    fs::create_dir_all(&builds).map_err(io_err("create", &builds))?;

    let head = git.head()?;
    let state_path = builds.join("state");
    let previous = State::load(&state_path);
    let previous_dir = (!previous.build.is_empty()).then(|| builds.join(&previous.build));
    if previous.version == VERSION
        && previous.commit == head
        && fs::read_link(&site_link).ok() == Some(link_target(&previous.build))
        && previous_dir.as_ref().is_some_and(|dir| dir.is_dir())
    {
        return Ok(Outcome::UpToDate { commit: head });
    }

    let config = config::load(&data.config())?;
    let entries = git.files()?;
    let dates = git.post_dates()?;

    let name = build_name(&head);
    let out_dir = builds.join(&name);
    let reusable = previous_dir
        .filter(|dir| previous.version == VERSION && dir.is_dir())
        .map(|dir| (dir, previous.assets.clone()));
    let mut out = Output {
        root: out_dir.clone(),
        repo: fs::canonicalize(data.repo()).map_err(io_err("resolve", &data.repo()))?,
        previous: reusable,
        claimed: HashSet::new(),
        assets: BTreeMap::new(),
    };
    let mut cache = Cache { dir: builds.join("cache"), used: HashSet::new(), rendered: 0, hits: 0 };
    let mut warnings = Vec::new();

    let posts = match assemble(&config, &entries, &dates, &mut out, &mut cache, &mut warnings) {
        Ok(posts) => posts,
        Err(err) => {
            let _ = fs::remove_dir_all(&out_dir);
            return Err(err);
        }
    };

    swap(&builds, &site_link, &name)?;
    let state = State { version: VERSION.to_string(), commit: head.clone(), build: name.clone(), assets: out.assets };
    state.save(&state_path)?;
    collect_garbage(&builds, &[&name, &previous.build], &cache.used);

    Ok(Outcome::Built(Report { commit: head, posts, rendered: cache.rendered, cached: cache.hits, warnings }))
}

/// Which tracked files make up the site.
struct Plan<'a> {
    posts: BTreeMap<&'a str, Vec<&'a Entry>>,
    css: Vec<&'a Entry>,
    statics: Vec<&'a Entry>,
}

fn plan<'a>(entries: &'a [Entry], warnings: &mut Vec<String>) -> Plan<'a> {
    let mut plan = Plan { posts: BTreeMap::new(), css: Vec::new(), statics: Vec::new() };
    for entry in entries {
        // Dotfiles (.gitkeep, .DS_Store, ...) are never published; the server would
        // refuse to serve them anyway.
        if entry.path.split('/').any(|part| part.starts_with('.')) {
            continue;
        }
        let Some((top, rest)) = entry.path.split_once('/') else { continue };
        if !matches!(top, "posts" | "css" | "static") {
            continue;
        }
        match entry.kind {
            EntryKind::File => {}
            EntryKind::Symlink => {
                warnings.push(format!("skipped {}: symlinks are never published", entry.path));
                continue;
            }
            EntryKind::Submodule => {
                warnings.push(format!("skipped {}: submodules are not supported", entry.path));
                continue;
            }
        }
        match top {
            "posts" => match rest.split_once('/') {
                Some((slug, _)) => plan.posts.entry(slug).or_default().push(entry),
                None => warnings.push(format!("skipped {}: posts must be folders (posts/<name>/index.md)", entry.path)),
            },
            "css" => plan.css.push(entry),
            _ => plan.statics.push(entry),
        }
    }
    plan
}

/// A post's metadata, for the home page, post list and feed.
struct Post<'a> {
    slug: &'a str,
    title: String,
    summary: String,
    dates: &'a Dates,
    feed_body: String,
}

/// Writes the whole site into `out` and returns the number of posts.
fn assemble(
    config: &Config,
    entries: &[Entry],
    dates: &HashMap<String, Dates>,
    out: &mut Output,
    cache: &mut Cache,
    warnings: &mut Vec<String>,
) -> Result<usize, BuildError> {
    let plan = plan(entries, warnings);
    let site_url = config.url.trim_end_matches('/');

    // Every file in css/ is copied; the top-level .css files are linked from every page.
    let mut css_links = Vec::new();
    for entry in &plan.css {
        out.copy(&entry.path, entry)?;
        if entry.path.matches('/').count() == 1 && entry.path.to_ascii_lowercase().ends_with(".css") {
            css_links.push(entry.path.clone());
        }
    }
    css_links.sort();
    let site = Site { title: &config.title, css: &css_links };

    let mut posts = Vec::new();
    for (slug, files) in &plan.posts {
        let prefix = format!("posts/{slug}/");
        let find = |name: &str| files.iter().copied().find(|e| e.path[prefix.len()..] == *name);
        let index = match (find("index.md"), find("index.html")) {
            (Some(_), Some(_)) => {
                return Err(BuildError::Content(format!(
                    "{prefix} has both index.md and index.html; keep only one"
                )));
            }
            (Some(index), None) | (None, Some(index)) => index,
            (None, None) => {
                warnings.push(format!("skipped {prefix}: no index.md or index.html"));
                continue;
            }
        };
        let Some(post_dates) = dates.get(*slug) else {
            warnings.push(format!("skipped {prefix}: no commit history found"));
            continue;
        };

        let base = FeedBase { site: site_url.to_string(), dir: format!("{site_url}/{}", html::encode_path(&prefix)) };
        let post = if is_markdown(&index.path) {
            let rendered = cache.render(&out.source(&index.path), &index.object, Some(&base))?;
            let title = rendered.title.clone().unwrap_or_else(|| slug.to_string());
            let main = html::post_main(&title, post_dates, &rendered.body);
            out.write(&format!("{prefix}index.html"), &index.path, &html::page(&site, 2, Some(&title), &main))?;
            Post { slug, title, summary: rendered.summary, dates: post_dates, feed_body: rendered.feed_body.unwrap_or_default() }
        } else {
            out.copy(&index.path, index)?;
            let doc = read_lossy(&out.source(&index.path))?;
            Post {
                slug,
                title: html::html_title(&doc).unwrap_or_else(|| slug.to_string()),
                summary: html::html_summary(&doc),
                dates: post_dates,
                // Served as-is on the site; only the feed copy is rewritten (DECISIONS #26).
                feed_body: links::rewrite_html(html::html_body(&doc), false, Some(&base)),
            }
        };

        for entry in files.iter().filter(|e| e.path != index.path) {
            if is_markdown(&entry.path) {
                let rendered = cache.render(&out.source(&entry.path), &entry.object, None)?;
                let rel = html_path(&entry.path);
                let depth = rel.matches('/').count();
                let stem = rel.rsplit('/').next().unwrap_or(&rel).trim_end_matches(".html");
                let title = rendered.title.as_deref().unwrap_or(stem);
                let main = html::page_main(rendered.title.as_deref(), &rendered.body);
                out.write(&rel, &entry.path, &html::page(&site, depth, Some(title), &main))?;
            } else {
                out.copy(&entry.path, entry)?;
            }
        }
        posts.push(post);
    }

    posts.sort_by(|a, b| b.dates.published.unix.cmp(&a.dates.published.unix).then_with(|| a.slug.cmp(b.slug)));
    let listings: Vec<Listing> = posts
        .iter()
        .map(|p| Listing { slug: p.slug, title: &p.title, summary: &p.summary, dates: p.dates })
        .collect();
    let recent = &listings[..listings.len().min(HOME_POSTS)];
    let home = html::home_main(recent, listings.len() > recent.len());
    out.write("index.html", "the home page", &html::page(&site, 0, None, &home))?;
    let list = html::posts_main(&listings);
    out.write("posts/index.html", "the post list", &html::page(&site, 1, Some("All posts"), &list))?;
    let items: Vec<feed::Item> = posts
        .iter()
        .take(FEED_POSTS)
        .map(|p| feed::Item {
            title: &p.title,
            link: format!("{site_url}/posts/{}/", html::encode_path(p.slug)),
            pub_date: &p.dates.published.rfc2822,
            content: &p.feed_body,
        })
        .collect();
    out.write("feed.xml", "the feed", &feed::rss(&config.title, site_url, &items))?;

    // Last, so a clash with a generated page is reported against the static file.
    for entry in &plan.statics {
        out.copy(&entry.path["static/".len()..], entry)?;
    }
    Ok(posts.len())
}

/// Whether a repo file is Markdown. This works on file paths, not URLs: `?` and `#` are
/// ordinary characters in a file name.
fn is_markdown(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.len() > ".md".len() && file.to_ascii_lowercase().ends_with(".md")
}

/// Where a Markdown file's page is written: `a/notes.md` -> `a/notes.html`, and
/// `a/sub/index.md` -> `a/sub/index.html` (which a link to it, rewritten by
/// [`links::md_to_html`] to `a/sub/`, reaches).
fn html_path(md: &str) -> String {
    format!("{}.html", &md[..md.len() - ".md".len()])
}

fn read_lossy(path: &Path) -> Result<String, BuildError> {
    let bytes = fs::read(path).map_err(io_err("read", path))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The build directory being written.
struct Output {
    root: PathBuf,
    /// Canonical path of the repo's working tree.
    repo: PathBuf,
    /// The previous build's directory and its `output path -> blob` map, when its files
    /// can be hard-linked instead of copied.
    previous: Option<(PathBuf, BTreeMap<String, String>)>,
    claimed: HashSet<String>,
    /// `output path -> blob` for every file copied verbatim from the repo.
    assets: BTreeMap<String, String>,
}

impl Output {
    fn source(&self, repo_path: &str) -> PathBuf {
        self.repo.join(repo_path)
    }

    /// Reserves `rel` in the output, failing if something else already produced it.
    fn claim(&mut self, rel: &str, from: &str) -> Result<PathBuf, BuildError> {
        if !self.claimed.insert(rel.to_string()) {
            return Err(BuildError::Content(format!(
                "{from} would overwrite {rel}, which another file already produces"
            )));
        }
        let dest = self.root.join(rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(io_err("create", parent))?;
        }
        Ok(dest)
    }

    fn write(&mut self, rel: &str, from: &str, contents: &str) -> Result<(), BuildError> {
        let dest = self.claim(rel, from)?;
        fs::write(&dest, contents).map_err(io_err("write", &dest))
    }

    /// Copies a tracked file to `rel`, hard-linking it from the previous build when it
    /// hasn't changed.
    fn copy(&mut self, rel: &str, entry: &Entry) -> Result<(), BuildError> {
        let dest = self.claim(rel, &entry.path)?;
        self.assets.insert(rel.to_string(), entry.object.clone());
        if let Some((dir, blobs)) = &self.previous
            && blobs.get(rel) == Some(&entry.object)
            && fs::hard_link(dir.join(rel), &dest).is_ok()
        {
            return Ok(());
        }
        // Git says this is a regular file. Make sure the working tree agrees before
        // copying, so nothing can ever pull content from outside the repo into the site.
        let src = self.source(&entry.path);
        let regular = fs::symlink_metadata(&src).map_err(io_err("read", &src))?.file_type().is_file();
        let inside = fs::canonicalize(&src).is_ok_and(|real| real.starts_with(&self.repo));
        if !regular || !inside {
            return Err(BuildError::Content(format!(
                "{} isn't a regular file inside the repo's working tree",
                entry.path
            )));
        }
        fs::copy(&src, &dest).map_err(io_err("copy", &src))?;
        Ok(())
    }
}

/// Rendered Markdown, keyed by blob hash, so each version of a file is parsed once.
struct Cache {
    dir: PathBuf,
    used: HashSet<String>,
    rendered: usize,
    hits: usize,
}

impl Cache {
    fn render(&mut self, src: &Path, blob: &str, feed: Option<&FeedBase>) -> Result<Rendered, BuildError> {
        self.used.insert(blob.to_string());
        let entry = self.dir.join(blob);
        // The feed copy depends on where the post lives, so that's part of the key.
        let base = feed.map_or("", |b| b.dir.as_str());
        if let Some(hit) = load_cached(&entry, base, feed.is_some()) {
            self.hits += 1;
            return Ok(hit);
        }
        let rendered = markdown::render(&read_lossy(src)?, feed);
        // A cache that can't be written only costs a re-render next time.
        let _ = save_cached(&entry, base, &rendered);
        self.rendered += 1;
        Ok(rendered)
    }
}

fn load_cached(entry: &Path, base: &str, want_feed: bool) -> Option<Rendered> {
    let meta = fs::read_to_string(entry.join("meta")).ok()?;
    let mut version = None;
    let mut cached_base = None;
    let mut title = None;
    let mut summary = String::new();
    for line in meta.lines() {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        match key {
            "version" => version = Some(value),
            "base" => cached_base = Some(value),
            "title" => title = Some(value.to_string()),
            "summary" => summary = value.to_string(),
            _ => {}
        }
    }
    if version != Some(VERSION) || cached_base != Some(base) {
        return None;
    }
    let body = fs::read_to_string(entry.join("body.html")).ok()?;
    let feed_body = if want_feed { Some(fs::read_to_string(entry.join("feed.html")).ok()?) } else { None };
    Some(Rendered { title, summary, body, feed_body })
}

fn save_cached(entry: &Path, base: &str, rendered: &Rendered) -> io::Result<()> {
    let _ = fs::remove_dir_all(entry);
    fs::create_dir_all(entry)?;
    fs::write(entry.join("body.html"), &rendered.body)?;
    if let Some(feed_body) = &rendered.feed_body {
        fs::write(entry.join("feed.html"), feed_body)?;
    }
    // Written last: an entry without `meta` is incomplete and ignored.
    let mut meta = format!("version {VERSION}\nbase {base}\n");
    if let Some(title) = &rendered.title {
        meta.push_str(&format!("title {title}\n"));
    }
    meta.push_str(&format!("summary {}\n", rendered.summary));
    fs::write(entry.join("meta"), meta)
}

/// What the current build was made from.
#[derive(Debug, Default)]
struct State {
    version: String,
    commit: String,
    build: String,
    assets: BTreeMap<String, String>,
}

impl State {
    /// A missing or unreadable state file just means "no usable previous build".
    fn load(path: &Path) -> Self {
        let mut state = State::default();
        let Ok(text) = fs::read_to_string(path) else { return state };
        for line in text.lines() {
            let Some((key, value)) = line.split_once(' ') else { continue };
            match key {
                "paperweight-build" => state.version = value.to_string(),
                "commit" => state.commit = value.to_string(),
                "build" => state.build = value.to_string(),
                "asset" => {
                    if let Some((blob, rel)) = value.split_once(' ') {
                        state.assets.insert(rel.to_string(), blob.to_string());
                    }
                }
                _ => {}
            }
        }
        state
    }

    fn save(&self, path: &Path) -> Result<(), BuildError> {
        let mut text = format!("paperweight-build {}\ncommit {}\nbuild {}\n", self.version, self.commit, self.build);
        for (rel, blob) in &self.assets {
            // A path with a line break can't round-trip; it just won't be hard-linked.
            if !rel.contains(['\n', '\r']) {
                text.push_str(&format!("asset {blob} {rel}\n"));
            }
        }
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, text).map_err(io_err("write", &tmp))?;
        fs::rename(&tmp, path).map_err(io_err("replace", path))
    }
}

/// `<data>/site` points at `builds/<name>`, relative so the data directory can move.
fn link_target(name: &str) -> PathBuf {
    Path::new("builds").join(name)
}

fn build_name(head: &str) -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{}-{nanos}", &head[..head.len().min(12)])
}

/// Points `<data>/site` at the new build in one atomic rename, so the server sees
/// either the old site or the new one, never a mix.
fn swap(builds: &Path, site: &Path, name: &str) -> Result<(), BuildError> {
    let next = builds.join(".site-next");
    let _ = fs::remove_file(&next);
    std::os::unix::fs::symlink(link_target(name), &next).map_err(io_err("create symlink", &next))?;
    fs::rename(&next, site).map_err(io_err("replace", site))
}

/// Removes every build except `keep` (the new one, and the previous one in case the
/// server is mid-request on it) and cache entries this build didn't use.
fn collect_garbage(builds: &Path, keep: &[&str], used: &HashSet<String>) {
    if let Ok(dir) = fs::read_dir(builds) {
        for entry in dir.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            if is_dir && name != "cache" && !keep.contains(&name.as_ref()) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
    if let Ok(dir) = fs::read_dir(builds.join("cache")) {
        for entry in dir.flatten() {
            if !used.contains(entry.file_name().to_string_lossy().as_ref()) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

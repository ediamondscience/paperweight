//! End-to-end builder tests against real git repositories in temp directories.

use std::fs;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use paperweight::data_dir::DataDir;
use paperweight_build::build::{self, BuildError, Outcome, Report};
use paperweight_build::git::Git;

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("paperweight-bt-{label}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(fs::canonicalize(path).unwrap())
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Runs git in `dir` with a fixed identity and no user/system config.
fn git(dir: &Path, args: &[&str], date: &str) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_DATE", date)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// A data directory whose `repo/` is a fresh git repo.
struct Fixture {
    _tmp: TempDir,
    data: DataDir,
}

impl Fixture {
    fn new() -> Self {
        let tmp = TempDir::new("data");
        let data = DataDir::new(&tmp.0);
        fs::create_dir_all(data.repo()).unwrap();
        git(&data.repo(), &["init", "-q", "-b", "main"], "2026-01-01T00:00:00Z");
        Self { _tmp: tmp, data }
    }

    fn write(&self, rel: &str, contents: &str) {
        let path = self.data.repo().join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn remove(&self, rel: &str) {
        fs::remove_file(self.data.repo().join(rel)).unwrap();
    }

    fn commit(&self, date: &str) {
        git(&self.data.repo(), &["add", "-A"], date);
        git(&self.data.repo(), &["commit", "-q", "--allow-empty", "-m", "change"], date);
    }

    fn build(&self) -> Result<Outcome, BuildError> {
        build::build(&self.data, &Git::new(self.data.repo()))
    }

    fn built(&self) -> Report {
        match self.build() {
            Ok(Outcome::Built(report)) => report,
            other => panic!("expected a build, got {other:?}"),
        }
    }

    fn site(&self, rel: &str) -> String {
        fs::read_to_string(self.data.site().join(rel)).unwrap_or_else(|e| panic!("site/{rel}: {e}"))
    }

    /// Like `site`, but with UTC written as `Z`. Older git (Ubuntu 22.04's and 24.04's)
    /// prints `+00:00` instead; both are valid `<time datetime>` values.
    fn site_utc(&self, rel: &str) -> String {
        self.site(rel).replace("+00:00\"", "Z\"")
    }

    fn has(&self, rel: &str) -> bool {
        self.data.site().join(rel).exists()
    }

    fn build_dirs(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.data.builds())
            .unwrap()
            .flatten()
            .filter(|e| e.file_type().unwrap().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n != "cache")
            .collect();
        names.sort();
        names
    }
}

/// A small but complete blog.
fn blog() -> Fixture {
    let f = Fixture::new();
    f.write("paperweight.conf", "# my blog\nurl = https://blog.example.com/\ntitle = Test & Blog\n");
    f.write("README.md", "# not part of the site");
    f.write("css/style.css", "body { color: black }");
    f.write("css/fonts/a.woff2", "font");
    f.write(
        "posts/hello world/index.md",
        "# Hello, *world*\n\nThe first post.\n\n![a pic](pic.png)\n\n[other](../handmade/index.html) [notes](notes.md)\n",
    );
    f.write("posts/hello world/pic.png", "PNG");
    f.write("posts/hello world/notes.md", "# Notes\n\nSide notes.");
    f.write("posts/hello world/.DS_Store", "junk");
    f.write("static/robots.txt", "User-agent: *");
    f.commit("2026-01-10T09:00:00Z");
    f.write(
        "posts/handmade/index.html",
        "<!doctype html><html><head><title>Hand &amp; Made</title></head><body><p>Written by hand.</p></body></html>",
    );
    f.commit("2026-02-20T09:00:00Z");
    f
}

#[test]
fn builds_a_complete_site() {
    let f = blog();
    let report = f.built();
    assert_eq!(report.posts, 2);
    assert_eq!(report.rendered, 2); // index.md and notes.md
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert!(fs::symlink_metadata(f.data.site()).unwrap().file_type().is_symlink());

    let home = f.site("index.html");
    assert!(home.contains("<title>Test &amp; Blog</title>"), "{home}");
    assert!(home.contains("href=\"./css/style.css\""), "{home}");
    let newer = home.find("Hand &amp; Made").expect("handmade listed");
    let older = home.find("Hello, world").expect("hello listed");
    assert!(newer < older, "newest first:\n{home}");
    assert!(home.contains("<a href=\"posts/hello%20world/\">"), "{home}");
    assert!(home.contains("<p>The first post.</p>"), "{home}");
    assert!(home.contains("<a href=\"posts/hello%20world/\" aria-label=\"Read more: Hello, world\">Read more</a>"), "{home}");
    assert!(home.contains("<p>Written by hand.</p>"), "{home}");

    let post = f.site_utc("posts/hello world/index.html");
    assert!(post.contains("<title>Hello, world · Test &amp; Blog</title>"), "{post}");
    assert!(post.contains("<h1>Hello, world</h1>"), "{post}");
    assert!(post.contains("Published <time datetime=\"2026-01-10T09:00:00Z\">2026-01-10</time>"), "{post}");
    assert!(post.contains("href=\"../../css/style.css\""), "{post}");
    assert!(post.contains("<img src=\"pic.png\" alt=\"a pic\""), "{post}");
    assert!(post.contains("href=\"notes.html\""), "{post}");
    assert_eq!(f.site("posts/hello world/pic.png"), "PNG");

    let notes = f.site("posts/hello world/notes.html");
    assert!(notes.contains("<h1>Notes</h1>"), "{notes}");
    assert!(notes.contains("href=\"../../css/style.css\""), "{notes}");

    // HTML posts are served exactly as written.
    assert!(f.site("posts/handmade/index.html").starts_with("<!doctype html><html><head><title>Hand &amp; Made"));

    let list = f.site("posts/index.html");
    assert!(list.contains("<a href=\"hello%20world/\">Hello, world</a>"), "{list}");

    let feed = f.site("feed.xml");
    assert!(feed.contains("<link>https://blog.example.com/</link>"), "{feed}");
    assert!(feed.contains("<link>https://blog.example.com/posts/hello%20world/</link>"), "{feed}");
    assert!(feed.contains("<pubDate>Sat, 10 Jan 2026 09:00:00 +0000</pubDate>"), "{feed}");
    assert!(feed.contains("src=&quot;https://blog.example.com/posts/hello%20world/pic.png&quot;"), "{feed}");
    assert!(feed.contains("<title>Hand &amp; Made</title>"), "{feed}");

    assert_eq!(f.site("robots.txt"), "User-agent: *");
    assert_eq!(f.site("css/fonts/a.woff2"), "font");
    assert!(!home.contains("a.woff2"), "only top-level .css files are linked");
    assert!(!f.has("README.md"));
    assert!(!f.has("README.html"));
    assert!(!f.has("paperweight.conf"));
    assert!(!f.has("posts/hello world/.DS_Store"));
}

#[test]
fn raw_html_links_work_on_the_site_and_in_the_feed() {
    let f = blog();
    f.write("posts/raw/index.md", "# Raw\n\n<img src=\"chart.png\" width=\"300\">\n\nSee <a href=\"../hello world/index.md\">hello</a>.\n");
    let handmade = "<html><body><img src=\"photo.jpg\"><a href=\"/posts/raw/\">raw</a></body></html>";
    f.write("posts/handmade/index.html", handmade);
    f.commit("2026-03-01T09:00:00Z");
    f.built();

    let raw = f.site("posts/raw/index.html");
    assert!(raw.contains("<img src=\"chart.png\" width=\"300\">"), "{raw}");
    assert!(raw.contains("<a href=\"../hello world/\">"), "{raw}");
    assert_eq!(f.site("posts/handmade/index.html"), handmade, "HTML posts are served byte for byte");

    let feed = f.site("feed.xml");
    assert!(feed.contains("src=&quot;https://blog.example.com/posts/raw/chart.png&quot;"), "{feed}");
    assert!(feed.contains("href=&quot;https://blog.example.com/posts/raw/../hello world/&quot;"), "{feed}");
    assert!(feed.contains("src=&quot;https://blog.example.com/posts/handmade/photo.jpg&quot;"), "{feed}");
    assert!(feed.contains("href=&quot;https://blog.example.com/posts/raw/&quot;"), "{feed}");
}

#[test]
fn unchanged_head_is_up_to_date() {
    let f = blog();
    f.built();
    assert!(matches!(f.build(), Ok(Outcome::UpToDate { .. })));
}

#[test]
fn unchanged_files_are_reused() {
    let f = blog();
    f.built();
    let pic_before = fs::metadata(f.data.site().join("posts/hello world/pic.png")).unwrap().ino();

    f.write("posts/handmade/index.html", "<title>Edited</title><p>Changed.</p>");
    f.commit("2026-03-01T09:00:00Z");
    let report = f.built();
    assert_eq!(report.rendered, 0, "no Markdown changed");
    assert_eq!(report.cached, 2);
    let pic_after = fs::metadata(f.data.site().join("posts/hello world/pic.png")).unwrap().ino();
    assert_eq!(pic_before, pic_after, "unchanged asset is hard-linked, not copied");
    assert!(f.site("index.html").contains("Edited"));
}

#[test]
fn edits_update_the_last_edited_date() {
    let f = blog();
    f.built();
    f.write("posts/hello world/index.md", "# Hello, world\n\nRevised.");
    f.commit("2026-04-02T09:00:00Z");
    let report = f.built();
    assert_eq!(report.rendered, 1);
    let post = f.site_utc("posts/hello world/index.html");
    assert!(post.contains("Published <time datetime=\"2026-01-10T09:00:00Z\">"), "{post}");
    assert!(post.contains("Updated <time datetime=\"2026-04-02T09:00:00Z\">2026-04-02</time>"), "{post}");
}

#[test]
fn deleted_posts_disappear() {
    let f = blog();
    f.built();
    f.remove("posts/handmade/index.html");
    f.commit("2026-03-01T09:00:00Z");
    f.built();
    assert!(!f.has("posts/handmade/index.html"));
    assert!(!f.site("index.html").contains("Hand"));
}

#[test]
fn only_current_and_previous_builds_are_kept() {
    let f = blog();
    for (i, date) in ["2026-03-01T00:00:00Z", "2026-03-02T00:00:00Z", "2026-03-03T00:00:00Z"].iter().enumerate() {
        f.write("posts/handmade/index.html", &format!("<title>v{i}</title>"));
        f.commit(date);
        f.built();
    }
    assert_eq!(f.build_dirs().len(), 2, "{:?}", f.build_dirs());
}

#[test]
fn changing_the_url_refreshes_feed_links() {
    let f = blog();
    f.built();
    f.write("paperweight.conf", "url = https://new.example.org\n");
    f.commit("2026-03-01T00:00:00Z");
    let report = f.built();
    assert_eq!(report.rendered, 1, "only the feed copy of the post depends on the URL");
    let feed = f.site("feed.xml");
    assert!(feed.contains("https://new.example.org/posts/hello%20world/pic.png"), "{feed}");
    assert!(!feed.contains("blog.example.com"), "{feed}");
    assert!(f.site("index.html").contains("<title>My Site</title>"));
}

#[test]
fn symlinks_in_the_repo_are_never_published() {
    let f = blog();
    symlink("/etc/passwd", f.data.repo().join("posts/hello world/leak.txt")).unwrap();
    symlink("/etc", f.data.repo().join("static/etc")).unwrap();
    f.commit("2026-03-01T00:00:00Z");
    let report = f.built();
    assert!(!f.has("posts/hello world/leak.txt"));
    assert!(!f.has("etc"));
    assert_eq!(report.warnings.len(), 2, "{:?}", report.warnings);
    assert!(report.warnings[0].contains("symlinks are never published"));
}

#[test]
fn folders_without_an_index_are_skipped_with_a_warning() {
    let f = blog();
    f.write("posts/unfinished/pic.png", "x");
    f.write("posts/stray.md", "# stray");
    f.commit("2026-03-01T00:00:00Z");
    let report = f.built();
    assert_eq!(report.posts, 2);
    assert!(report.warnings.iter().any(|w| w.contains("posts/unfinished/: no index.md")), "{:?}", report.warnings);
    assert!(report.warnings.iter().any(|w| w.contains("posts/stray.md")), "{:?}", report.warnings);
    assert!(!f.has("posts/unfinished"));
}

#[test]
fn post_without_a_heading_uses_its_folder_name() {
    let f = blog();
    f.write("posts/no-title/index.md", "Just text.");
    f.commit("2026-03-01T00:00:00Z");
    f.built();
    assert!(f.site("posts/no-title/index.html").contains("<h1>no-title</h1>"));
}

#[test]
fn both_index_files_is_an_error_and_keeps_the_old_site() {
    let f = blog();
    f.built();
    f.write("posts/handmade/index.md", "# Also markdown");
    f.commit("2026-03-01T00:00:00Z");
    let err = f.build().unwrap_err();
    assert!(err.to_string().contains("has both index.md and index.html"), "{err}");
    assert!(f.site("index.html").contains("Hand &amp; Made"), "old site still served");
    assert_eq!(f.build_dirs().len(), 1, "failed build was cleaned up: {:?}", f.build_dirs());
}

#[test]
fn static_files_cannot_replace_generated_pages() {
    let f = blog();
    f.write("static/index.html", "mine");
    f.commit("2026-03-01T00:00:00Z");
    let err = f.build().unwrap_err();
    assert!(err.to_string().contains("static/index.html would overwrite index.html"), "{err}");
}

#[test]
fn markdown_and_html_with_the_same_name_conflict() {
    let f = blog();
    f.write("posts/hello world/notes.html", "<p>dup</p>");
    f.commit("2026-03-01T00:00:00Z");
    let err = f.build().unwrap_err();
    assert!(err.to_string().contains("notes.md would overwrite posts/hello world/notes.html"), "{err}");
}

#[test]
fn missing_url_is_a_config_error() {
    let f = blog();
    f.write("paperweight.conf", "title = No URL\n");
    f.commit("2026-03-01T00:00:00Z");
    assert!(matches!(f.build(), Err(BuildError::Config(_))));
}

#[test]
fn a_real_site_directory_is_not_replaced() {
    let f = blog();
    fs::create_dir_all(f.data.site()).unwrap();
    assert!(matches!(f.build(), Err(BuildError::SiteNotSymlink(_))));
}

#[test]
fn empty_blog_builds() {
    let f = Fixture::new();
    f.write("paperweight.conf", "url = https://e.com\n");
    f.commit("2026-01-01T00:00:00Z");
    let report = f.built();
    assert_eq!(report.posts, 0);
    assert!(f.site("index.html").contains("No posts yet."));
    assert!(f.site("feed.xml").contains("<channel>"));
}

#[test]
fn update_and_build_follows_the_remote_including_force_pushes() {
    let tmp = TempDir::new("remote");
    let origin = tmp.0.join("origin.git");
    let author = tmp.0.join("author");
    let date = "2026-01-01T00:00:00Z";
    git(&tmp.0, &["init", "-q", "--bare", "-b", "main", origin.to_str().unwrap()], date);
    git(&tmp.0, &["clone", "-q", origin.to_str().unwrap(), author.to_str().unwrap()], date);
    fs::write(author.join("paperweight.conf"), "url = https://e.com\n").unwrap();
    git(&author, &["add", "-A"], date);
    git(&author, &["commit", "-q", "-m", "init"], date);
    git(&author, &["push", "-q", "origin", "main"], date);

    let data = DataDir::new(tmp.0.join("data"));
    git(&tmp.0, &["clone", "-q", origin.to_str().unwrap(), data.repo().to_str().unwrap()], date);
    assert!(matches!(build::update_and_build(&data), Ok(Outcome::Built(_))));

    fs::create_dir_all(author.join("posts/new")).unwrap();
    fs::write(author.join("posts/new/index.md"), "# New post").unwrap();
    git(&author, &["add", "-A"], "2026-02-01T00:00:00Z");
    git(&author, &["commit", "-q", "-m", "post"], "2026-02-01T00:00:00Z");
    git(&author, &["push", "-q", "origin", "main"], "2026-02-01T00:00:00Z");
    assert!(matches!(build::update_and_build(&data), Ok(Outcome::Built(_))));
    assert!(fs::read_to_string(data.site().join("index.html")).unwrap().contains("New post"));

    // Rewrite history and force-push: the clone follows.
    fs::write(author.join("posts/new/index.md"), "# Renamed post").unwrap();
    git(&author, &["commit", "-q", "-a", "--amend", "-m", "post"], "2026-02-01T00:00:00Z");
    git(&author, &["push", "-q", "--force", "origin", "main"], "2026-02-01T00:00:00Z");
    assert!(matches!(build::update_and_build(&data), Ok(Outcome::Built(_))));
    assert!(fs::read_to_string(data.site().join("index.html")).unwrap().contains("Renamed post"));
}

#[test]
fn concurrent_builds_are_refused() {
    let f = blog();
    fs::create_dir_all(f.data.builds()).unwrap();
    let held = fs::File::create(f.data.builds().join("lock")).unwrap();
    held.lock().unwrap();
    assert!(matches!(build::update_and_build(&f.data), Ok(Outcome::Busy)));
}

#[test]
fn missing_repo_is_explained() {
    let tmp = TempDir::new("norepo");
    let err = build::update_and_build(&DataDir::new(&tmp.0)).unwrap_err();
    assert!(matches!(err, BuildError::NoRepo(_)));
    assert!(err.to_string().contains("git clone"), "{err}");
}

#[test]
fn page_paths_are_file_paths_not_urls() {
    // Regression: `?` and `#` in a file name were read as a URL query and fragment, so
    // the Markdown wasn't rendered, and a nested `sub/index.md` was written as `sub/`.
    let f = blog();
    f.write("posts/q?a#b/index.md", "# Q\n\n[sub](sub/index.md) [n](notes%231.md)\n");
    f.write("posts/q?a#b/sub/index.md", "# Sub\n\nNested.");
    f.write("posts/q?a#b/notes#1.md", "# Notes 1\n\nHash.");
    f.commit("2026-03-01T09:00:00Z");
    f.built();
    let post = f.site("posts/q?a#b/index.html");
    assert!(post.contains("<h1>Q</h1>"), "{post}");
    assert!(post.contains("href=\"sub/\""), "{post}");
    assert!(post.contains("href=\"notes%231.html\""), "{post}");
    assert!(f.site("posts/q?a#b/sub/index.html").contains("<h1>Sub</h1>"));
    assert!(f.site("posts/q?a#b/notes#1.html").contains("<h1>Notes 1</h1>"));
    assert!(!f.has("posts/q?a#b/index.md"), "Markdown source must not be published");
}

// ---- Hostile content, from fixed lists (OWASP A05 injection, A08 integrity) ----
//
// Post bodies, raw HTML included, are trusted: they're the author's own content (#10).
// Everything the builder generates around them is not allowed to be fooled: folder
// names, titles, summaries, the site title and CSS file names must all come out
// escaped, in every page and in the feed. Like the server's hostile-input tests, these
// lists are fixed, so failures always reproduce. Add new cases to the lists.

/// Post folder names that try to break out of an attribute, a URL, an XML section, the
/// filesystem, or a command line.
const HOSTILE_SLUGS: &[&str] = &[
    "\"><img src=x onerror=alert(1)>",
    "'><script>alert(1)",
    "javascript:alert(1)",
    "]]>",
    "a&amp;b",
    "100%",
    "%2e%2e",
    "?query#frag",
    "-rf",
    "--output=x",
    "new\nline",
    "tab\there",
    "café ünïcode",
    "space at end ",
];

/// Post titles, written with Markdown escapes so they reach the builder as text.
const HOSTILE_TITLES: &[&str] = &[
    r"\<script\>alert(1)\</script\>",
    r"\</title\>\<script\>x\</script\>",
    r#"\"\>\<img src=x onerror=alert(1)\>"#,
    r"]]\> & ]]\>",
    r"1 \< 2 & 3 \> 2",
    "&lt;already escaped&gt;",
];

const HOSTILE_SITE_TITLE: &str = "<b>Blog</b> & \"Co\" ]]> <script>alert(1)</script>";
const HOSTILE_CSS: &[&str] = &["css/\"><script>alert(1)</script>.css", "css/a'b.css", "css/sp ace.css"];

/// Every `href="..."` and `src="..."` value in a page.
fn url_attributes(html: &str) -> Vec<&str> {
    let mut values = Vec::new();
    for attr in [" href=\"", " src=\""] {
        let mut rest = html;
        while let Some(start) = rest.find(attr) {
            rest = &rest[start + attr.len()..];
            let end = rest.find('"').expect("unterminated attribute");
            values.push(&rest[..end]);
            rest = &rest[end..];
        }
    }
    values
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() { out.extend(files_under(&path)) } else { out.push(path) }
    }
    out
}

#[test]
fn hostile_names_and_titles_are_always_escaped() {
    let f = Fixture::new();
    f.write("paperweight.conf", &format!("url = https://blog.example.com\ntitle = {HOSTILE_SITE_TITLE}\n"));
    for css in HOSTILE_CSS {
        f.write(css, "body {}");
    }
    let long = "x".repeat(200);
    let slugs: Vec<&str> = HOSTILE_SLUGS.iter().copied().chain([long.as_str()]).collect();
    for (i, slug) in slugs.iter().enumerate() {
        // Half the posts get a hostile title; the rest fall back to their hostile folder name.
        let heading = HOSTILE_TITLES.get(i).map(|t| format!("# {t}\n\n")).unwrap_or_default();
        f.write(
            &format!("posts/{slug}/index.md"),
            &format!("{heading}\\<img src=x onerror=alert(1)\\> & \"summary\" ]]\\>\n\n![pic](pic.png)\n"),
        );
        f.write(&format!("posts/{slug}/pic.png"), "PNG");
    }
    f.commit("2026-01-10T09:00:00Z");
    let report = f.built();
    assert_eq!(report.posts, slugs.len(), "{:?}", report.warnings);

    let site = fs::canonicalize(f.data.site()).unwrap();
    for slug in &slugs {
        assert!(f.has(&format!("posts/{slug}/index.html")), "post {slug:?} missing");
        assert_eq!(f.site(&format!("posts/{slug}/pic.png")), "PNG", "{slug:?}");
    }
    for path in files_under(&site) {
        // Nothing generated lands outside the build directory.
        assert!(fs::canonicalize(&path).unwrap().starts_with(&site), "{}", path.display());
        let name = path.to_string_lossy();
        if !(name.ends_with(".html") || name.ends_with(".xml")) {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        let rel = path.strip_prefix(&site).unwrap().display();
        for raw in ["<script", "<img src=x", "<b>Blog"] {
            assert!(!text.contains(raw), "{rel} contains raw {raw:?}");
        }
        if name.ends_with(".xml") {
            assert!(!text.contains("]]>"), "{rel}: `]]>` is not allowed in XML text");
            continue;
        }
        for url in url_attributes(&text) {
            let allowed = |c: char| c.is_ascii_alphanumeric() || "-._~/%#:".contains(c);
            assert!(url.chars().all(allowed), "{rel}: unsafe characters in URL {url:?}");
            let scheme = url.split_once(':').map(|(s, _)| s).filter(|s| !s.contains('/'));
            assert!(matches!(scheme, None | Some("https")), "{rel}: URL {url:?} has a scheme");
        }
    }

    // Only the data directory's own entries exist next to the clone.
    let mut top: Vec<String> = fs::read_dir(f.data.root()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    top.sort();
    assert_eq!(top, ["builds", "repo", "site"]);
}

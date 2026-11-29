//! Mapping request targets to files inside the site directory, and nothing else.
//!
//! This is the security boundary described in the README: no path traversal, no
//! dotfiles, no directory listings, and nothing reachable outside the site directory,
//! even through symlinks.

use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    File(PathBuf),
    /// A directory was requested without its trailing slash. The value is a relative
    /// `Location` (e.g. `./hello/`), so redirects stay correct behind a path-prefixing
    /// proxy. The leading `./` means it can never be read as a scheme or a host, whatever
    /// the directory is called (a folder named `http:` would otherwise redirect off-site).
    Redirect(String),
    NotFound,
    BadRequest,
    /// The site directory doesn't exist yet (nothing has been built).
    Unavailable,
}

/// Resolves a raw request target (e.g. `/posts/hello%20world/?x=1`) against `site`.
///
/// `site` is canonicalized on every call because it's a symlink that the builder swaps
/// atomically; resolving it once at startup would keep serving a stale build.
pub fn resolve(site: &Path, target: &str) -> Resolved {
    let (path, query) = match target.find('?') {
        Some(i) => (&target[..i], &target[i..]),
        None => (target, ""),
    };
    let path = path.split('#').next().unwrap_or(path);
    if !path.starts_with('/') {
        return Resolved::BadRequest;
    }
    let Ok(root) = fs::canonicalize(site) else {
        return Resolved::Unavailable;
    };

    let mut candidate = root.clone();
    for raw in path.split('/').filter(|s| !s.is_empty()) {
        let Some(segment) = percent_decode(raw) else {
            return Resolved::BadRequest;
        };
        // `.` and `..` are covered by the dotfile rule. An encoded `/` must not be able to
        // create extra path components after we've split on the real ones.
        if segment.starts_with('.') || segment.contains(['/', '\\', '\0']) {
            return Resolved::NotFound;
        }
        candidate.push(segment);
    }

    let Some(real) = canonical_inside(&root, &candidate) else {
        return Resolved::NotFound;
    };
    let Ok(meta) = fs::metadata(&real) else {
        return Resolved::NotFound;
    };
    if meta.is_dir() {
        if !path.ends_with('/') {
            let last = path.rsplit('/').next().unwrap_or_default();
            return Resolved::Redirect(format!("./{last}/{query}"));
        }
        return match canonical_inside(&root, &real.join("index.html")) {
            Some(index) if index.is_file() => Resolved::File(index),
            _ => Resolved::NotFound,
        };
    }
    if meta.is_file() { Resolved::File(real) } else { Resolved::NotFound }
}

/// Canonicalizes `path` (following symlinks) and returns it only if the result is inside
/// `root` and contains no dot-prefixed components.
fn canonical_inside(root: &Path, path: &Path) -> Option<PathBuf> {
    let real = fs::canonicalize(path).ok()?;
    let rest = real.strip_prefix(root).ok()?;
    let clean = rest.components().all(|c| match c {
        Component::Normal(name) => !name.as_encoded_bytes().starts_with(b"."),
        _ => false,
    });
    clean.then_some(real)
}

/// Decodes `%XX` escapes. Returns `None` for malformed escapes or non-UTF-8 results.
fn percent_decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3)?;
            let hex = std::str::from_utf8(hex).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The `Content-Type` for a file, by extension. Unknown types are sent as
/// `application/octet-stream`, which browsers download rather than render.
pub fn content_type(path: &Path) -> &'static str {
    let ext = path.extension().and_then(OsStr::to_str).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "xml" => "application/xml; charset=utf-8",
        "rss" => "application/rss+xml; charset=utf-8",
        "json" => "application/json",
        "txt" | "md" => "text/plain; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "pdf" => "application/pdf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    /// site/
    /// ├── index.html
    /// ├── feed.xml
    /// ├── .secret
    /// ├── posts/hello world/index.html
    /// ├── posts/hello world/pic.png
    /// ├── posts/empty/            (no index.html)
    /// └── .git/config
    fn site() -> TempDir {
        let dir = TempDir::new("site");
        dir.write("index.html", "home");
        dir.write("feed.xml", "<rss/>");
        dir.write(".secret", "nope");
        dir.write("posts/hello world/index.html", "post");
        dir.write("posts/hello world/pic.png", "png");
        dir.mkdir("posts/empty");
        dir.write(".git/config", "nope");
        dir
    }

    fn file(dir: &TempDir, rel: &str) -> Resolved {
        Resolved::File(fs::canonicalize(dir.path().join(rel)).unwrap())
    }

    #[test]
    fn serves_root_index() {
        let s = site();
        assert_eq!(resolve(s.path(), "/"), file(&s, "index.html"));
    }

    #[test]
    fn serves_plain_files() {
        let s = site();
        assert_eq!(resolve(s.path(), "/feed.xml"), file(&s, "feed.xml"));
    }

    #[test]
    fn decodes_percent_escapes() {
        let s = site();
        assert_eq!(resolve(s.path(), "/posts/hello%20world/pic.png"), file(&s, "posts/hello world/pic.png"));
    }

    #[test]
    fn directory_with_slash_serves_its_index() {
        let s = site();
        assert_eq!(resolve(s.path(), "/posts/hello%20world/"), file(&s, "posts/hello world/index.html"));
    }

    #[test]
    fn directory_without_slash_redirects_relatively() {
        let s = site();
        assert_eq!(resolve(s.path(), "/posts/hello%20world"), Resolved::Redirect("./hello%20world/".into()));
        assert_eq!(resolve(s.path(), "/posts?x=1"), Resolved::Redirect("./posts/?x=1".into()));
    }

    #[test]
    fn query_strings_and_fragments_are_ignored() {
        let s = site();
        assert_eq!(resolve(s.path(), "/feed.xml?v=2"), file(&s, "feed.xml"));
        assert_eq!(resolve(s.path(), "/feed.xml#top"), file(&s, "feed.xml"));
    }

    #[test]
    fn repeated_slashes_are_harmless() {
        let s = site();
        assert_eq!(resolve(s.path(), "//feed.xml"), file(&s, "feed.xml"));
    }

    #[test]
    fn directory_without_index_is_not_listed() {
        let s = site();
        assert_eq!(resolve(s.path(), "/posts/empty/"), Resolved::NotFound);
        assert_eq!(resolve(s.path(), "/posts/"), Resolved::NotFound);
    }

    #[test]
    fn missing_files_are_not_found() {
        let s = site();
        assert_eq!(resolve(s.path(), "/nope.html"), Resolved::NotFound);
    }

    #[test]
    fn dotfiles_and_dot_directories_are_hidden() {
        let s = site();
        for target in ["/.secret", "/.git/config", "/.git/", "/%2esecret", "/%2Egit/config"] {
            assert_eq!(resolve(s.path(), target), Resolved::NotFound, "{target}");
        }
    }

    #[test]
    fn traversal_is_rejected() {
        let s = site();
        for target in [
            "/..",
            "/../",
            "/../etc/passwd",
            "/posts/../../etc/passwd",
            "/%2e%2e/etc/passwd",
            "/%2E%2E%2Fetc%2Fpasswd",
            "/posts%2F..%2F..%2Fetc%2Fpasswd",
            "/./index.html",
            "/posts/..%5c..%5cetc",
        ] {
            assert_eq!(resolve(s.path(), target), Resolved::NotFound, "{target}");
        }
    }

    #[test]
    fn bad_escapes_are_bad_requests() {
        let s = site();
        for target in ["/%", "/%2", "/%zz", "/%ff%fe"] {
            assert_eq!(resolve(s.path(), target), Resolved::BadRequest, "{target}");
        }
    }

    #[test]
    fn encoded_nul_is_rejected() {
        let s = site();
        assert_eq!(resolve(s.path(), "/index.html%00.png"), Resolved::NotFound);
    }

    #[test]
    fn missing_site_directory_is_unavailable() {
        let s = site();
        assert_eq!(resolve(&s.path().join("not-built"), "/"), Resolved::Unavailable);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_out_of_the_site_are_not_followed() {
        use std::os::unix::fs::symlink;
        let outside = TempDir::new("outside");
        outside.write("secret.txt", "top secret");
        let s = site();
        symlink(outside.path().join("secret.txt"), s.path().join("leak.txt")).unwrap();
        symlink(outside.path(), s.path().join("leakdir")).unwrap();
        assert_eq!(resolve(s.path(), "/leak.txt"), Resolved::NotFound);
        assert_eq!(resolve(s.path(), "/leakdir/secret.txt"), Resolved::NotFound);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_to_dotfiles_inside_the_site_are_not_followed() {
        use std::os::unix::fs::symlink;
        let s = site();
        symlink(s.path().join(".secret"), s.path().join("innocent.txt")).unwrap();
        assert_eq!(resolve(s.path(), "/innocent.txt"), Resolved::NotFound);
    }

    #[cfg(unix)]
    #[test]
    fn site_may_itself_be_a_symlink() {
        use std::os::unix::fs::symlink;
        let s = site();
        let holder = TempDir::new("holder");
        let link = holder.path().join("site");
        symlink(s.path(), &link).unwrap();
        assert_eq!(resolve(&link, "/feed.xml"), file(&s, "feed.xml"));
    }

    #[test]
    fn content_types() {
        assert_eq!(content_type(Path::new("a/index.html")), "text/html; charset=utf-8");
        assert_eq!(content_type(Path::new("style.CSS")), "text/css; charset=utf-8");
        assert_eq!(content_type(Path::new("feed.xml")), "application/xml; charset=utf-8");
        assert_eq!(content_type(Path::new("a.png")), "image/png");
        assert_eq!(content_type(Path::new("noext")), "application/octet-stream");
        assert_eq!(content_type(Path::new("a.exe")), "application/octet-stream");
    }
}

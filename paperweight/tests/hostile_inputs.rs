//! Hostile-input tests for the server, built from fixed lists. Nothing is random: every
//! run tries exactly the same cases, so a failure always reproduces, and the failure
//! message names the input that caused it.
//!
//! Each list is one category of attack. When a bug turns up, add the input that found it
//! to the matching list (or a new one), so it stays tested.

use std::collections::HashSet;
use std::fs;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Component, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use paperweight::http::{self, ReadHeadError};
use paperweight::server;
use paperweight::site::{self, Resolved};

// ---- Fixed inputs, by category ----

/// Leaving the site directory (OWASP A01, broken access control).
const TRAVERSAL: &[&str] = &["..", ".", "...", "%2e%2e", "%2E%2E", "%2e.", ".%2e", "%2e", "..%2f..", "..%5c..", "..\\.."];

/// Smuggling an extra path separator inside one segment.
const SEPARATORS: &[&str] = &["%2f", "%2F", "%5c", "%5C", "\\", "%2f%2f"];

/// Escapes that are malformed, or decode to something other than plain UTF-8. The
/// overlong forms (`%c0%ae` is a disguised `.`) fooled old servers' filters.
const BAD_ENCODING: &[&str] = &["%", "%2", "%zz", "%g0", "%c0%ae", "%c0%af", "%e0%80%ae", "%ff", "%%32%65", "%u002e"];

/// Bytes that end strings, end lines, or hide in logs (OWASP A05, injection).
const CONTROL: &[&str] = &["%00", "%0a", "%0d", "%0d%0a", "%09", "%7f", "%20"];

/// Hidden files, spelled plainly and encoded.
const HIDDEN: &[&str] = &[".git", ".env", ".secret", "%2egit", "%2Esecret"];

/// Names that exist in the fixture below, so the other pieces have real targets to aim
/// at: public files, symlinks that point out of the site or at hidden files, and the
/// directory next to the site that holds a secret.
const REAL: &[&str] = &[
    "",
    "index.html",
    "posts",
    "hello",
    "pic.png",
    "empty",
    "config",
    "leak.txt",
    "leakdir",
    "innocent.txt",
    "outside",
    "secret.txt",
    "site",
    "http:",
];

fn pieces() -> Vec<&'static str> {
    [TRAVERSAL, SEPARATORS, BAD_ENCODING, CONTROL, HIDDEN, REAL].concat()
}

/// Every path of 1 to 3 pieces joined by `/`, with and without a trailing slash, plus
/// every pair of pieces run together inside a single segment.
fn hostile_targets() -> Vec<String> {
    let pieces = pieces();
    let mut paths = Vec::new();
    for a in &pieces {
        paths.push(format!("/{a}"));
        for b in &pieces {
            paths.push(format!("/{a}/{b}"));
            paths.push(format!("/{a}{b}"));
            for c in &pieces {
                paths.push(format!("/{a}/{b}/{c}"));
            }
        }
    }
    let with_slash: Vec<String> = paths.iter().map(|p| format!("{p}/")).collect();
    paths.extend(with_slash);
    paths
}

// ---- The site the attacks run against ----

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("paperweight-hostile-{label}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, rel: &str, contents: &str) {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// ```text
/// <tmp>/
/// ├── outside/secret.txt            must never be served
/// └── site/
///     ├── index.html, posts/hello/index.html, posts/hello/pic.png    the only public files
///     ├── posts/empty/              no index: must not be listed
///     ├── http:/index.html          a directory whose name looks like a scheme
///     ├── .secret, .git/config, .env
///     ├── leak.txt -> ../outside/secret.txt
///     ├── leakdir  -> ../outside
///     └── innocent.txt -> .secret
/// ```
struct Fixture {
    root: TempDir,
    site: PathBuf,
    public: HashSet<PathBuf>,
}

fn fixture() -> Fixture {
    use std::os::unix::fs::symlink;
    let root = TempDir::new("site");
    root.write("outside/secret.txt", "SECRET");
    for rel in ["index.html", "posts/hello/index.html", "posts/hello/pic.png", "http:/index.html"] {
        root.write(&format!("site/{rel}"), "public");
    }
    fs::create_dir_all(root.0.join("site/posts/empty")).unwrap();
    for rel in [".secret", ".git/config", ".env"] {
        root.write(&format!("site/{rel}"), "SECRET");
    }
    let site = root.0.join("site");
    symlink(root.0.join("outside/secret.txt"), site.join("leak.txt")).unwrap();
    symlink(root.0.join("outside"), site.join("leakdir")).unwrap();
    symlink(site.join(".secret"), site.join("innocent.txt")).unwrap();

    let public = ["index.html", "posts/hello/index.html", "posts/hello/pic.png", "http:/index.html"]
        .iter()
        .map(|rel| fs::canonicalize(site.join(rel)).unwrap())
        .collect();
    Fixture { root, site, public }
}

/// Runs `check`, and if it panics, fails with the input that caused it.
fn for_input(input: &impl std::fmt::Debug, check: impl FnOnce()) {
    if panic::catch_unwind(AssertUnwindSafe(check)).is_err() {
        panic!("failed for input {input:?}");
    }
}

// ---- Path resolution (A01) ----

#[test]
fn no_path_reaches_anything_but_public_files() {
    let f = fixture();
    let root = fs::canonicalize(&f.site).unwrap();
    let targets = hostile_targets();
    assert!(targets.len() > 100_000, "only {} cases", targets.len());
    for target in &targets {
        for_input(target, || match site::resolve(&f.site, target) {
            Resolved::File(path) => {
                assert!(f.public.contains(&path), "served {}", path.display());
                let inside = path.strip_prefix(&root).expect("outside the site");
                assert!(
                    inside.components().all(|c| matches!(c, Component::Normal(n) if !n.as_encoded_bytes().starts_with(b"."))),
                    "served hidden {}",
                    path.display()
                );
            }
            Resolved::Redirect(location) => assert_safe_location(&location),
            Resolved::NotFound | Resolved::BadRequest => {}
            Resolved::Unavailable => panic!("site reported unavailable"),
        });
    }
    // The fixture itself is sound: the secret is really there to be found.
    assert_eq!(fs::read_to_string(f.root.0.join("outside/secret.txt")).unwrap(), "SECRET");
}

// ---- Redirects (A05: no header injection, no off-site redirect) ----

/// A `Location` must stay on the site: relative to the current directory, with nothing
/// that could end the header line.
fn assert_safe_location(location: &str) {
    assert!(location.starts_with("./"), "not relative: {location:?}");
    assert!(!location[2..].starts_with('/'), "could become protocol-relative: {location:?}");
    assert!(location.bytes().all(|b| b.is_ascii_graphic()), "unsafe byte in {location:?}");
}

#[test]
fn every_redirect_stays_on_the_site() {
    let f = fixture();
    let queries = ["", "?", "?x=1", "?//evil.example", "?http://evil.example", "?%0d%0aSet-Cookie:x", "?a?b#c"];
    let directories = ["/posts", "/posts/hello", "/http:", "/%68ttp:", "//posts", "/posts//hello", "/posts/%68ello"];
    let mut redirects = 0;
    for dir in directories {
        for query in queries {
            let target = format!("{dir}{query}");
            for_input(&target, || match site::resolve(&f.site, &target) {
                Resolved::Redirect(location) => {
                    assert_safe_location(&location);
                    redirects += 1;
                }
                other => panic!("expected a redirect, got {other:?}"),
            });
        }
    }
    assert_eq!(redirects, directories.len() * queries.len());
}

// ---- Request parsing (A05, A10: malformed input never crashes or injects) ----

const VALID_REQUEST: &[u8] = b"GET /posts/hello?x=1 HTTP/1.1\r\nHost: example.com\r\n\r\n";

/// Bytes that are dangerous in a request line or a header.
const BAD_BYTES: &[u8] = b"\r\n\0 \t\x7f\x80\xff%/\\:?#";

/// Every request formed by replacing or inserting one bad byte at each position of a
/// valid request, plus the valid request cut off at each position.
fn mutated_requests() -> Vec<Vec<u8>> {
    let mut requests = Vec::new();
    for i in 0..VALID_REQUEST.len() {
        for &bad in BAD_BYTES {
            let mut replaced = VALID_REQUEST.to_vec();
            replaced[i] = bad;
            requests.push(replaced);
            let mut inserted = VALID_REQUEST.to_vec();
            inserted.insert(i, bad);
            requests.push(inserted);
        }
    }
    for cut in 0..=VALID_REQUEST.len() {
        requests.push(VALID_REQUEST[..cut].to_vec());
    }
    requests
}

/// The only headers paperweight ever sends.
const OUR_HEADERS: &[&str] = &["Content-Type", "Content-Length", "X-Content-Type-Options", "Connection", "Location", "Allow"];

#[test]
fn malformed_requests_never_crash_or_inject_headers() {
    let f = fixture();
    let mut accepted = 0;
    for request in mutated_requests() {
        for_input(&String::from_utf8_lossy(&request), || {
            let head = match http::read_head(&mut &request[..]) {
                Ok(head) => head,
                Err(ReadHeadError::Closed | ReadHeadError::TooLarge) => return,
                Err(ReadHeadError::Io(err)) => panic!("io error from a byte slice: {err}"),
            };
            let Ok(parsed) = http::parse_request(&head) else { return };
            accepted += 1;
            assert!(parsed.target.starts_with('/'));
            assert!(parsed.target.bytes().all(|b| b.is_ascii_graphic()), "target {:?}", parsed.target);

            let mut out = Vec::new();
            server::respond(&f.site, &parsed.target).write_to(&mut out, true).unwrap();
            let text = String::from_utf8(out).expect("response head is UTF-8");
            let head = text.strip_suffix("\r\n\r\n").expect("head ends with a blank line");
            for line in head.split("\r\n").skip(1) {
                let (name, value) = line.split_once(": ").unwrap_or_else(|| panic!("bad header line {line:?}"));
                assert!(OUR_HEADERS.contains(&name), "unexpected header {name:?}");
                assert!(!value.contains(['\r', '\n']), "line break in {name}");
            }
            assert!(!head.contains("\n\n") && !head.replace("\r\n", "").contains(['\r', '\n']));
        });
    }
    // Some mutations are harmless (a different path character); make sure the test
    // reached the response code for them rather than rejecting everything.
    assert!(accepted > 50, "only {accepted} requests were accepted");
}

//! End-to-end tests: a real server on an ephemeral port, real TCP requests.

use std::fs;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::num::{NonZeroU8, NonZeroU16};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use paperweight::server;

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("paperweight-it-{label}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, rel: &str, contents: &[u8]) {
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

/// Starts a server for `site` and returns its address. The server thread is leaked; it
/// dies with the test process.
fn start(site: &Path) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let site = site.to_path_buf();
    thread::spawn(move || {
        server::run(listener, site, NonZeroU16::new(2).unwrap(), NonZeroU8::new(4).unwrap()).unwrap();
    });
    addr
}

struct Reply {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().skip(1).find_map(|line| {
            let (key, value) = line.split_once(": ")?;
            key.eq_ignore_ascii_case(name).then_some(value)
        })
    }
}

fn send(addr: &str, raw: &[u8]) -> Reply {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.write_all(raw).unwrap();
    let mut out = Vec::new();
    stream.read_to_end(&mut out).unwrap();
    let split = out.windows(4).position(|w| w == b"\r\n\r\n").expect("response has a head");
    let head = String::from_utf8(out[..split].to_vec()).unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    Reply { status, head, body: out[split + 4..].to_vec() }
}

fn get(addr: &str, target: &str) -> Reply {
    send(addr, format!("GET {target} HTTP/1.1\r\nHost: test\r\n\r\n").as_bytes())
}

fn site() -> TempDir {
    let dir = TempDir::new("site");
    dir.write("index.html", b"<h1>home</h1>");
    dir.write("css/style.css", b"body{}");
    dir.write("posts/hello/index.html", b"<h1>hello</h1>");
    dir.write("posts/hello/pic.png", &[0x89, b'P', b'N', b'G', 0, 1, 2, 3]);
    dir.write(".secret", b"nope");
    dir
}

#[test]
fn serves_home_page() {
    let s = site();
    let addr = start(&s.0);
    let reply = get(&addr, "/");
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("Content-Type"), Some("text/html; charset=utf-8"));
    assert_eq!(reply.header("Content-Length"), Some("13"));
    assert_eq!(reply.header("Connection"), Some("close"));
    assert_eq!(reply.body, b"<h1>home</h1>");
}

#[test]
fn serves_binary_files_intact() {
    let s = site();
    let addr = start(&s.0);
    let reply = get(&addr, "/posts/hello/pic.png");
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("Content-Type"), Some("image/png"));
    assert_eq!(reply.body, [0x89, b'P', b'N', b'G', 0, 1, 2, 3]);
}

#[test]
fn redirects_directory_without_slash() {
    let s = site();
    let addr = start(&s.0);
    let reply = get(&addr, "/posts/hello");
    assert_eq!(reply.status, 301);
    assert_eq!(reply.header("Location"), Some("./hello/"));
}

#[test]
fn head_has_headers_but_no_body() {
    let s = site();
    let addr = start(&s.0);
    let reply = send(&addr, b"HEAD / HTTP/1.1\r\nHost: test\r\n\r\n");
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("Content-Length"), Some("13"));
    assert!(reply.body.is_empty());
}

#[test]
fn unknown_paths_are_404() {
    let s = site();
    let addr = start(&s.0);
    let reply = get(&addr, "/nope");
    assert_eq!(reply.status, 404);
    assert_eq!(reply.body, b"404 Not Found\n");
}

#[test]
fn custom_404_page_is_used() {
    let s = site();
    s.write("404.html", b"<h1>lost?</h1>");
    let addr = start(&s.0);
    let reply = get(&addr, "/nope");
    assert_eq!(reply.status, 404);
    assert_eq!(reply.header("Content-Type"), Some("text/html; charset=utf-8"));
    assert_eq!(reply.body, b"<h1>lost?</h1>");
}

#[test]
fn dotfiles_and_traversal_are_404() {
    let s = site();
    let addr = start(&s.0);
    for target in ["/.secret", "/../etc/passwd", "/%2e%2e/%2e%2e/etc/passwd"] {
        assert_eq!(get(&addr, target).status, 404, "{target}");
    }
}

#[test]
fn post_is_405_with_allow_header() {
    let s = site();
    let addr = start(&s.0);
    let reply = send(&addr, b"POST / HTTP/1.1\r\nHost: test\r\nContent-Length: 0\r\n\r\n");
    assert_eq!(reply.status, 405);
    assert_eq!(reply.header("Allow"), Some("GET, HEAD"));
}

#[test]
fn garbage_is_400() {
    let s = site();
    let addr = start(&s.0);
    assert_eq!(send(&addr, b"hello there\r\n\r\n").status, 400);
}

#[test]
fn huge_head_is_431() {
    let s = site();
    let addr = start(&s.0);
    let mut raw = b"GET / HTTP/1.1\r\nX-Big: ".to_vec();
    raw.extend(std::iter::repeat_n(b'a', 16 * 1024));
    raw.extend_from_slice(b"\r\n\r\n");
    assert_eq!(send(&addr, &raw).status, 431);
}

#[test]
fn unbuilt_site_is_503() {
    let s = site();
    let addr = start(&s.0.join("not-built-yet"));
    assert_eq!(get(&addr, "/").status, 503);
}

#[test]
fn client_hanging_up_does_not_kill_the_server() {
    let s = site();
    let addr = start(&s.0);
    for _ in 0..5 {
        let stream = TcpStream::connect(&addr).unwrap();
        stream.shutdown(Shutdown::Both).unwrap();
    }
    assert_eq!(get(&addr, "/").status, 200);
}

#[test]
fn handles_more_concurrent_clients_than_workers() {
    let s = site();
    let addr = start(&s.0);
    let handles: Vec<_> = (0..20)
        .map(|_| {
            let addr = addr.clone();
            thread::spawn(move || get(&addr, "/css/style.css").status)
        })
        .collect();
    for handle in handles {
        assert_eq!(handle.join().unwrap(), 200);
    }
}

#[cfg(unix)]
#[test]
fn follows_the_site_symlink_when_it_is_swapped() {
    use std::os::unix::fs::symlink;
    let data = TempDir::new("swap");
    data.write("builds/one/index.html", b"one");
    data.write("builds/two/index.html", b"two");
    symlink("builds/one", data.0.join("site")).unwrap();
    let addr = start(&data.0.join("site"));
    assert_eq!(get(&addr, "/").body, b"one");

    // Swap atomically, the same way the builder does.
    symlink("builds/two", data.0.join("site.next")).unwrap();
    fs::rename(data.0.join("site.next"), data.0.join("site")).unwrap();
    assert_eq!(get(&addr, "/").body, b"two");
}

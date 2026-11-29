//! The accept loop and worker pool.

use std::fs::File;
use std::io::{self, Read};
use std::net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpListener, TcpStream};
use std::num::{NonZeroU8, NonZeroU16};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::http::{self, Method, ReadHeadError, RequestError, Response, Status};
use crate::site::{self, Resolved};

/// Where the server listens. Fixed in the binary, not configurable (DECISIONS #29):
/// paperweight is only ever reached through a reverse proxy on the same machine, which
/// handles slow or hostile clients (#11).
pub const ADDRESS: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 8080);

const READ_TIMEOUT: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);
/// How long, and how much, to drain from a client after responding (see `close_gracefully`).
const LINGER_TIMEOUT: Duration = Duration::from_secs(1);
const LINGER_LIMIT: usize = 64 * 1024;

/// Serves `site` on `listener` forever.
///
/// `threads` workers handle connections. Up to `queue` accepted connections wait for a
/// free worker; beyond that, the accept loop pauses and new connections wait in the
/// kernel's backlog instead.
pub fn run(listener: TcpListener, site: PathBuf, threads: NonZeroU16, queue: NonZeroU8) -> io::Result<()> {
    let (sender, receiver) = mpsc::sync_channel::<TcpStream>(usize::from(queue.get()));
    let receiver = Arc::new(Mutex::new(receiver));
    let site = Arc::new(site);
    for i in 0..threads.get() {
        let receiver = Arc::clone(&receiver);
        let site = Arc::clone(&site);
        thread::Builder::new()
            .name(format!("worker-{i}"))
            .spawn(move || worker(&receiver, &site))?;
    }

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                if sender.send(stream).is_err() {
                    // Every worker is gone, which only happens if they all panicked
                    // outside `catch_unwind`. Nothing useful is left to do.
                    return Err(io::Error::other("all worker threads exited"));
                }
            }
            // Usually transient (e.g. out of file descriptors). Back off briefly instead
            // of spinning.
            Err(_) => thread::sleep(Duration::from_millis(10)),
        }
    }
    Ok(())
}

fn worker(receiver: &Mutex<Receiver<TcpStream>>, site: &Path) {
    loop {
        let next = receiver.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).recv();
        let Ok(stream) = next else { return };
        // A bug in request handling must cost one connection, not a worker thread.
        // Client I/O errors (disconnects, timeouts) are routine and not worth reporting.
        let _ = panic::catch_unwind(AssertUnwindSafe(|| handle(stream, site)));
    }
}

/// Reads one request from `stream`, writes one response, and closes the connection.
pub fn handle(mut stream: TcpStream, site: &Path) -> io::Result<()> {
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
    let result = exchange(&mut stream, site);
    close_gracefully(&mut stream);
    result
}

/// Closing a socket that still has unread input makes the kernel send a reset, which
/// can destroy a response the client hasn't read yet (e.g. a 431 sent while the client
/// is still uploading oversized headers). Signal end-of-response first, then briefly
/// drain and discard whatever the client is still sending.
fn close_gracefully(stream: &mut TcpStream) {
    if stream.shutdown(Shutdown::Write).is_err() {
        return;
    }
    let _ = stream.set_read_timeout(Some(LINGER_TIMEOUT));
    let mut sink = [0u8; 4096];
    let mut drained = 0;
    while drained < LINGER_LIMIT {
        match stream.read(&mut sink) {
            Ok(0) | Err(_) => break,
            Ok(n) => drained += n,
        }
    }
}

fn exchange(stream: &mut TcpStream, site: &Path) -> io::Result<()> {
    let mut stream = stream;
    let head = match http::read_head(&mut stream) {
        Ok(head) => head,
        Err(ReadHeadError::TooLarge) => {
            return Response::plain(Status::HeaderTooLarge).write_to(&mut stream, false);
        }
        Err(ReadHeadError::Closed) => return Ok(()),
        Err(ReadHeadError::Io(err)) => return Err(err),
    };
    let request = match http::parse_request(&head) {
        Ok(request) => request,
        Err(err) => {
            let response = match err {
                RequestError::Malformed => Response::plain(Status::BadRequest),
                RequestError::MethodNotAllowed => Response::method_not_allowed(),
                RequestError::VersionNotSupported => Response::plain(Status::VersionNotSupported),
            };
            return response.write_to(&mut stream, false);
        }
    };
    let head_only = request.method == Method::Head;
    respond(site, &request.target).write_to(&mut stream, head_only)
}

/// Builds the response for a `GET`/`HEAD` of `target`.
pub fn respond(site: &Path, target: &str) -> Response {
    match site::resolve(site, target) {
        Resolved::File(path) => open(&path, Status::Ok).unwrap_or_else(|| Response::plain(Status::InternalError)),
        Resolved::Redirect(location) => Response::redirect(location),
        Resolved::BadRequest => Response::plain(Status::BadRequest),
        Resolved::Unavailable => Response::plain(Status::Unavailable),
        Resolved::NotFound => not_found(site),
    }
}

/// Serves the site's own `404.html` (copied from `static/`) if it has one.
fn not_found(site: &Path) -> Response {
    match site::resolve(site, "/404.html") {
        Resolved::File(path) => open(&path, Status::NotFound),
        _ => None,
    }
    .unwrap_or_else(|| Response::plain(Status::NotFound))
}

fn open(path: &Path, status: Status) -> Option<Response> {
    let file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    Some(Response::file(status, file, len, site::content_type(path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listens_only_on_loopback() {
        // DECISIONS #11, #29: never reachable from outside the machine without a proxy.
        assert!(ADDRESS.ip().is_loopback());
        assert_eq!(ADDRESS.to_string(), "127.0.0.1:8080");
    }
}

//! Just enough HTTP/1.x to serve static files behind a reverse proxy (DECISIONS #11).
//!
//! Only `GET` and `HEAD` are supported. Every response closes the connection, so there
//! is no keep-alive, pipelining, or chunked encoding to get wrong. Request headers are
//! read (so the client isn't reset mid-send) but otherwise ignored.

use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};

/// Requests whose head (request line + headers) is larger than this are rejected.
pub const MAX_HEAD: usize = 8 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Head,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: Method,
    /// The raw request target, e.g. `/posts/hello%20world/?x=1`. Always starts with `/`.
    pub target: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestError {
    Malformed,
    MethodNotAllowed,
    VersionNotSupported,
}

#[derive(Debug)]
pub enum ReadHeadError {
    Io(io::Error),
    TooLarge,
    /// The client closed the connection before finishing the request head.
    Closed,
}

/// Reads from `reader` until the end of the request head (`\r\n\r\n`) and returns the
/// head, including the terminator. Anything read past the terminator is discarded.
pub fn read_head(reader: &mut impl Read) -> Result<Vec<u8>, ReadHeadError> {
    let mut head = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        let n = match reader.read(&mut chunk) {
            Ok(0) => return Err(ReadHeadError::Closed),
            Ok(n) => n,
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(err) => return Err(ReadHeadError::Io(err)),
        };
        // The terminator may straddle two reads, so re-check the last 3 old bytes too.
        let search_from = head.len().saturating_sub(3);
        head.extend_from_slice(&chunk[..n]);
        if let Some(pos) = find(&head[search_from..], b"\r\n\r\n") {
            head.truncate(search_from + pos + 4);
            return if head.len() > MAX_HEAD { Err(ReadHeadError::TooLarge) } else { Ok(head) };
        }
        if head.len() > MAX_HEAD {
            return Err(ReadHeadError::TooLarge);
        }
    }
}

/// Parses the request line out of a request head.
pub fn parse_request(head: &[u8]) -> Result<Request, RequestError> {
    let line_end = find(head, b"\r\n").ok_or(RequestError::Malformed)?;
    let line = std::str::from_utf8(&head[..line_end]).map_err(|_| RequestError::Malformed)?;
    let mut parts = line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(RequestError::Malformed);
    };
    if !version.starts_with("HTTP/") {
        return Err(RequestError::Malformed);
    }
    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        return Err(RequestError::VersionNotSupported);
    }
    let method = match method {
        "GET" => Method::Get,
        "HEAD" => Method::Head,
        "" => return Err(RequestError::Malformed),
        _ => return Err(RequestError::MethodNotAllowed),
    };
    // Browsers percent-encode everything else, and rejecting control characters here
    // means a target can never smuggle a line break into a response header.
    if !target.starts_with('/') || !target.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(RequestError::Malformed);
    }
    Ok(Request { method, target: target.to_string() })
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|window| window == needle)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    MovedPermanently,
    BadRequest,
    NotFound,
    MethodNotAllowed,
    HeaderTooLarge,
    InternalError,
    Unavailable,
    VersionNotSupported,
}

impl Status {
    pub fn code(self) -> u16 {
        match self {
            Status::Ok => 200,
            Status::MovedPermanently => 301,
            Status::BadRequest => 400,
            Status::NotFound => 404,
            Status::MethodNotAllowed => 405,
            Status::HeaderTooLarge => 431,
            Status::InternalError => 500,
            Status::Unavailable => 503,
            Status::VersionNotSupported => 505,
        }
    }

    pub fn reason(self) -> &'static str {
        match self {
            Status::Ok => "OK",
            Status::MovedPermanently => "Moved Permanently",
            Status::BadRequest => "Bad Request",
            Status::NotFound => "Not Found",
            Status::MethodNotAllowed => "Method Not Allowed",
            Status::HeaderTooLarge => "Request Header Fields Too Large",
            Status::InternalError => "Internal Server Error",
            Status::Unavailable => "Service Unavailable",
            Status::VersionNotSupported => "HTTP Version Not Supported",
        }
    }
}

pub enum Body {
    Bytes(Vec<u8>),
    File { file: File, len: u64 },
}

pub struct Response {
    pub status: Status,
    pub content_type: &'static str,
    pub extra_headers: Vec<(&'static str, String)>,
    pub body: Body,
}

impl Response {
    /// A plain-text response whose body is the status line, e.g. `404 Not Found`.
    pub fn plain(status: Status) -> Self {
        Self {
            status,
            content_type: "text/plain; charset=utf-8",
            extra_headers: Vec::new(),
            body: Body::Bytes(format!("{} {}\n", status.code(), status.reason()).into_bytes()),
        }
    }

    pub fn file(status: Status, file: File, len: u64, content_type: &'static str) -> Self {
        Self { status, content_type, extra_headers: Vec::new(), body: Body::File { file, len } }
    }

    pub fn redirect(location: String) -> Self {
        let mut response = Self::plain(Status::MovedPermanently);
        response.extra_headers.push(("Location", location));
        response
    }

    pub fn method_not_allowed() -> Self {
        let mut response = Self::plain(Status::MethodNotAllowed);
        response.extra_headers.push(("Allow", "GET, HEAD".to_string()));
        response
    }

    fn content_length(&self) -> u64 {
        match &self.body {
            Body::Bytes(bytes) => bytes.len() as u64,
            Body::File { len, .. } => *len,
        }
    }

    /// Writes the response. With `head_only`, the headers are identical (including
    /// `Content-Length`) but the body is omitted, as `HEAD` requires.
    pub fn write_to(self, writer: &mut impl Write, head_only: bool) -> io::Result<()> {
        let mut head = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n",
            self.status.code(),
            self.status.reason(),
            self.content_type,
            self.content_length(),
        );
        for (name, value) in &self.extra_headers {
            head.push_str(name);
            head.push_str(": ");
            head.push_str(value);
            head.push_str("\r\n");
        }
        head.push_str("\r\n");
        writer.write_all(head.as_bytes())?;
        if !head_only {
            match self.body {
                Body::Bytes(bytes) => writer.write_all(&bytes)?,
                Body::File { file, len } => {
                    io::copy(&mut file.take(len), writer)?;
                }
            }
        }
        writer.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reader that hands out one byte per `read` call, to exercise split terminators.
    struct OneByte<'a>(&'a [u8]);

    impl Read for OneByte<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.0.split_first() {
                Some((first, rest)) if !buf.is_empty() => {
                    buf[0] = *first;
                    self.0 = rest;
                    Ok(1)
                }
                _ => Ok(0),
            }
        }
    }

    fn parse(line: &str) -> Result<Request, RequestError> {
        parse_request(format!("{line}\r\nHost: x\r\n\r\n").as_bytes())
    }

    #[test]
    fn reads_head_and_drops_the_rest() {
        let mut input: &[u8] = b"GET / HTTP/1.1\r\nHost: x\r\n\r\nBODY";
        assert_eq!(read_head(&mut input).unwrap(), b"GET / HTTP/1.1\r\nHost: x\r\n\r\n");
    }

    #[test]
    fn reads_head_split_across_reads() {
        let raw = b"GET /a HTTP/1.1\r\nHost: x\r\n\r\n";
        assert_eq!(read_head(&mut OneByte(raw)).unwrap(), raw);
    }

    #[test]
    fn head_cut_off_is_closed() {
        let mut input: &[u8] = b"GET / HTTP/1.1\r\nHost: x\r\n";
        assert!(matches!(read_head(&mut input), Err(ReadHeadError::Closed)));
    }

    #[test]
    fn oversized_head_is_rejected() {
        let mut raw = b"GET / HTTP/1.1\r\n".to_vec();
        raw.extend(std::iter::repeat_n(b'a', MAX_HEAD + 10));
        raw.extend_from_slice(b"\r\n\r\n");
        assert!(matches!(read_head(&mut raw.as_slice()), Err(ReadHeadError::TooLarge)));
    }

    #[test]
    fn parses_get_and_head() {
        assert_eq!(
            parse("GET /posts/?page=2 HTTP/1.1"),
            Ok(Request { method: Method::Get, target: "/posts/?page=2".into() })
        );
        assert_eq!(parse("HEAD / HTTP/1.0").unwrap().method, Method::Head);
    }

    #[test]
    fn other_methods_are_not_allowed() {
        for method in ["POST", "PUT", "DELETE", "OPTIONS", "get"] {
            assert_eq!(parse(&format!("{method} / HTTP/1.1")), Err(RequestError::MethodNotAllowed), "{method}");
        }
    }

    #[test]
    fn malformed_request_lines_are_rejected() {
        for line in [
            "",
            "GET",
            "GET /",
            "GET  / HTTP/1.1",
            "GET / HTTP/1.1 extra",
            "GET / FTP/1.0",
            "GET http://example.com/ HTTP/1.1",
            "GET * HTTP/1.1",
        ] {
            assert_eq!(parse(line), Err(RequestError::Malformed), "{line:?}");
        }
    }

    #[test]
    fn targets_with_control_or_non_ascii_bytes_are_rejected() {
        assert_eq!(parse("GET /a\nSet-Cookie:x HTTP/1.1"), Err(RequestError::Malformed));
        assert_eq!(parse("GET /a\tb HTTP/1.1"), Err(RequestError::Malformed));
        assert_eq!(parse("GET /caf\u{e9} HTTP/1.1"), Err(RequestError::Malformed));
    }

    #[test]
    fn missing_line_ending_is_malformed() {
        assert_eq!(parse_request(b"GET / HTTP/1.1"), Err(RequestError::Malformed));
    }

    #[test]
    fn other_http_versions_are_not_supported() {
        assert_eq!(parse("GET / HTTP/2.0"), Err(RequestError::VersionNotSupported));
        assert_eq!(parse("GET / HTTP/0.9"), Err(RequestError::VersionNotSupported));
    }

    #[test]
    fn writes_full_response() {
        let mut out = Vec::new();
        Response::plain(Status::NotFound).write_to(&mut out, false).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with("HTTP/1.1 404 Not Found\r\n"), "{text}");
        assert!(text.contains("\r\nContent-Type: text/plain; charset=utf-8\r\n"));
        assert!(text.contains("\r\nContent-Length: 14\r\n"));
        assert!(text.contains("\r\nConnection: close\r\n"));
        assert!(text.ends_with("\r\n\r\n404 Not Found\n"));
    }

    #[test]
    fn head_only_keeps_length_but_drops_body() {
        let mut out = Vec::new();
        Response::plain(Status::NotFound).write_to(&mut out, true).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("\r\nContent-Length: 14\r\n"));
        assert!(text.ends_with("\r\n\r\n"));
    }

    #[test]
    fn extra_headers_are_written() {
        let mut out = Vec::new();
        Response::redirect("hello/".into()).write_to(&mut out, false).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with("HTTP/1.1 301 Moved Permanently\r\n"));
        assert!(text.contains("\r\nLocation: hello/\r\n"));
    }
}

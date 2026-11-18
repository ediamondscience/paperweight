use std::fmt;
use std::io::Write;
use std::net::TcpListener;
use std::num::{NonZeroU8, NonZeroU16, ParseIntError};
use std::str::FromStr;
use std::time::Duration;

fn main() {
    let settings = read_args().unwrap_or_else(|err| {
        eprintln!("paperweight: {err}");
        std::process::exit(2);
    });
    let port = settings.port.get();
    let listener = TcpListener::bind(("127.0.0.1", port)).unwrap_or_else(|err| {
        eprintln!("paperweight: can't listen on 127.0.0.1:{port} ({err})");
        std::process::exit(1);
    });
    println!("paperweight: listening on http://127.0.0.1:{port}");

    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));

        let _ = stream.read_timeout();

        let body = "hello from paperweight\n";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContentType: text/plain\r\nContentLength: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
    }
}

#[derive(Debug, PartialEq)]
struct Settings {
    postdir: String,
    url: String,
    title: String,
    threads: NonZeroU16,
    port: NonZeroU16,
    queue: NonZeroU8,
}

impl Settings {
    /// `url` is required and has no sensible default; everything else does.
    fn new(url: String) -> Self {
        Self {
            postdir: String::from("./posts"),
            url,
            title: String::from("My Site"),
            threads: NonZeroU16::new(8).unwrap(),
            port: NonZeroU16::new(8080).unwrap(),
            queue: NonZeroU8::new(255).unwrap(),
        }
    }
}

#[derive(Debug, PartialEq)]
enum ArgError {
    UnknownFlag(String),
    MissingFlag(&'static str),
    MissingValue(&'static str),
    InvalidValue {
        flag: &'static str,
        raw: String,
        source: ParseIntError,
        expected: &'static str,
    },
}

impl fmt::Display for ArgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ArgError::UnknownFlag(flag) => write!(f, "unknown flag: {flag}"),
            ArgError::MissingFlag(flag) => write!(f, "{flag} is required"),
            ArgError::MissingValue(flag) => write!(f, "{flag}: missing value"),
            ArgError::InvalidValue { flag, raw, source, expected } => {
                write!(f, "{flag}: invalid value '{raw}' ({source}); expected {expected}")
            }
        }
    }
}

impl std::error::Error for ArgError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ArgError::InvalidValue { source, .. } => Some(source),
            _ => None,
        }
    }
}

fn read_args() -> Result<Settings, ArgError> {
    parse_args(std::env::args().skip(1))
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Settings, ArgError> {
    let mut args = args.into_iter();
    // url is filled in after the loop, once we know --url was given.
    let mut settings = Settings::new(String::new());
    let mut url = None;
    const POST_DIR_FLAG: &str = "--posts";
    const URL_FLAG: &str = "--url";
    const TITLE_FLAG: &str = "--title";
    const THREADS_FLAG: &str = "--threads";
    const PORT_FLAG: &str = "--port";
    const QUEUE_FLAG: &str = "--queue";
    const U16_RANGE: &str = "1-65535";
    const U8_RANGE: &str = "1-255";

    while let Some(arg) = args.next() {
        match arg.as_str() {
            POST_DIR_FLAG => settings.postdir = next_value(&mut args, POST_DIR_FLAG)?,
            URL_FLAG => {
                let value = next_value(&mut args, URL_FLAG)?;
                if value.trim().is_empty() {
                    return Err(ArgError::MissingValue(URL_FLAG));
                }
                url = Some(value);
            }
            TITLE_FLAG => settings.title = next_value(&mut args, TITLE_FLAG)?,
            THREADS_FLAG => {
                settings.threads = parse_number(THREADS_FLAG, next_value(&mut args, THREADS_FLAG)?, U16_RANGE)?
            }
            PORT_FLAG => {
                settings.port = parse_number(PORT_FLAG, next_value(&mut args, PORT_FLAG)?, U16_RANGE)?
            }
            QUEUE_FLAG => {
                settings.queue = parse_number(QUEUE_FLAG, next_value(&mut args, QUEUE_FLAG)?, U8_RANGE)?
            }
            _ => return Err(ArgError::UnknownFlag(arg)),
        }
    }
    settings.url = url.ok_or(ArgError::MissingFlag(URL_FLAG))?;
    Ok(settings)
}

fn next_value(
    args: &mut impl Iterator<Item = String>,
    flag: &'static str,
) -> Result<String, ArgError> {
    args.next().ok_or(ArgError::MissingValue(flag))
}

fn parse_number<T>(flag: &'static str, raw: String, expected: &'static str) -> Result<T, ArgError>
where
    T: FromStr<Err = ParseIntError>,
{
    raw.parse()
        .map_err(|source| ArgError::InvalidValue { flag, raw, source, expected })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::IntErrorKind;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    const URL: &str = "https://example.com";

    fn parse(list: &[&str]) -> Result<Settings, ArgError> {
        parse_args(args(list))
    }

    /// Like `parse`, but supplies the required `--url` first.
    fn parse_with_url(list: &[&str]) -> Result<Settings, ArgError> {
        parse_args(args(&["--url", URL]).into_iter().chain(args(list)))
    }

    fn nz16(n: u16) -> NonZeroU16 {
        NonZeroU16::new(n).unwrap()
    }

    fn nz8(n: u8) -> NonZeroU8 {
        NonZeroU8::new(n).unwrap()
    }

    /// Asserts the result is an InvalidValue for `flag` and returns the parse error kind.
    fn invalid_kind(result: Result<Settings, ArgError>, flag: &str) -> IntErrorKind {
        match result {
            Err(ArgError::InvalidValue { flag: f, source, .. }) if f == flag => source.kind().clone(),
            other => panic!("expected InvalidValue for {flag}, got {other:?}"),
        }
    }

    // ---- defaults ----

    #[test]
    fn default_settings() {
        let settings = Settings::new(URL.into());
        assert_eq!(settings.postdir, "./posts");
        assert_eq!(settings.url, URL);
        assert_eq!(settings.title, "My Site");
        assert_eq!(settings.threads.get(), 8);
        assert_eq!(settings.port.get(), 8080);
        assert_eq!(settings.queue.get(), 255);
    }

    #[test]
    fn only_url_gives_defaults() {
        assert_eq!(parse_with_url(&[]), Ok(Settings::new(URL.into())));
    }

    // ---- successful parsing ----

    #[test]
    fn parses_every_flag() {
        let settings = parse(&[
            "--posts", "/srv/posts",
            "--url", "https://example.com",
            "--title", "Paperweight",
            "--threads", "4",
            "--port", "3000",
            "--queue", "16",
        ]);
        assert_eq!(
            settings,
            Ok(Settings {
                postdir: "/srv/posts".into(),
                url: "https://example.com".into(),
                title: "Paperweight".into(),
                threads: nz16(4),
                port: nz16(3000),
                queue: nz8(16),
            })
        );
    }

    #[test]
    fn unspecified_flags_keep_defaults() {
        assert_eq!(
            parse_with_url(&["--port", "9000"]),
            Ok(Settings { port: nz16(9000), ..Settings::new(URL.into()) })
        );
    }

    #[test]
    fn flag_order_does_not_matter() {
        let a = parse(&["--port", "9000", "--url", URL, "--title", "X"]);
        let b = parse(&["--title", "X", "--port", "9000", "--url", URL]);
        assert!(a.is_ok());
        assert_eq!(a, b);
    }

    #[test]
    fn last_repeated_flag_wins() {
        let settings = parse_with_url(&["--port", "1000", "--port", "2000", "--url", "https://b.example"]).unwrap();
        assert_eq!(settings.port.get(), 2000);
        assert_eq!(settings.url, "https://b.example");
    }

    #[test]
    fn string_values_with_spaces_are_kept_whole() {
        let settings = parse_with_url(&["--title", "My Cool Blog"]).unwrap();
        assert_eq!(settings.title, "My Cool Blog");
    }

    #[test]
    fn numeric_bounds_parse() {
        let settings = parse_with_url(&["--threads", "1", "--port", "65535", "--queue", "255"]).unwrap();
        assert_eq!(settings.threads.get(), 1);
        assert_eq!(settings.port.get(), u16::MAX);
        assert_eq!(settings.queue.get(), u8::MAX);
    }

    #[test]
    fn next_value_takes_the_next_item() {
        let mut it = args(&["a", "b"]).into_iter();
        assert_eq!(next_value(&mut it, "--x"), Ok("a".into()));
        assert_eq!(next_value(&mut it, "--x"), Ok("b".into()));
        assert_eq!(next_value(&mut it, "--x"), Err(ArgError::MissingValue("--x")));
    }

    #[test]
    fn parse_number_parses_valid_input() {
        let n: NonZeroU16 = parse_number("--port", "8080".into(), "1-65535").unwrap();
        assert_eq!(n.get(), 8080);
        let q: NonZeroU8 = parse_number("--queue", "1".into(), "1-255").unwrap();
        assert_eq!(q.get(), 1);
    }

    // ---- errors ----

    #[test]
    fn url_is_required() {
        assert_eq!(parse(&[]), Err(ArgError::MissingFlag("--url")));
        assert_eq!(parse(&["--port", "9000"]), Err(ArgError::MissingFlag("--url")));
    }

    #[test]
    fn empty_url_is_rejected() {
        assert_eq!(parse(&["--url", ""]), Err(ArgError::MissingValue("--url")));
        assert_eq!(parse(&["--url", "   "]), Err(ArgError::MissingValue("--url")));
    }

    #[test]
    fn unknown_flag_is_rejected() {
        assert_eq!(parse(&["--nope"]), Err(ArgError::UnknownFlag("--nope".into())));
    }

    #[test]
    fn bare_value_without_flag_is_rejected() {
        assert_eq!(parse(&["8080"]), Err(ArgError::UnknownFlag("8080".into())));
    }

    #[test]
    fn missing_value_is_rejected_for_every_flag() {
        for flag in ["--posts", "--url", "--title", "--threads", "--port", "--queue"] {
            assert_eq!(parse(&[flag]), Err(ArgError::MissingValue(flag)), "flag {flag}");
        }
    }

    #[test]
    fn zero_is_rejected_for_numeric_flags() {
        for flag in ["--threads", "--port", "--queue"] {
            assert_eq!(invalid_kind(parse(&[flag, "0"]), flag), IntErrorKind::Zero, "flag {flag}");
        }
    }

    #[test]
    fn out_of_range_numbers_are_rejected() {
        assert_eq!(invalid_kind(parse(&["--port", "65536"]), "--port"), IntErrorKind::PosOverflow);
        assert_eq!(invalid_kind(parse(&["--threads", "65536"]), "--threads"), IntErrorKind::PosOverflow);
        assert_eq!(invalid_kind(parse(&["--queue", "256"]), "--queue"), IntErrorKind::PosOverflow);
    }

    #[test]
    fn negative_and_non_numeric_values_are_rejected() {
        assert_eq!(invalid_kind(parse(&["--port", "-1"]), "--port"), IntErrorKind::InvalidDigit);
        assert_eq!(invalid_kind(parse(&["--port", "abc"]), "--port"), IntErrorKind::InvalidDigit);
        assert_eq!(invalid_kind(parse(&["--port", ""]), "--port"), IntErrorKind::Empty);
    }

    #[test]
    fn first_error_stops_parsing() {
        assert_eq!(
            parse(&["--bogus", "--port", "0"]),
            Err(ArgError::UnknownFlag("--bogus".into()))
        );
    }

    #[test]
    fn error_messages_are_readable() {
        assert_eq!(
            ArgError::UnknownFlag("--nope".into()).to_string(),
            "unknown flag: --nope"
        );
        assert_eq!(ArgError::MissingValue("--port").to_string(), "--port: missing value");
        assert_eq!(ArgError::MissingFlag("--url").to_string(), "--url is required");
        assert_eq!(
            parse(&["--queue", "0"]).unwrap_err().to_string(),
            "--queue: invalid value '0' (number would be zero for non-zero type); expected 1-255"
        );
    }
}

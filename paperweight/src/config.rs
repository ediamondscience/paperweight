//! `paperweight.conf`: the one configuration file shared by the server and the builder
//! (DECISIONS #24).
//!
//! The format is one `key = value` per line. Blank lines and lines whose first
//! non-blank character is `#` are ignored. There is no quoting and no inline comments:
//! everything after the first `=` (trimmed) is the value, so `title = C# Weekly` works.

use std::fmt;
use std::io;
use std::num::{NonZeroU8, NonZeroU16, ParseIntError};
use std::path::{Path, PathBuf};
use std::str::FromStr;

pub const FILE_NAME: &str = "paperweight.conf";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Public base URL of the site. Required; not validated beyond being non-empty
    /// (DECISIONS #13, #24).
    pub url: String,
    pub title: String,
    pub port: NonZeroU16,
    pub threads: NonZeroU16,
    pub queue: NonZeroU8,
}

impl Config {
    /// A config with the given `url` and every other key at its default.
    pub fn with_url(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            title: String::from("My Site"),
            port: NonZeroU16::new(8080).unwrap(),
            threads: NonZeroU16::new(8).unwrap(),
            queue: NonZeroU8::new(255).unwrap(),
        }
    }
}

#[derive(Debug)]
pub enum ConfigError {
    Read { path: PathBuf, source: io::Error },
    Syntax { line: usize },
    UnknownKey { line: usize, key: String },
    DuplicateKey { line: usize, key: &'static str },
    EmptyValue { line: usize, key: &'static str },
    InvalidValue {
        line: usize,
        key: &'static str,
        raw: String,
        source: ParseIntError,
        expected: &'static str,
    },
    MissingKey(&'static str),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Read { path, source } => {
                write!(f, "can't read {}: {source}", path.display())
            }
            ConfigError::Syntax { line } => {
                write!(f, "{FILE_NAME} line {line}: expected `key = value`")
            }
            ConfigError::UnknownKey { line, key } => {
                write!(f, "{FILE_NAME} line {line}: unknown key `{key}`")
            }
            ConfigError::DuplicateKey { line, key } => {
                write!(f, "{FILE_NAME} line {line}: `{key}` is set more than once")
            }
            ConfigError::EmptyValue { line, key } => {
                write!(f, "{FILE_NAME} line {line}: `{key}` has no value")
            }
            ConfigError::InvalidValue { line, key, raw, source, expected } => write!(
                f,
                "{FILE_NAME} line {line}: invalid {key} '{raw}' ({source}); expected {expected}"
            ),
            ConfigError::MissingKey(key) => write!(f, "{FILE_NAME}: `{key}` is required"),
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ConfigError::Read { source, .. } => Some(source),
            ConfigError::InvalidValue { source, .. } => Some(source),
            _ => None,
        }
    }
}

const KEYS: [&str; 5] = ["url", "title", "port", "threads", "queue"];
const U16_RANGE: &str = "1-65535";
const U8_RANGE: &str = "1-255";

/// Reads and parses the config file at `path`.
pub fn load(path: &Path) -> Result<Config, ConfigError> {
    let text = std::fs::read_to_string(path)
        .map_err(|source| ConfigError::Read { path: path.to_path_buf(), source })?;
    parse(&text)
}

pub fn parse(text: &str) -> Result<Config, ConfigError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut url = None;
    let mut title = None;
    let mut port = None;
    let mut threads = None;
    let mut queue = None;

    for (index, raw_line) in text.lines().enumerate() {
        let line = index + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let (key, value) = trimmed.split_once('=').ok_or(ConfigError::Syntax { line })?;
        let (key, value) = (key.trim(), value.trim());
        let key: &'static str = KEYS
            .iter()
            .find(|known| **known == key)
            .ok_or_else(|| ConfigError::UnknownKey { line, key: key.to_string() })?;
        if value.is_empty() {
            return Err(ConfigError::EmptyValue { line, key });
        }
        match key {
            "url" => set(&mut url, value.to_string(), line, key)?,
            "title" => set(&mut title, value.to_string(), line, key)?,
            "port" => set(&mut port, parse_number(value, line, key, U16_RANGE)?, line, key)?,
            "threads" => set(&mut threads, parse_number(value, line, key, U16_RANGE)?, line, key)?,
            "queue" => set(&mut queue, parse_number(value, line, key, U8_RANGE)?, line, key)?,
            _ => unreachable!("every entry in KEYS is matched"),
        }
    }

    let mut config = Config::with_url(url.ok_or(ConfigError::MissingKey("url"))?);
    if let Some(title) = title {
        config.title = title;
    }
    if let Some(port) = port {
        config.port = port;
    }
    if let Some(threads) = threads {
        config.threads = threads;
    }
    if let Some(queue) = queue {
        config.queue = queue;
    }
    Ok(config)
}

fn set<T>(slot: &mut Option<T>, value: T, line: usize, key: &'static str) -> Result<(), ConfigError> {
    if slot.is_some() {
        return Err(ConfigError::DuplicateKey { line, key });
    }
    *slot = Some(value);
    Ok(())
}

fn parse_number<T>(raw: &str, line: usize, key: &'static str, expected: &'static str) -> Result<T, ConfigError>
where
    T: FromStr<Err = ParseIntError>,
{
    raw.parse().map_err(|source| ConfigError::InvalidValue {
        line,
        key,
        raw: raw.to_string(),
        source,
        expected,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::IntErrorKind;

    const URL: &str = "https://example.com";

    fn nz16(n: u16) -> NonZeroU16 {
        NonZeroU16::new(n).unwrap()
    }

    fn invalid_kind(result: Result<Config, ConfigError>, want_key: &str) -> IntErrorKind {
        match result {
            Err(ConfigError::InvalidValue { key, source, .. }) if key == want_key => *source.kind(),
            other => panic!("expected InvalidValue for {want_key}, got {other:?}"),
        }
    }

    // ---- defaults ----

    #[test]
    fn defaults() {
        let config = Config::with_url(URL);
        assert_eq!(config.url, URL);
        assert_eq!(config.title, "My Site");
        assert_eq!(config.port.get(), 8080);
        assert_eq!(config.threads.get(), 8);
        assert_eq!(config.queue.get(), 255);
    }

    #[test]
    fn only_url_gives_defaults() {
        assert_eq!(parse("url = https://example.com").unwrap(), Config::with_url(URL));
    }

    // ---- successful parsing ----

    #[test]
    fn parses_every_key() {
        let text = "\
url = https://blog.example.com
title = Paperweight
port = 3000
threads = 4
queue = 16
";
        assert_eq!(
            parse(text).unwrap(),
            Config {
                url: "https://blog.example.com".into(),
                title: "Paperweight".into(),
                port: nz16(3000),
                threads: nz16(4),
                queue: NonZeroU8::new(16).unwrap(),
            }
        );
    }

    #[test]
    fn unspecified_keys_keep_defaults() {
        assert_eq!(
            parse("url = https://example.com\nport = 9000").unwrap(),
            Config { port: nz16(9000), ..Config::with_url(URL) }
        );
    }

    #[test]
    fn key_order_does_not_matter() {
        let a = parse("port = 9000\nurl = https://example.com\ntitle = X").unwrap();
        let b = parse("title = X\nurl = https://example.com\nport = 9000").unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn comments_blank_lines_and_whitespace_are_ignored() {
        let text = "\n# my blog\n   # indented comment\n\n  url   =   https://example.com  \n\t\n";
        assert_eq!(parse(text).unwrap(), Config::with_url(URL));
    }

    #[test]
    fn hash_inside_a_value_is_kept() {
        let config = parse("url = https://example.com\ntitle = C# Weekly #12").unwrap();
        assert_eq!(config.title, "C# Weekly #12");
    }

    #[test]
    fn value_may_contain_equals_signs() {
        let config = parse("url = https://example.com/?a=b").unwrap();
        assert_eq!(config.url, "https://example.com/?a=b");
    }

    #[test]
    fn values_with_spaces_are_kept_whole() {
        let config = parse("url = https://example.com\ntitle = My Cool Blog").unwrap();
        assert_eq!(config.title, "My Cool Blog");
    }

    #[test]
    fn crlf_line_endings_and_bom_are_accepted() {
        let config = parse("\u{feff}url = https://example.com\r\ntitle = X\r\n").unwrap();
        assert_eq!(config.url, URL);
        assert_eq!(config.title, "X");
    }

    #[test]
    fn numeric_bounds_parse() {
        let config = parse("url = x\nthreads = 1\nport = 65535\nqueue = 255").unwrap();
        assert_eq!(config.threads.get(), 1);
        assert_eq!(config.port.get(), u16::MAX);
        assert_eq!(config.queue.get(), u8::MAX);
    }

    // ---- errors ----

    #[test]
    fn url_is_required() {
        assert!(matches!(parse(""), Err(ConfigError::MissingKey("url"))));
        assert!(matches!(parse("port = 9000"), Err(ConfigError::MissingKey("url"))));
    }

    #[test]
    fn empty_values_are_rejected() {
        assert!(matches!(parse("url ="), Err(ConfigError::EmptyValue { line: 1, key: "url" })));
        assert!(matches!(
            parse("url = x\ntitle =   "),
            Err(ConfigError::EmptyValue { line: 2, key: "title" })
        ));
    }

    #[test]
    fn line_without_equals_is_a_syntax_error() {
        assert!(matches!(parse("url = x\njust some words"), Err(ConfigError::Syntax { line: 2 })));
    }

    #[test]
    fn unknown_keys_are_rejected() {
        match parse("url = x\nprot = 80") {
            Err(ConfigError::UnknownKey { line: 2, key }) => assert_eq!(key, "prot"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn keys_are_case_sensitive() {
        assert!(matches!(parse("URL = x"), Err(ConfigError::UnknownKey { .. })));
    }

    #[test]
    fn duplicate_keys_are_rejected() {
        assert!(matches!(
            parse("url = a\nport = 1\nport = 2"),
            Err(ConfigError::DuplicateKey { line: 3, key: "port" })
        ));
    }

    #[test]
    fn zero_is_rejected_for_numeric_keys() {
        for key in ["threads", "port", "queue"] {
            let text = format!("url = x\n{key} = 0");
            assert_eq!(invalid_kind(parse(&text), key), IntErrorKind::Zero, "key {key}");
        }
    }

    #[test]
    fn out_of_range_numbers_are_rejected() {
        assert_eq!(invalid_kind(parse("url = x\nport = 65536"), "port"), IntErrorKind::PosOverflow);
        assert_eq!(invalid_kind(parse("url = x\nthreads = 65536"), "threads"), IntErrorKind::PosOverflow);
        assert_eq!(invalid_kind(parse("url = x\nqueue = 256"), "queue"), IntErrorKind::PosOverflow);
    }

    #[test]
    fn negative_and_non_numeric_values_are_rejected() {
        assert_eq!(invalid_kind(parse("url = x\nport = -1"), "port"), IntErrorKind::InvalidDigit);
        assert_eq!(invalid_kind(parse("url = x\nport = abc"), "port"), IntErrorKind::InvalidDigit);
    }

    #[test]
    fn first_error_stops_parsing() {
        assert!(matches!(parse("bogus = 1\nport = 0"), Err(ConfigError::UnknownKey { line: 1, .. })));
    }

    #[test]
    fn missing_file_is_a_read_error() {
        let path = Path::new("/definitely/not/here/paperweight.conf");
        assert!(matches!(load(path), Err(ConfigError::Read { .. })));
    }

    #[test]
    fn error_messages_are_readable() {
        assert_eq!(
            parse("url = x\nprot = 80").unwrap_err().to_string(),
            "paperweight.conf line 2: unknown key `prot`"
        );
        assert_eq!(parse("").unwrap_err().to_string(), "paperweight.conf: `url` is required");
        assert_eq!(
            parse("url = x\nqueue = 0").unwrap_err().to_string(),
            "paperweight.conf line 2: invalid queue '0' (number would be zero for non-zero type); expected 1-255"
        );
    }
}

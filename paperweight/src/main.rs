use std::fmt;
use std::io;
use std::net::TcpListener;

use paperweight::config::{self, ConfigError};
use paperweight::data_dir;
use paperweight::server;

const USAGE: &str = "usage: paperweight <data-dir>";

fn main() {
    if let Err(err) = run() {
        eprintln!("paperweight: {err}");
        std::process::exit(err.exit_code());
    }
}

fn run() -> Result<(), MainError> {
    let data = data_dir::from_args(std::env::args().skip(1)).map_err(MainError::Usage)?;
    let config = config::load(&data.config()).map_err(MainError::Config)?;
    let port = config.port.get();
    let listener =
        TcpListener::bind(("127.0.0.1", port)).map_err(|source| MainError::Bind { port, source })?;
    println!("paperweight: serving {} on http://127.0.0.1:{port}", data.site().display());
    server::run(listener, data.site(), config.threads, config.queue).map_err(MainError::Serve)
}

#[derive(Debug)]
enum MainError {
    Usage(String),
    Config(ConfigError),
    Bind { port: u16, source: io::Error },
    Serve(io::Error),
}

impl MainError {
    fn exit_code(&self) -> i32 {
        match self {
            MainError::Usage(_) | MainError::Config(_) => 2,
            MainError::Bind { .. } | MainError::Serve(_) => 1,
        }
    }
}

impl fmt::Display for MainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MainError::Usage(problem) => write!(f, "{problem}\n{USAGE}"),
            MainError::Config(err) => write!(f, "{err}"),
            MainError::Bind { port, source } => write!(f, "can't listen on 127.0.0.1:{port} ({source})"),
            MainError::Serve(err) => write!(f, "server stopped: {err}"),
        }
    }
}

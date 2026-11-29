// No unsafe code in the server, ever (DECISIONS #31).
#![forbid(unsafe_code)]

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
    let listener = TcpListener::bind(server::ADDRESS).map_err(MainError::Bind)?;
    println!("paperweight: serving {} on http://{}", data.site().display(), server::ADDRESS);
    server::run(listener, data.site(), config.threads, config.queue).map_err(MainError::Serve)
}

#[derive(Debug)]
enum MainError {
    Usage(String),
    Config(ConfigError),
    Bind(io::Error),
    Serve(io::Error),
}

impl MainError {
    fn exit_code(&self) -> i32 {
        match self {
            MainError::Usage(_) | MainError::Config(_) => 2,
            MainError::Bind(_) | MainError::Serve(_) => 1,
        }
    }
}

impl fmt::Display for MainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MainError::Usage(problem) => write!(f, "{problem}\n{USAGE}"),
            MainError::Config(err) => write!(f, "{err}"),
            MainError::Bind(err) => write!(f, "can't listen on {} ({err})", server::ADDRESS),
            MainError::Serve(err) => write!(f, "server stopped: {err}"),
        }
    }
}

use paperweight::data_dir;
use paperweight_build::build::{self, BuildError, Outcome};

const USAGE: &str = "usage: paperweight-build <data-dir>";

fn main() {
    let data = match data_dir::from_args(std::env::args().skip(1)) {
        Ok(data) => data,
        Err(problem) => {
            eprintln!("paperweight-build: {problem}\n{USAGE}");
            std::process::exit(2);
        }
    };
    match build::update_and_build(&data) {
        Ok(Outcome::UpToDate { commit }) => {
            println!("paperweight-build: up to date at {}", short(&commit));
        }
        Ok(Outcome::Busy) => {
            println!("paperweight-build: another build is already running");
        }
        Ok(Outcome::Built(report)) => {
            for warning in &report.warnings {
                eprintln!("paperweight-build: warning: {warning}");
            }
            println!(
                "paperweight-build: built {}: {} ({} rendered, {} from cache)",
                short(&report.commit),
                count(report.posts, "post"),
                count(report.rendered, "Markdown file"),
                report.cached
            );
        }
        Err(err) => {
            eprintln!("paperweight-build: {err}");
            let code = match err {
                BuildError::Config(_) | BuildError::NoRepo(_) => 2,
                _ => 1,
            };
            std::process::exit(code);
        }
    }
}

fn count(n: usize, noun: &str) -> String {
    if n == 1 { format!("1 {noun}") } else { format!("{n} {noun}s") }
}

fn short(commit: &str) -> &str {
    &commit[..commit.len().min(12)]
}

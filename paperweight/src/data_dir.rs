//! The data directory layout shared by both programs (DECISIONS #25).
//!
//! ```text
//! <data>/
//! ├── repo/                 git clone of the posts repo (contains paperweight.conf)
//! ├── site -> builds/<id>   symlink to the current build; the only thing the server serves
//! └── builds/               builder-private: build outputs, render cache, state, lock
//! ```

use std::path::{Path, PathBuf};

use crate::config;

/// Parses a program's command line. The only argument is the data directory
/// (DECISIONS #25); everything else lives in `paperweight.conf` (DECISIONS #24).
/// The error is a short description of what's wrong, for `main` to print with usage.
pub fn from_args(args: impl IntoIterator<Item = String>) -> Result<DataDir, String> {
    let mut args = args.into_iter();
    let data = match args.next() {
        None => return Err("missing data directory".into()),
        Some(arg) if arg.starts_with('-') => return Err(format!("unknown option: {arg}")),
        Some(arg) => DataDir::new(arg),
    };
    if let Some(extra) = args.next() {
        return Err(format!("unexpected argument: {extra}"));
    }
    Ok(data)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDir {
    root: PathBuf,
}

impl DataDir {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn repo(&self) -> PathBuf {
        self.root.join("repo")
    }

    pub fn config(&self) -> PathBuf {
        self.repo().join(config::FILE_NAME)
    }

    pub fn site(&self) -> PathBuf {
        self.root.join("site")
    }

    pub fn builds(&self) -> PathBuf {
        self.root.join("builds")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn takes_one_data_directory() {
        assert_eq!(from_args(args(&["/var/lib/paperweight"])), Ok(DataDir::new("/var/lib/paperweight")));
    }

    #[test]
    fn data_directory_is_required() {
        assert_eq!(from_args(args(&[])), Err("missing data directory".into()));
    }

    #[test]
    fn extra_arguments_are_rejected() {
        assert_eq!(from_args(args(&["/a", "/b"])), Err("unexpected argument: /b".into()));
    }

    #[test]
    fn options_are_rejected() {
        for arg in ["--port", "-h", "--help"] {
            assert_eq!(from_args(args(&[arg])), Err(format!("unknown option: {arg}")));
        }
    }

    #[test]
    fn layout() {
        let data = DataDir::new("/d");
        assert_eq!(data.repo(), Path::new("/d/repo"));
        assert_eq!(data.config(), Path::new("/d/repo/paperweight.conf"));
        assert_eq!(data.site(), Path::new("/d/site"));
        assert_eq!(data.builds(), Path::new("/d/builds"));
    }
}

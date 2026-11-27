//! The paperweight builder, as a library so `main` stays small and the integration tests
//! can drive it. All of the project's third-party dependencies live here, never in the
//! server (DECISIONS #23).

pub mod build;
pub mod feed;
pub mod git;
pub mod html;
pub mod links;
pub mod markdown;

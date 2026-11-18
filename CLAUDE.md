# CLAUDE.md

paperweight turns a git repo of Markdown posts into a static blog and serves it behind a
reverse proxy. It's written in Rust.

- **[README.md](README.md)** says what the project is, what it isn't, and how it's used.
- **[DECISIONS.md](DECISIONS.md)** records settled design decisions. They're binding.
  - Don't propose or implement anything that contradicts an entry unless the maintainer
    brings it up.
  - If a task seems to need a change to one, stop and say so.
  - When the maintainer makes a new design decision, add an entry following the format at
    the top of that file.

## Conventions

- Run `cargo test` before calling work done.
- Only `main` prints errors and exits. Everything else returns `Result` (DECISIONS #14).
- The server uses the standard library only. A new crate needs a README table entry
  explaining why (DECISIONS #12).
- Keep features minimal. If something adds request-time work or a dependency, question it
  first.

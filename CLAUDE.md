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

## Layout

This is a Cargo workspace with two packages (DECISIONS #23):

- `paperweight/` is the server. It has **no** third-party dependencies and no `unsafe`
  code, ever (DECISIONS #23, #31).
- `paperweight-build/` is the builder. All dependencies go here.

## Conventions

- Run `cargo test` from the repo root before calling work done. That covers both packages.
- After touching any `Cargo.toml`, run `cargo tree -p paperweight -e normal`. It must print
  only the `paperweight` line.
- Only `main` prints errors and exits. Everything else returns `Result` (DECISIONS #14).
- Any change to the builder's generated output needs a workspace version bump. The render
  cache and the "up to date" check are keyed on it. CI enforces this on branches: any
  change under `paperweight-build/` outside `tests/`, or to `Cargo.lock`, needs a version
  higher than main's.
- A new builder crate needs a README Dependencies table entry explaining why
  (DECISIONS #12).
- Packaging lives in `packaging/deb/` (DECISIONS #28). After changing it, rebuild the
  `.deb` and run `packaging/deb/test-in-docker.sh` on 22.04 and the newest Ubuntu.
- Releases are `v<version>` tags. The release workflow refuses a tag that doesn't match
  `Cargo.toml`.
- Security tests use fixed input lists, never random inputs, so failures reproduce. When
  a security bug turns up, add the input that found it to the matching list in
  `paperweight/tests/hostile_inputs.rs` or the hostile-content section of
  `paperweight-build/tests/build.rs`.
- The server runs in a tight systemd sandbox (DECISIONS #30, #32): no `/etc`, no IPv6,
  no traffic beyond `127.0.0.1`, no outgoing connections (`connect` is forbidden), no
  other programs. Check new server code against it.
- Keep features minimal. If something adds request-time work or a dependency, question it
  first.

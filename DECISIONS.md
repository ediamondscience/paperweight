# Decisions

This file records paperweight's settled design decisions and the reasons for them.

The project has a single maintainer (BDFL), who makes the final call. A decision here is
final unless a later entry replaces it. If you want something that contradicts an entry,
open an issue that makes the case for changing the decision itself. Please don't send a PR
that works around it.

**Format:** each entry gives the decision, why we made it, and the alternatives we rejected.
To change a decision:

- Add a new entry that names the one it replaces.
- Mark the old entry `Superseded by #N`. Leave its text as it was.

---

## 1. The name is paperweight

*2026-11-18*

**Decision:** The project, crate, binaries and all user-facing output use the name
`paperweight`.

**Why:** One name avoids confusion. "featherdown" was an earlier working name and has been
removed.

## 2. Build once, serve static files

*2026-11-18*

**Decision:** Markdown is converted to HTML once, when it changes. The server only serves
files that already exist in the site directory. Nothing is rendered when a request comes in.

**Why:**
- It keeps CPU and memory use low enough for the cheapest VPS.
- It removes a whole class of request-time bugs and vulnerabilities.

**Rejected:**
- Rendering on each request, with or without a cache. That puts the Markdown parser on the
  network-facing path and makes performance depend on traffic.

## 3. The builder and the server are separate programs

*2026-11-18*

**Decision:**
- `paperweight-build` fetches from git, parses Markdown and writes the site directory.
- `paperweight` serves the site directory.
- The server never runs git or the Markdown parser.

**Why:**
- The long-running, network-facing process stays as small as possible.
- It needs no write access and no dependencies beyond the standard library.
- A bug in the builder can't be reached from the network.

**Rejected:**
- A build thread inside the server. That means one fewer process to deploy, but the exposed
  process does far more work.

## 4. A git repo is the source of truth

*2026-11-18*

**Decision:** Posts live in a git repository. Publishing means `git push`.

**Why:**
- Developers already know the workflow.
- History comes for free, and post dates come from it (#7).
- There's no upload UI, admin panel or database to secure.

**Rejected:**
- Copying files onto the server with scp or rsync. That loses history and has no natural
  way to record dates.
- An admin web UI. It adds a large attack surface.

## 5. The builder polls with `git fetch`

*2026-11-18*

**Decision:** A systemd timer or cron job runs `paperweight-build` every few minutes. The
builder starts with a `git fetch` on a local clone. Push-based triggers are not part of
paperweight. Users can wire one up themselves, since the builder is just a command.

**Why:**
- Polling is cheap. A fetch that finds nothing new costs a few KB of traffic and a fraction
  of a second of CPU.
- It works with any git host.
- Nothing on the VPS has to accept incoming connections or hold credentials for a CI system.
- A post going live a few minutes late is fine for a blog.

**Rejected:**
- **GitHub Actions deploying over SSH:** stores a login key for the VPS in GitHub's secrets,
  and ties the project to GitHub.
- **A webhook endpoint on the server:** a new public endpoint that changes state on the
  server, which conflicts with #3.
- **A bare repo on the VPS that users push to:** requires SSH push access to be set up.
  Users can still do this themselves; we just don't depend on it.

## 6. Shell out to the system `git`

*2026-11-18*

**Decision:** The builder runs the `git` binary, for example `git fetch` and `git log`. It
doesn't link a git library.

**Why:**
- It adds no crates (see #12).
- `git` is already installed wherever developers work.
- Users can run the same commands to see exactly what the builder sees.

**Rejected:**
- `gix` or `git2`. Both add a large dependency tree, which works against the supply-chain
  goal.

## 7. Post dates come from git history

*2026-11-18*

**Decision:**
- **Published:** the date of the first commit that added the post.
- **Last edited:** the date of the most recent commit that touched the post's folder.
- The server's clone must have full history, not a shallow clone.

**Why:**
- There's no front matter to maintain.
- The dates reflect what actually happened.
- The date shown on the site can't drift away from the repo.

**Rejected:**
- **Front-matter dates:** extra syntax to maintain, and easy to get wrong.
- **File modification times:** reset whenever the repo is cloned or checked out, so they
  mean nothing on the server.

## 8. Titles and summaries come from the content

*2026-11-18*

**Decision:**
- **Title:** the first `# ` heading in Markdown. For HTML posts, `<title>`, falling back to
  the first `<h1>`. If there's neither, the folder name is used.
- **Summary** (used in the post list and RSS): the first paragraph.

**Why:** No extra syntax. A post reads the same in your editor, on GitHub and on the site.

**Rejected:**
- Front matter. It's another format to parse and document, and authors have to remember it.

## 9. Fixed HTML skeleton, styled only with CSS

*2026-11-18*

**Decision:** paperweight emits a fixed, semantic HTML structure (`<header>`, `<main>`,
`<article>`, `<time>`, `<footer>`). Users customize it only through their own CSS files.

**Why:**
- No template language to design, document, secure or maintain.
- CSS is enough to make a site look like its owner's.

**Rejected:**
- User-supplied HTML templates with placeholders. They're more flexible, but they bring
  template syntax, escaping rules and endless feature requests.

## 10. Markdown and HTML only

*2026-11-18*

**Decision:**
- A post is an `index.md` or an `index.html`.
- HTML posts are served as-is.
- Raw HTML inside Markdown is passed through, because the author is trusted.
- No other formats are supported, such as AsciiDoc, Org or reStructuredText.

**Why:** Each format means another parser and another set of edge cases. Markdown covers
the audience, and HTML is the escape hatch.

## 11. A reverse proxy handles network concerns

*2026-11-18*

**Decision:**
- paperweight binds to `127.0.0.1` and speaks plain HTTP/1.1.
- TLS, HTTP/2, compression, rate limiting and public exposure are the job of a reverse
  proxy such as Caddy.
- paperweight's own security job is narrow: never serve anything outside the site
  directory.

**Why:** Mature proxies already do these jobs better than we would. Leaving them out keeps
paperweight small and keeps us from telling users how to run their network.

**Rejected:**
- Built-in TLS or ACME support.

## 12. Only a few vetted dependencies

*2026-11-18*

**Decision:**
- Third-party crates are allowed only when writing the code ourselves would be large or
  risky, for example Markdown parsing.
- Every crate is pinned and listed in the README with the reason it's needed.
- The server should stay standard-library only.

**Why:** Supply-chain attacks are one of the problems paperweight exists to avoid. Every
dependency is code we're trusting on the user's behalf.

**Rejected:**
- **Strictly no dependencies:** a hand-written Markdown parser would be large, buggy and
  incomplete.
- **Adding crates freely:** that's how a project ends up with hundreds of transitive
  dependencies.

## 13. `--url` is required and not validated

*2026-11-18*

**Decision:**
- The server refuses to start without `--url`, and an empty value is rejected.
- Anything else is accepted as-is.

**Why:** RSS and other absolute links need the site's public URL. There's no reliable way
to check that a value matches the user's real domain from behind a proxy, so we don't try.
Requiring the flag means nobody gets broken links without noticing.

**Rejected:**
- A default such as `http://localhost`. It produces feeds that look fine locally and break
  in production.
- Checking that the URL resolves or is reachable.

## 14. Errors are values, reported in one place

*2026-11-18*

**Decision:**
- Parsing and setup code returns `Result` with a typed error.
- Only `main` prints errors and calls `std::process::exit`.
- Numeric config values use non-zero integer types where `0` would be meaningless.

**Why:**
- Every failure path can be unit tested.
- Error formatting stays in one place.
- Invalid states such as `--threads 0` can't be represented at all.

**Rejected:**
- Calling `process::exit` from helper functions. It's untestable, and error handling ends
  up scattered.

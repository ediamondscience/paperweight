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

*2026-11-18* · **Superseded by #24**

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

## 15. The builder uses pulldown-cmark for Markdown

*2026-11-24*

**Decision:** `paperweight-build` converts Markdown with
[pulldown-cmark](https://crates.io/crates/pulldown-cmark), using `default-features = false`
and the `html` feature. The server doesn't use it.

**Why:**
- It follows the CommonMark spec, and Rust's own documentation tool and mdBook rely on it.
- It brings in only small, ubiquitous crates (`memchr`, `bitflags`, `unicase`, plus
  `pulldown-cmark-escape` from the same project).
- It outputs a stream of events, so one pass gives us the title, summary and body (#8), and
  lets us adjust links on the way.

**Rejected:**
- **markdown-rs** (`markdown`): the fewest dependencies (one), but it has mostly one
  maintainer and much less use. It also strips raw HTML by default, which works against #10.
- **comrak:** around 18 dependencies, including proc-macros. Too heavy for #12.
- **Shelling out to `cmark` or `pandoc`:** one more program for every user to install. pandoc
  is also very large.
- **A hand-written parser:** large, likely buggy, and incomplete (#12).

## 16. No drafts

*2026-11-24*

**Decision:** The builder publishes every post on the branch it builds. There's no draft
flag, no "unpublished" folder, and no preview mode.

**Why:** Post it or don't. Anyone who wants to work on a post privately can keep it out of
the branch until it's ready, using git the way they already do.

**Rejected:**
- Draft markers or a drafts folder. Extra syntax and extra code for something git already
  handles.
- A local preview tool. Maybe later, as its own decision.

## 17. Links work the same as they do in the repo

*2026-11-24*

**Decision:** Relative Markdown links are resolved the way they would be when browsing the
repo, for example on GitHub or in an editor.
- A link to a `.md` file is rewritten to point at that file's rendered HTML. For example,
  `../other-post/index.md` becomes `../other-post/`.
- Links to images and other files keep working, because those files are copied alongside
  the HTML.

**Why:** Authors write links once and they work everywhere: in their editor, on their git
host and on the site.

**Rejected:**
- Site-specific link syntax, or making authors write the final URLs by hand.

## 18. The home page lists recent posts

*2026-11-24*

**Decision:** `/` lists the most recent posts with their summaries and links to `/posts/`.
It isn't customizable for now.

**Why:** It's the expected default and needs no configuration.

**Rejected (for now):**
- An author-supplied home page. We may revisit this later as a new decision.

## 19. Other files come in through Markdown links, with `static/` for special cases

*2026-11-24*

**Decision:**
- Images and other files a post uses live in the post's folder and are referenced with
  ordinary Markdown links.
- A `static/` folder at the repo root is copied as-is to the site root. It's for files that
  must sit at fixed paths, such as `favicon.ico`, `robots.txt` or `404.html`.

**Why:** Normal Markdown linking covers almost everything. `static/` handles the few files
whose location is dictated by browsers or crawlers, without adding a feature for each one.

## 20. The feed is RSS 2.0 with the full post

*2026-11-24*

**Decision:** `/feed.xml` is an RSS 2.0 feed, and each item contains the post's full
rendered HTML.

**Why:** RSS 2.0 is what readers expect. Full content is what most feed-reader users prefer.

**Rejected:**
- Atom.
- Summary-only items.

## 21. No styling syntax beyond plain Markdown

*2026-11-24*

**Decision:**
- Authors' CSS can target only the elements that plain Markdown and the fixed skeleton
  (#9) produce.
- We won't enable or invent syntax for attaching classes, IDs or styles to Markdown
  elements.
- The skeleton includes a top bar with the site title and links to the home page and post
  list.
- A post's title and its URL are independent; matching them is up to the author.

**Why:** Styling individual elements leads straight to a custom language and a translator to
maintain. Anyone who really needs one red paragraph can write raw HTML, which #10 already
allows.

**Rejected:**
- Attribute syntax, such as `{.class #id}`.
- Custom directives or shortcodes.

## 22. A post is a folder

*2026-11-26*

**Decision:**
- Each post is a folder under `posts/`. It holds `index.md` (or `index.html`) plus every
  file the post links to, such as images or downloads.
- The folder name is the URL slug.
- The builder renders the Markdown and copies the other files next to the generated HTML.
- `/posts/` lists every post on a single page, with no pagination.

**Why:**
- Each post is self-contained, so moving, renaming or deleting one means moving one folder.
- Relative links behave the same in the repo and on the site (#17).

**Rejected:**
- Flat `posts/*.md` files with a shared assets folder. Asset links break or collide, and a
  post's files end up scattered.
- Pagination. Even hundreds of posts make a small page.

## 23. The server binary has no third-party dependencies

*2026-11-26*

**Decision:**
- paperweight is a Cargo workspace with two separate programs.
  - `paperweight` (the server) has **no** third-party dependencies.
  - `paperweight-build` holds every dependency, such as pulldown-cmark (#15).
- They're installed together in one step, so users don't have to think about there being
  two.
- This tightens #12: dependencies in the server aren't just discouraged, they're ruled out.

**Why:** The only code exposed to the network should be our server code and the reverse
proxy (#11). Those are the only things a user has to watch for CVEs. `cargo tree -p
paperweight` should always print nothing beyond the package itself.

**Rejected:**
- One binary with `serve` and `build` subcommands. It's simpler to ship, but it puts the
  builder's dependencies into the network-facing binary.

## 24. Config lives in the posts repo and is the only source

*2026-11-26*

**Decision:**
- Both programs read one file, `paperweight.conf`, at the root of the posts repo.
- The format is plain `key = value` lines with `#` comments, parsed with the standard
  library.
- No command-line flags override it.
- `url` is a required key. The builder refuses to run without it or with an empty value,
  and otherwise accepts it as-is, the same rule as #13. The server doesn't need it.

**Why:**
- Site settings are versioned alongside the posts.
- Changing a setting is just another commit, so there's one place to look and nothing to
  keep in sync.
- A simple key/value format avoids pulling TOML and serde into the server (#23).

**Rejected:**
- A config file on the VPS. It splits settings away from the site they describe.
- Flags that override the config. They create a second source of truth.
- TOML. It needs crates in the server.

## 25. Each program takes one data directory with a fixed layout

*2026-11-26*

**Decision:**
- `paperweight` and `paperweight-build` each take exactly one argument: a data directory.
- The layout inside it is fixed:
  - `<data>/repo/` is a git clone of the posts repo. It contains `paperweight.conf` (#24).
  - `<data>/site/` is the built output. It's the only directory the server serves.
- The user creates the clone once with `git clone <remote> <data>/repo`.
- `paperweight.conf` never contains a filesystem path.
- The build schedule lives in the systemd timer we ship, not in the config.

**Why:**
- Anyone who can push to the posts repo controls the config. If the config could set the
  served directory, a compromised git account could expose the whole filesystem.
- The data directory is chosen by the admin on the machine, outside the repo's control.
- It also solves bootstrapping: both programs need to know where the repo is before they
  can read a config file inside it.
- Setup is one `git clone` and one path.

**Rejected:**
- Paths in `paperweight.conf`. That lets repo pushes redirect what the server exposes.
- The builder cloning the repo itself. The remote URL would need to be stored somewhere
  outside the repo, which means a second config.
- A separate argument for each path. More to set up, for no benefit.

## 26. URLs in raw HTML are rewritten by a small scanner

*2026-11-26*

**Decision:**
- The builder rewrites URLs inside raw HTML too, not just in Markdown link syntax. It
  looks at the `href`, `src`, `poster` and `srcset` attributes of every tag.
  - In Markdown posts and pages, a raw-HTML link to a `.md` file points at the rendered
    page, the same as a Markdown link (#17).
  - In the feed, relative and root-relative URLs are made absolute. This applies to raw
    HTML in Markdown and to the whole body of HTML posts.
- HTML posts are still served byte for byte on the site. Only their feed copy changes.
- The rewriting is done by a small scanner in the builder, not an HTML parser. It skips
  comments and the contents of `<script>` and `<style>`. Anything it doesn't recognize is
  copied unchanged.

**Why:**
- Raw HTML is the escape hatch (#10, #21). Without this, a `.md` link written in raw HTML
  worked on the git host but returned a 404 on the site.
- RSS 2.0 doesn't say what a relative URL in an item is relative to, and feed readers
  disagree. Absolute URLs work in all of them.
- A missed URL is left as the author wrote it, so the scanner can only improve on not
  rewriting at all.

**Rejected:**
- Leaving raw HTML alone. It breaks #17 and gives some readers broken images.
- An HTML parsing crate such as html5ever or lol_html. Correct, but each brings a large
  dependency tree, against #12.

## 27. The builder and the server run as separate system users

*2026-11-27*

**Decision:** The package creates two system users:
- `paperweight-build` owns the data directory and is the only user that can write to it.
- `paperweight` runs the server. It can read the data directory but not write to it.

**Why:**
- The server is the network-facing part. If it were ever compromised, it couldn't change
  the site, the clone or the build cache.
- The builder holds the git credentials (a deploy key, for a private repo). The server
  never needs them, so it can't read them.

**Rejected:**
- One shared user. Simpler, but a server bug would then be able to write to everything
  the builder can.

## 28. Released as a static `.deb` for Ubuntu, built by GitHub Actions

*2026-11-27*

**Decision:**
- Each release is a GitHub release with two `.deb` packages, `amd64` and `arm64`,
  installed with `apt install ./paperweight_<version>_<arch>.deb`.
- They must install and work on every supported Ubuntu LTS release, from 22.04 on.
- The binaries are static (musl), linked with `rust-lld`, so no glibc version or C
  toolchain is involved.
- One package holds both programs, the systemd units, and the setup of the users (#27)
  and the data directory.
- Pushing a `v<version>` tag runs a GitHub Actions workflow. It tests on both
  architectures, builds the packages, install-tests them under systemd on each Ubuntu
  release, and publishes them. GitHub Actions only builds releases; it never deploys to a
  blog's server (#5).

**Why:**
- `apt install ./file.deb` is the simplest install that Ubuntu users already know.
- Static binaries mean one package per architecture covers every release.
- Building and testing in CI means a release can't ship untested.

**Rejected (for now):**
- An apt repository, so `apt upgrade` works. It needs a signing key to guard and an index
  to host. We may add one later, reusing the same packages.
- The official Debian or Ubuntu archives. Every crate has to be packaged separately, and
  review takes months.
- Building against glibc on a runner. The binaries would then only run on Ubuntu releases
  at least as new as the runner's.

## 29. The server always listens on `127.0.0.1:8080`

*2026-11-28*

**Decision:**
- The listen address is built into the server and can't be changed. The `port` key is
  removed from `paperweight.conf`.
- The server has no defenses against slow or hostile clients, such as a deadline for the
  whole request. That's the reverse proxy's job (#11).

**Why:**
- paperweight is designed to sit behind a reverse proxy on the same machine. Making it
  hard to expose directly keeps users on that path.
- The config comes from the posts repo. Like paths (#25), the listen address shouldn't be
  something a repo push can change.

**Rejected:**
- A configurable port. It's one more way to run paperweight in a way it isn't designed for.
- A deadline for each request inside the server. It's defense the proxy already provides.

**Consequences:**
- One paperweight server per machine. Hosting a second blog on the same machine isn't
  supported.

## 30. The server runs in an empty root with no network beyond localhost

*2026-11-29*

**Decision:** The packaged `paperweight.service` is locked down as far as systemd allows
without changing how the server starts:
- It runs in an empty root directory (`/usr/lib/paperweight/root`). Only the server's
  own binary and the data directory are mounted into it, read-only.
- It can create only IPv4 sockets, and can only exchange traffic with this machine.
- It sees no other users, no other processes, no devices and no SysV IPC. It can't
  change resource limits or priorities.

**Why:** The server is the only network-facing part. If it were ever compromised, there
should be nothing around it worth reaching.

**Consequences:** Server features must work within this. The server can't read `/etc`,
so no hostname lookups, time zone data or system certificates. It can't use IPv6, run
other programs, or reach the network. A feature that needs any of these needs a new
decision first.

**Rejected (for now):**
- `PrivateNetwork=`, which cuts the server off from the network entirely. It needs
  systemd to open the listening socket and hand it over (socket activation), which
  changes how the server starts.

## 31. No socket activation, and no `unsafe` code in the server

*2026-11-29*

**Decision:**
- The server keeps binding its own socket. We don't use systemd socket activation, so
  `PrivateNetwork=` stays off (#30).
- The server contains no `unsafe` code. The compiler enforces this with
  `#![forbid(unsafe_code)]`.

**Why:**
- `PrivateNetwork=` only helps after an attacker can already run code inside the server.
  The server is safe Rust with no dependencies, it does almost nothing, and the sandbox
  (#30) already makes that case hard.
- Adopting a socket from systemd needs `unsafe`. That would add the only possible source
  of memory-safety bugs, to defend against a compromise that safe Rust already makes
  unlikely.
- The realistic bugs for this server are logic mistakes such as path traversal. The
  fixed-list tests and the empty root already cover those, and `PrivateNetwork=` adds
  nothing there.
- It would add a second unit, a second startup path and a more fragile setup.

**Revisit if:** the server gains a feature that runs foreign code or parses complex input.

**Rejected:**
- Socket activation with `PrivateNetwork=yes`.

## 32. The server can't open connections, and only talks to `127.0.0.1`

*2026-12-05*

**Decision:** This tightens the sandbox in #30:
- `paperweight.service` forbids the `connect` system call. The server accepts
  connections but never opens one.
- Traffic is allowed to and from `127.0.0.1` only, not all of `127.0.0.0/8`.

**Why:** #30 let the server reach all of localhost, but other services listen there, and
some are worth reaching from a compromised server:
- Caddy's admin API listens on `127.0.0.1:2019` by default. It accepts config changes
  from any local program, with no password.
- systemd-resolved's DNS stub listens on `127.0.0.53` and `127.0.0.54`. It forwards
  queries to the internet, so it's a way out of the sandbox.

Address rules can't keep the server away from the admin API, because both use
`127.0.0.1`. Blocking `connect` does, because every outgoing TCP connection needs it. UDP
can send without `connect`, so the address rule is still needed to keep the server away
from the DNS stub.

**Consequences:** A feature that needs an outgoing connection, even to this machine, needs
a new decision first. If the server ever calls `connect`, systemd kills it.

**Rejected:**
- Only telling users to move Caddy's admin API to a Unix socket. It covers only Caddy, and
  only for users who read that far. The README still suggests it, because other local
  programs can reach the API too.
- Filtering by port. systemd's per-service network rules match addresses, not ports.

## 33. CI runs the release checks on every push, and releases publish what CI tested

*2026-12-05*

**Decision:** This extends #28:
- `ci.yml` runs on every branch push. It runs everything a release checks: the
  dependency check, the tests on both architectures, both package builds, and the install
  tests. It publishes nothing.
- `release.yml` checks the tag, runs `ci.yml`, and publishes the packages that run built
  and tested. It doesn't build its own.
- The packages pass from CI to the release job with GitHub's own `upload-artifact` and
  `download-artifact` actions. Only actions from GitHub's `actions/` organization are
  used.
- Only the job that publishes can write to the repo, and it runs no project code.

GitHub Actions still never deploys to a blog's server (#5).

**Why:**
- Before this, the checks only ran on a release tag. A broken change was found only when
  someone tried to release it, and a passing run published right away.
- One workflow holds the checks, so CI and releases can't drift apart.
- Publishing the files CI tested means the release is the exact build that passed the
  install tests, not a rebuild.

**Rejected:**
- Two workflows with copies of the same steps. They drift apart.
- Rebuilding the packages in the release job, to avoid the artifact actions. The published
  files wouldn't be the ones that were tested.

## 34. Home page summaries end with a "Read more" link

*2026-12-05*

**Decision:** This extends #9:
- On the home page, each post's summary is followed by
  `<p><a href="…" aria-label="Read more: <title>">Read more</a></p>`.
- A post with no summary gets no link. Its title is the whole entry.
- The `/posts/` list is unchanged. It shows only titles, so the titles are clearly the
  links.

**Why:**
- A first paragraph often reads as a complete thought, so readers took the summary for
  the whole post and never found the title link.
- CSS can add a visual cue, but it can't add a real link. Every site would need the same
  workaround, and it would fail for keyboard and screen reader users.
- The `aria-label` gives each link a distinct name, so a screen reader's list of links
  isn't a column of identical "Read more" entries.

**Rejected:**
- Leaving it to authors' CSS, for the reasons above.
- Making the whole entry one link. A link holding a heading and paragraphs is awkward for
  screen readers and hard to restyle.

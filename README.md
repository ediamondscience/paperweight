# paperweight

Markdown in, blog out. Nothing else.

paperweight turns a git repository of Markdown posts into a static blog, and serves it.
It's for developers who want to write in their editor, `git push`, and have the post show
up a few minutes later. You don't have to babysit a PHP install, an npm dependency tree,
or a framework that wants to own your site.

> **Status:** early development. The server and builder both work, but there's no
> packaging or systemd units yet, so setup is manual.

## Goals

- **Small attack surface.** The server has no third-party dependencies at all. There are
  no runtime plugins, no database, no admin panel, and no code runs per request. The
  server only serves files that the builder has already written.
- **Runs on the cheapest VPS you can find.** Markdown is converted to HTML once, when it
  changes. Serving a request means reading a file. Publishing can take minutes if that
  keeps resource use low.
- **Uses tools developers already know.** Posts live in a git repo. Publishing is a
  `git push`. Configuration is one small file in that same repo.
- **Barebones and flexible.** The HTML output is fixed and semantic. You style it with
  your own CSS. That's the whole theming system.

## Non-goals

These are deliberately out of scope. [DECISIONS.md](DECISIONS.md) explains each design
choice.

- **TLS, HTTP/2, compression, caching headers, rate limiting or routing.** Put a reverse
  proxy such as [Caddy](https://caddyserver.com/) in front of paperweight. It handles all
  of these better than we would.
- **Authentication, comments, analytics, search, or an admin UI.**
- **Drafts or previews.** Everything on the branch is published.
- **Templates, themes, or styling syntax.** Only the CSS is customizable.
- **Content formats other than Markdown and HTML.**
- **JavaScript tooling.** Plain static `.js` files may be supported later for authors who
  want them. There will never be a bundler.

## How it works

```
 your laptop                         VPS
┌────────────┐  git push  ┌──────┐  git fetch  ┌───────────────────┐  writes  ┌────────────┐
│ posts repo │ ─────────▶ │ git  │ ◀────────── │ paperweight-build │ ───────▶ │ <data>/site│
└────────────┘            │ host │  (timer)    └───────────────────┘          └─────┬──────┘
                          └──────┘                                                  │ reads
                                         ┌───────┐  HTTP (localhost)  ┌──────────────▼┐
                          internet ─────▶│ Caddy │ ─────────────────▶ │  paperweight  │
                                         └───────┘                    └───────────────┘
```

paperweight is two programs, installed together:

1. **`paperweight-build`** runs on a timer every few minutes.
   - It runs `git fetch` on your clone of the posts repo and moves it to the latest commit.
   - It rebuilds only the posts whose files changed since the last build.
   - It regenerates the home page, post list and RSS feed.
   - It writes the result to the site directory and swaps it in atomically, so the server
     never serves a half-finished build.
   - It's the only part that runs `git` or parses Markdown, and the only part with
     dependencies.
2. **`paperweight`** is the server.
   - It's a small, long-running HTTP server bound to `127.0.0.1`.
   - It serves the site directory and nothing else.
   - It contains no git, no Markdown parser and no third-party code, and it needs only
     read access.

Both programs take a single argument, the **data directory**, which has a fixed layout:

```
/var/lib/paperweight/
├── repo/     # your clone of the posts repo (contains paperweight.conf)
├── site      # symlink to the current build; the only thing the server serves
└── builds/   # managed by the builder: recent builds, render cache, lock
```

Each build is written to a fresh directory under `builds/`. Then `site` is switched to it
in a single atomic rename, so the server sees either the old site or the new one, never a
mix.

Markdown is parsed once per version of a file. Rendered output is cached by the file's
git hash, and files that haven't changed are hard-linked from the previous build instead
of copied. When nothing has been pushed since the last build, the builder exits without
doing anything. The current build and the one before it are kept; older builds are
deleted.

Polling with `git fetch` is cheap. When nothing has changed, a fetch costs a few KB of
network traffic and well under a second of CPU. Because the builder is just a command, you
can also run it from a git hook or a CI job if you want posts to go live instantly.
paperweight doesn't require either.

## Setup

1. Install paperweight. This will eventually install both programs and the systemd
   units; for now, build them with `cargo build --release`.
2. Clone your posts repo into the data directory. It needs full history, not a shallow
   clone (`--depth`), because post dates come from it.
   ```sh
   git clone git@github.com:you/blog.git /var/lib/paperweight/repo
   ```
3. Run the builder every few minutes, and the server continuously:
   ```sh
   paperweight-build /var/lib/paperweight   # from a timer
   paperweight /var/lib/paperweight         # long-running
   ```
   The builder updates the clone to match its upstream branch exactly, following
   force-pushes and discarding local changes, then rebuilds if anything changed. Run the
   builder as a user that can write to the data directory. Run the server as a different
   user that can only read it.
4. Point Caddy at it:
   ```
   blog.example.com {
       reverse_proxy 127.0.0.1:8080
   }
   ```

## Writing posts

Your posts repo looks like this:

```
my-blog/
├── paperweight.conf          # site configuration (see below)
├── posts/
│   ├── hello-world/
│   │   ├── index.md          # the post
│   │   └── diagram.png       # anything the post links to or embeds
│   └── a-handwritten-page/
│       └── index.html        # HTML posts are served as-is
├── css/
│   └── style.css             # every file here is linked from every page
└── static/                   # optional: copied as-is to the site root
    └── favicon.ico           #   (favicon.ico, robots.txt, 404.html, ...)
```

To publish, add a folder and push:

```sh
git add posts/hello-world && git commit -m "Hello, world" && git push
```

- **URL:** the folder name is the slug, so `posts/hello-world/` is served at
  `/posts/hello-world/`. The URL and the title don't have to match.
- **Title:** the first `# ` heading in `index.md`. For `index.html`, it's `<title>`, falling
  back to the first `<h1>`. If there's neither, the folder name is used.
- **Summary** (for the post list and RSS): the first paragraph of the post.
- **Published date:** the date of the first commit that added the post.
- **Last edited date:** the date of the most recent commit that touched the post's folder.
  Both dates come from `git log`, so there's no front matter to maintain.
- **Links work the same as in the repo.** Images and other files in the post folder are
  copied next to the generated HTML. Links to `.md` files are rewritten to point at the
  rendered page. A link that works on GitHub or in your editor works on the site.
- **Other Markdown files in a post folder** (e.g. `notes.md`) become their own pages
  (`notes.html`). Only `index.md` or `index.html` makes a folder a post.
- **Never published:** dotfiles (`.DS_Store`, `.gitkeep`), symlinks, submodules, and
  anything outside `posts/`, `css/` and `static/`. The builder warns about skipped
  symlinks and folders without an index.
- **Build errors:** a folder with both `index.md` and `index.html` stops the build, and so
  does a `static/` file that would overwrite a generated page. The previous site stays up.
- **Raw HTML** inside Markdown is passed through. That's the escape hatch if you really
  need one specially styled element. Links in it follow the same rules: an
  `<a href="notes.md">` points at the rendered page.
- **Feed links are absolute.** Feed readers disagree about relative URLs, so in
  `feed.xml` every relative link and image is made absolute using `url`. That includes raw
  HTML and HTML posts, which are otherwise served exactly as written.

## Generated pages

- `/`: the home page, listing the 10 most recent posts with their summaries.
- `/posts/`: every post on a single page, newest first.
- `/posts/<slug>/`: an individual post.
- `/feed.xml`: an RSS 2.0 feed of the 20 most recent posts, with full content.

Every page uses the same fixed, semantic HTML skeleton. A top bar holds the site title and
links to the home page and post list. Below it come `<main>`, `<article>`, `<time>` and
`<footer>`. Every page links your CSS files.

## Configuration

`paperweight.conf` lives at the root of your posts repo. It uses one `key = value` setting
per line, and lines starting with `#` are comments. There are no inline comments, so
`title = C# Weekly` works as written. Unknown or repeated keys are errors. It's the only
configuration; there are no flags.

```ini
# required
url   = https://blog.example.com
title = My Blog
```

| Key | Default | Read by | Meaning |
| --- | ------- | ------- | ------- |
| `url` | **required** | builder | Public base URL of the site, used for absolute links in RSS. It isn't validated, so make sure it matches your real URL. |
| `title` | `My Site` | builder | Site title, shown in the top bar and the feed |
| `port` | `8080` | server | Port to listen on, on 127.0.0.1 (1–65535) |
| `threads` | `8` | server | Worker threads (1–65535) |
| `queue` | `255` | server | Accepted connections that can wait for a free worker (1–255) |

- **When changes apply:** the builder rereads the config on every run, so `url` and `title`
  changes go live with the next build. The server reads it at startup, so changes to
  `port`, `threads` or `queue` need a restart.
- **Validation:** both programs check the whole file, so a broken config fails the next
  build immediately, and the server refuses to start with it.
- **No paths:** the config never contains filesystem paths. Anyone who can push to the repo
  can change it, so it must not be able to change what the server exposes.

## Security model

- **The server exposes only `<data>/site/`.**
  - No path traversal.
  - Nothing outside the site directory: no repo, no `.git`, no dotfiles.
  - No directory listings.
  - Paths are resolved and checked before any file is opened.
- **The server has no third-party dependencies.** The only network-facing code to watch
  for CVEs is paperweight's own server code and your reverse proxy.
- **The served directory isn't configurable from the repo.** It's fixed by the data
  directory, which the admin chooses on the machine.
- **The server holds no secrets and needs no write access.** Run it as a different user
  from the builder, with read-only access to the data directory.
- **Nothing runs per request.** There's no templating, scripting or shelling out on the
  request path.
- **Network concerns belong to the reverse proxy.** That covers TLS, rate limiting and
  public exposure. paperweight listens on localhost only.

## Dependencies

The server (`paperweight`) has none, and never will. The builder (`paperweight-build`)
uses a very short list of widely used, pinned crates. Each one is listed here with the
reason it's needed.

| Crate | Used by | Why |
| ----- | ------- | --- |
| `pulldown-cmark` `=0.13.6` | builder | Markdown → HTML. It follows the CommonMark spec, rustdoc and mdBook rely on it, and it pulls in only `memchr`, `bitflags`, `unicase` and `pulldown-cmark-escape`. |

Runtime requirements: a `git` binary on the machine that builds. We call the system `git`
rather than linking a git library, so you can reproduce exactly what the builder sees.

## Development

```sh
cargo test                                 # both packages
cargo tree -p paperweight -e normal        # must list nothing but paperweight itself
```

To try it locally, make a data directory and clone a posts repo into its `repo/` folder.
The clone needs an upstream branch, since the builder fetches from it. Then run:

```sh
cargo run -p paperweight-build -- ./data
cargo run -p paperweight -- ./data         # then open http://127.0.0.1:8080
```

The build cache is keyed on the builder's version. Bump the version whenever the generated
output changes, or delete `data/builds/` while developing.

## License

See [LICENSE](LICENSE).

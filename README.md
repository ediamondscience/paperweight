# paperweight

Markdown in, blog out. Nothing else.

paperweight turns a git repository of Markdown posts into a static blog, and serves it.
It's for developers who want to write in their editor, `git push`, and have the post show
up a few minutes later. You don't have to babysit a PHP install, an npm dependency tree,
or a framework that wants to own your site.

> **Status:** early development. The server is a stub. Most of what follows is the
> design we're building toward, not what exists today.

## Goals

- **Small attack surface.** Very few dependencies, no runtime plugins, no database, no
  admin panel, no request-time code execution. The server only serves files that the
  builder has written to the output directory.
- **Runs on the cheapest VPS you can find.** Markdown is converted to HTML once, when it
  changes. Serving a request means reading a file. Publishing can take minutes if that
  keeps resource use low.
- **Uses tools developers already know.** Posts live in a git repo. Publishing is a
  `git push`. Configuration is a few command-line flags.
- **Barebones and flexible.** The HTML output is fixed and semantic. You style it with
  your own CSS. That's the whole theming system.

## Non-goals

These are deliberately out of scope. [DECISIONS.md](DECISIONS.md) explains why for each
design choice.

- **TLS, HTTP/2, compression, caching headers, rate limiting, routing.** Put a reverse
  proxy such as [Caddy](https://caddyserver.com/) in front of paperweight. It handles all
  of these better than we would.
- **Authentication, comments, analytics, search, or an admin UI.**
- **Templates or themes.** Only the CSS is customizable.
- **Content formats other than Markdown and HTML.**
- **JavaScript tooling.** Plain static `.js` files may be supported later for authors who
  want them. There will never be a bundler.

## How it works

```
 your laptop                         VPS
┌────────────┐  git push  ┌──────┐  git fetch  ┌──────────────────┐  writes  ┌──────────┐
│ posts repo │ ─────────▶ │ git  │ ◀────────── │ paperweight-build │ ───────▶ │ site dir │
└────────────┘            │ host │  (timer)    └──────────────────┘          └────┬─────┘
                          └──────┘                                                 │ reads
                                         ┌───────┐  HTTP (localhost)  ┌─────────────▼┐
                          internet ─────▶│ Caddy │ ─────────────────▶ │  paperweight │
                                         └───────┘                    └──────────────┘
```

There are two programs:

1. **`paperweight-build`** runs on a timer (systemd timer or cron, every few minutes).
   - It runs `git fetch` on a local clone of your posts repo and moves it to the latest
     commit.
   - It rebuilds only the posts whose files changed since the last build.
   - It regenerates the shared pages: home page, post list and RSS feed.
   - It writes everything to the site directory and swaps it in atomically, so the server
     never serves a half-finished build.
   - It's the only part that runs `git` or parses Markdown.
2. **`paperweight`** is the server.
   - It's a small, long-running HTTP server bound to `127.0.0.1`.
   - It serves files from the site directory and nothing else.
   - It has no git, no Markdown parser and no write access to anything.

Polling with `git fetch` is cheap. When nothing has changed, a fetch costs a few KB of
network traffic and well under a second of CPU. Because the builder is just a command,
you can also run it from a git `post-receive` hook or a CI job over SSH if you want posts
to go live instantly. paperweight doesn't require either.

## Writing posts

Your posts repo holds one folder per post, plus your stylesheets:

```
my-blog/
├── posts/
│   ├── hello-world/
│   │   ├── index.md          # the post
│   │   └── diagram.png       # anything the post links or embeds
│   └── a-handwritten-page/
│       └── index.html        # HTML posts are served as-is
└── css/
    └── style.css             # linked from every page
```

- **URL:** the folder name is the slug, so `posts/hello-world/` is served at
  `/posts/hello-world/`.
- **Title:** the first `# ` heading in `index.md`, or `<title>` (falling back to the first
  `<h1>`) in `index.html`. If there's neither, the folder name is used.
- **Summary** (for the post list and RSS): the first paragraph of the post.
- **Published date:** the date of the first commit that added the post.
- **Last edited date:** the date of the most recent commit that touched the post's folder.
  Both dates come from `git log`, so there's no front matter to maintain. The clone on
  the server must have full history, not a shallow clone.
- **Assets:** images and other files in a post folder are copied next to the generated
  HTML, so relative links work the same as in your editor.
- **Raw HTML** inside Markdown is passed through. You're the only author, and you're
  trusted.

## Generated pages

- `/`: the home page, listing recent posts.
- `/posts/`: every post, newest first.
- `/posts/<slug>/`: an individual post.
- `/feed.xml`: an RSS feed.

Every page uses the same fixed, semantic HTML skeleton (`<header>`, `<main>`, `<article>`,
`<time>`, `<footer>`) and links your CSS files.

## Security model

- **The server exposes only the site directory.**
  - No path traversal.
  - Nothing outside the site directory: no source repo, no `.git`, no dotfiles.
  - No directory listings.
  - Paths are resolved and checked before any file is opened.
- **The server holds no secrets and needs no write access.** Run it as an unprivileged
  user with read-only access to the site directory.
- **Nothing runs per request.** There's no templating, scripting or shelling out on the
  request path.
- **Network concerns belong to the reverse proxy.** That covers TLS, rate limiting and
  public exposure. paperweight listens on localhost only.

## Dependencies

paperweight uses a very short list of widely used, pinned crates. A crate is added only
when writing the code ourselves would be large or risky, Markdown parsing being the main
example. Every dependency is listed here with the reason it's needed.

| Crate | Used by | Why |
| ----- | ------- | --- |
| _none yet_ | | |

Runtime requirements: a `git` binary on the build machine. We call the system `git`
rather than linking a git library, so you can reproduce exactly what the builder sees.

## Configuration

The server currently takes these flags:

| Flag | Default | Meaning |
| ---- | ------- | ------- |
| `--posts <dir>` | `./posts` | Directory to serve |
| `--url <url>` | **required** | Public base URL of the site (used for absolute links in RSS). Not validated; make sure it matches your real URL. |
| `--title <text>` | `My Site` | Site title |
| `--threads <n>` | `8` | Worker threads (1–65535) |
| `--port <n>` | `8080` | Port to listen on, on 127.0.0.1 (1–65535) |
| `--queue <n>` | `255` | Pending-connection queue size (1–255) |

These will be split between the server and the builder as the builder takes shape.

## Development

```sh
cargo test
cargo run -- --url http://localhost:8080 --port 8080
```

## License

See [LICENSE](LICENSE).

//! The fixed page skeleton (DECISIONS #9, #21) and helpers for HTML text.
//!
//! All internal links are relative, so a built site works unchanged whether it's served
//! at a domain root or under a path prefix.

use std::fmt::Write;

use crate::git::Dates;

/// Escapes text for HTML element content and double-quoted attributes.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Percent-encodes a `/`-separated path for use in a URL, keeping the `/`s.
pub fn encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/') {
            out.push(byte as char);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// Site-wide values every page needs.
pub struct Site<'a> {
    pub title: &'a str,
    /// Stylesheets to link, as paths from the site root (e.g. `css/style.css`).
    pub css: &'a [String],
}

/// A post as it appears on the home page and the post list.
pub struct Listing<'a> {
    pub slug: &'a str,
    pub title: &'a str,
    pub summary: &'a str,
    pub dates: &'a Dates,
}

/// Wraps `main` in the full page skeleton. `depth` is how many directories below the
/// site root the page lives (0 for `/index.html`, 2 for `/posts/x/index.html`).
pub fn page(site: &Site, depth: usize, title: Option<&str>, main: &str) -> String {
    let up = if depth == 0 { "./".to_string() } else { "../".repeat(depth) };
    let site_title = escape(site.title);
    let doc_title = match title {
        Some(title) => format!("{} · {site_title}", escape(title)),
        None => site_title.clone(),
    };
    let mut out = String::with_capacity(main.len() + 1024);
    out.push_str("<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    let _ = writeln!(out, "<title>{doc_title}</title>");
    for css in site.css {
        let _ = writeln!(out, "<link rel=\"stylesheet\" href=\"{up}{}\">", escape(&encode_path(css)));
    }
    let _ = writeln!(
        out,
        "<link rel=\"alternate\" type=\"application/rss+xml\" title=\"{site_title}\" href=\"{up}feed.xml\">"
    );
    out.push_str("</head>\n<body>\n<header>\n");
    let _ = writeln!(out, "<a href=\"{up}\">{site_title}</a>");
    let _ = writeln!(out, "<nav>\n<a href=\"{up}\">Home</a>\n<a href=\"{up}posts/\">Posts</a>\n</nav>");
    out.push_str("</header>\n<main>\n");
    out.push_str(main);
    out.push_str("</main>\n<footer>\n");
    let _ = writeln!(out, "<a href=\"{up}feed.xml\">RSS</a>");
    out.push_str("</footer>\n</body>\n</html>\n");
    out
}

fn time(stamp: &crate::git::Stamp) -> String {
    format!("<time datetime=\"{}\">{}</time>", escape(&stamp.iso), escape(stamp.date()))
}

/// The `<main>` content of a post page.
pub fn post_main(title: &str, dates: &Dates, body: &str) -> String {
    let mut out = String::with_capacity(body.len() + 256);
    out.push_str("<article>\n<header>\n");
    let _ = writeln!(out, "<h1>{}</h1>", escape(title));
    let _ = write!(out, "<p>Published {}", time(&dates.published));
    if dates.edited.date() != dates.published.date() {
        let _ = write!(out, " · Updated {}", time(&dates.edited));
    }
    out.push_str("</p>\n</header>\n");
    out.push_str(body);
    out.push_str("</article>\n");
    out
}

/// The `<main>` content of a non-post Markdown page (e.g. `posts/x/notes.md`).
pub fn page_main(title: Option<&str>, body: &str) -> String {
    let mut out = String::with_capacity(body.len() + 64);
    out.push_str("<article>\n");
    if let Some(title) = title {
        let _ = writeln!(out, "<h1>{}</h1>", escape(title));
    }
    out.push_str(body);
    out.push_str("</article>\n");
    out
}

/// The `<main>` content of the home page: the most recent posts (DECISIONS #18).
pub fn home_main(recent: &[Listing], has_more: bool) -> String {
    let mut out = String::from("<h1>Recent posts</h1>\n");
    if recent.is_empty() {
        out.push_str("<p>No posts yet.</p>\n");
    }
    for post in recent {
        out.push_str("<article>\n");
        let href = format!("posts/{}/", encode_path(post.slug));
        let title = escape(post.title);
        let _ = writeln!(out, "<h2><a href=\"{href}\">{title}</a></h2>");
        let _ = writeln!(out, "<p>{}</p>", time(&post.dates.published));
        // A summary can read like the whole post, so say there's more (DECISIONS #34).
        if !post.summary.is_empty() {
            let _ = writeln!(out, "<p>{}</p>", escape(post.summary));
            let _ = writeln!(out, "<p><a href=\"{href}\" aria-label=\"Read more: {title}\">Read more</a></p>");
        }
        out.push_str("</article>\n");
    }
    if has_more {
        out.push_str("<p><a href=\"posts/\">All posts</a></p>\n");
    }
    out
}

/// The `<main>` content of `/posts/`: every post on one page (DECISIONS #22).
pub fn posts_main(all: &[Listing]) -> String {
    let mut out = String::from("<h1>All posts</h1>\n");
    if all.is_empty() {
        out.push_str("<p>No posts yet.</p>\n");
        return out;
    }
    out.push_str("<ul>\n");
    for post in all {
        let _ = writeln!(
            out,
            "<li>{} <a href=\"{}/\">{}</a></li>",
            time(&post.dates.published),
            encode_path(post.slug),
            escape(post.title)
        );
    }
    out.push_str("</ul>\n");
    out
}

// ---- HTML posts (served as-is; DECISIONS #10) ----

/// `<title>`, falling back to the first `<h1>` (DECISIONS #8).
pub fn html_title(doc: &str) -> Option<String> {
    element_text(doc, "title").or_else(|| element_text(doc, "h1"))
}

/// Text of the first `<p>` that has any.
pub fn html_summary(doc: &str) -> String {
    let mut rest = doc;
    while let Some((inner, after)) = element(rest, "p") {
        let text = to_text(inner);
        if !text.is_empty() {
            return text;
        }
        rest = after;
    }
    String::new()
}

/// The contents of `<body>`, or the whole document if there isn't one. Used as the
/// post's content in the feed.
pub fn html_body(doc: &str) -> &str {
    element(doc, "body").map_or(doc, |(inner, _)| inner)
}

fn element_text(doc: &str, tag: &str) -> Option<String> {
    let text = to_text(element(doc, tag)?.0);
    (!text.is_empty()).then_some(text)
}

/// Finds the first `<tag ...>...</tag>` (ASCII case-insensitive) and returns its inner
/// HTML and everything after it. Good enough for the documents authors write by hand;
/// it's not a general HTML parser.
fn element<'a>(doc: &'a str, tag: &str) -> Option<(&'a str, &'a str)> {
    // ASCII lowercasing keeps every byte offset the same, so indices carry over.
    let lower = doc.to_ascii_lowercase();
    let open = format!("<{tag}");
    let close = format!("</{tag}");
    let mut from = 0;
    loop {
        let start = lower[from..].find(&open)? + from;
        let after_name = start + open.len();
        match lower.as_bytes().get(after_name) {
            Some(b'>') => {}
            Some(c) if c.is_ascii_whitespace() => {}
            _ => {
                from = after_name;
                continue;
            }
        }
        let content = lower[after_name..].find('>')? + after_name + 1;
        let end = lower[content..].find(&close)? + content;
        return Some((&doc[content..end], &doc[end..]));
    }
}

/// Strips tags, decodes common entities and collapses whitespace.
fn to_text(html: &str) -> String {
    let mut stripped = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                stripped.push(' ');
            }
            c if !in_tag => stripped.push(c),
            _ => {}
        }
    }
    let decoded = decode_entities(&stripped);
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let decoded = rest.find(';').filter(|&semi| semi <= 10).and_then(|semi| {
            let name = &rest[1..semi];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                _ => {
                    let num = name.strip_prefix('#')?;
                    let code = match num.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => num.parse().ok()?,
                    };
                    char::from_u32(code)
                }
            }?;
            Some((c, semi))
        });
        match decoded {
            Some((c, semi)) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::Stamp;

    fn stamp(iso: &str) -> Stamp {
        Stamp { unix: 0, iso: iso.into(), rfc2822: String::new() }
    }

    fn dates(published: &str, edited: &str) -> Dates {
        Dates { published: stamp(published), edited: stamp(edited) }
    }

    #[test]
    fn escapes_html() {
        assert_eq!(escape(r#"<a href="x">Tom & Jerry's</a>"#), "&lt;a href=&quot;x&quot;&gt;Tom &amp; Jerry&#39;s&lt;/a&gt;");
    }

    #[test]
    fn encodes_paths() {
        assert_eq!(encode_path("posts/hello world/"), "posts/hello%20world/");
        assert_eq!(encode_path("css/a&b.css"), "css/a%26b.css");
        assert_eq!(encode_path("café"), "caf%C3%A9");
    }

    #[test]
    fn page_links_are_relative_to_depth() {
        let css = vec!["css/a.css".to_string(), "css/b c.css".to_string()];
        let site = Site { title: "My <Blog>", css: &css };
        let root = page(&site, 0, None, "<p>x</p>\n");
        assert!(root.contains("<title>My &lt;Blog&gt;</title>"), "{root}");
        assert!(root.contains("href=\"./css/a.css\""), "{root}");
        assert!(root.contains("href=\"./css/b%20c.css\""), "{root}");
        assert!(root.contains("<a href=\"./\">My &lt;Blog&gt;</a>"), "{root}");
        assert!(root.contains("<a href=\"./posts/\">Posts</a>"), "{root}");
        assert!(root.contains("<main>\n<p>x</p>\n</main>"), "{root}");

        let deep = page(&site, 2, Some("Post & more"), "");
        assert!(deep.contains("<title>Post &amp; more · My &lt;Blog&gt;</title>"), "{deep}");
        assert!(deep.contains("href=\"../../css/a.css\""), "{deep}");
        assert!(deep.contains("href=\"../../feed.xml\""), "{deep}");
        assert!(deep.contains("<a href=\"../../posts/\">Posts</a>"), "{deep}");
    }

    #[test]
    fn post_shows_updated_only_when_the_day_differs() {
        let same = post_main("T", &dates("2026-01-01T10:00:00Z", "2026-01-01T18:00:00Z"), "<p>b</p>\n");
        assert!(same.contains("<h1>T</h1>"));
        assert!(same.contains("Published <time datetime=\"2026-01-01T10:00:00Z\">2026-01-01</time></p>"), "{same}");
        assert!(!same.contains("Updated"));

        let later = post_main("T", &dates("2026-01-01T10:00:00Z", "2026-03-05T10:00:00Z"), "");
        assert!(later.contains("Updated <time datetime=\"2026-03-05T10:00:00Z\">2026-03-05</time>"), "{later}");
    }

    #[test]
    fn home_and_list_pages() {
        let d = dates("2026-01-01T00:00:00Z", "2026-01-01T00:00:00Z");
        let posts = [Listing { slug: "a b", title: "A & B", summary: "Sum <mary>", dates: &d }];
        let home = home_main(&posts, true);
        assert!(home.contains("<a href=\"posts/a%20b/\">A &amp; B</a>"), "{home}");
        assert!(home.contains("<p>Sum &lt;mary&gt;</p>\n<p><a href=\"posts/a%20b/\" aria-label=\"Read more: A &amp; B\">Read more</a></p>"), "{home}");
        assert!(home.contains("<a href=\"posts/\">All posts</a>"), "{home}");
        let bare = [Listing { slug: "a", title: "A", summary: "", dates: &d }];
        assert!(!home_main(&bare, false).contains("Read more"), "no summary, nothing more to read");
        assert!(!home_main(&posts, false).contains("All posts"));
        assert!(home_main(&[], false).contains("No posts yet."));

        let list = posts_main(&posts);
        assert!(list.contains("<a href=\"a%20b/\">A &amp; B</a>"), "{list}");
    }

    #[test]
    fn html_title_prefers_title_then_h1() {
        assert_eq!(html_title("<html><head><TITLE>Fish &amp; Chips</TITLE></head>").as_deref(), Some("Fish & Chips"));
        assert_eq!(html_title("<body><h1 class=\"x\">Hello <em>there</em></h1></body>").as_deref(), Some("Hello there"));
        assert_eq!(html_title("<title>  </title><h1>Fallback</h1>").as_deref(), Some("Fallback"));
        assert_eq!(html_title("<p>nothing</p>"), None);
    }

    #[test]
    fn html_element_matching_needs_a_tag_boundary() {
        assert_eq!(html_title("<titlebar>no</titlebar><h1>yes</h1>").as_deref(), Some("yes"));
        assert_eq!(html_summary("<pre>code</pre><p>para</p>"), "para");
    }

    #[test]
    fn html_summary_skips_empty_paragraphs() {
        assert_eq!(html_summary("<p><img src=x></p>\n<p>Real\n  text&#33;</p>"), "Real text!");
        assert_eq!(html_summary("<div>none</div>"), "");
    }

    #[test]
    fn html_body_falls_back_to_whole_document() {
        assert_eq!(html_body("<html><body class=a>\n<p>x</p>\n</body></html>"), "\n<p>x</p>\n");
        assert_eq!(html_body("<p>x</p>"), "<p>x</p>");
    }

    #[test]
    fn decodes_entities() {
        assert_eq!(decode_entities("a &amp; b &lt;&gt; &#65;&#x42; &bogus; & x"), "a & b <> AB &bogus; & x");
    }
}

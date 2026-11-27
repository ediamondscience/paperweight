//! URL rewriting shared by Markdown links and raw HTML (DECISIONS #17, #26).
//!
//! Two rewrites, both done only by the builder:
//! - On the site, a link to a `.md` file points at its rendered page.
//! - In the feed, relative and root-relative URLs are made absolute, because feed readers
//!   don't agree on what a relative URL in an RSS item is relative to.
//!
//! Raw HTML is handled by [`rewrite_html`], a small scanner that finds URL attributes in
//! tags. It isn't a full HTML parser. Anything it doesn't recognize is copied unchanged,
//! so a miss leaves the URL as the author wrote it.

use crate::html;

/// Where relative URLs in a feed copy of a post should point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedBase {
    /// The site URL without a trailing slash, e.g. `https://example.com`.
    pub site: String,
    /// The post's own URL with a trailing slash, e.g. `https://example.com/posts/hello/`.
    pub dir: String,
}

#[derive(Debug, PartialEq, Eq)]
enum UrlKind {
    /// Has a scheme (`https:`, `mailto:`) or is protocol-relative (`//host`).
    Absolute,
    /// Empty or `#fragment`: stays within the current page.
    SamePage,
    /// `/path`
    RootRelative,
    /// `path`, `./path`, `../path`
    Relative,
}

fn classify(url: &str) -> UrlKind {
    if url.is_empty() || url.starts_with('#') {
        UrlKind::SamePage
    } else if url.starts_with("//") || has_scheme(url) {
        UrlKind::Absolute
    } else if url.starts_with('/') {
        UrlKind::RootRelative
    } else {
        UrlKind::Relative
    }
}

fn has_scheme(url: &str) -> bool {
    let end = url.find([':', '/', '?', '#']);
    match end {
        Some(i) if url.as_bytes()[i] == b':' => {
            let scheme = &url[..i];
            scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        }
        _ => false,
    }
}

/// Rewrites one URL. `md_link` turns a local link to a `.md` file into a link to its
/// rendered page; `feed` makes local URLs absolute.
pub fn rewrite_url(url: &str, md_link: bool, feed: Option<&FeedBase>) -> String {
    let kind = classify(url);
    let local = matches!(kind, UrlKind::RootRelative | UrlKind::Relative);
    let url = if md_link && local { md_to_html(url) } else { url.to_string() };
    match (kind, feed) {
        (UrlKind::RootRelative, Some(base)) => format!("{}{url}", base.site),
        (UrlKind::Relative, Some(base)) => format!("{}{url}", base.dir),
        _ => url,
    }
}

/// `a/index.md#x` -> `a/#x`, `notes.md` -> `notes.html`; anything else is unchanged.
pub fn md_to_html(url: &str) -> String {
    let split = url.find(['?', '#']).unwrap_or(url.len());
    let (path, suffix) = url.split_at(split);
    let file = path.rsplit('/').next().unwrap_or(path);
    let lower = file.to_ascii_lowercase();
    if lower == "index.md" {
        let dir = &path[..path.len() - file.len()];
        let dir = if dir.is_empty() { "./" } else { dir };
        format!("{dir}{suffix}")
    } else if lower.ends_with(".md") && lower.len() > 3 {
        format!("{}.html{suffix}", &path[..path.len() - 3])
    } else {
        url.to_string()
    }
}

/// Attributes holding a URL that a browser or feed reader follows or loads.
const URL_ATTRS: &[&str] = &["href", "src", "poster", "srcset"];

/// Elements whose content is text, not markup, so `src=` inside them isn't an attribute.
const RAW_TEXT: &[&str] = &["script", "style", "textarea", "title"];

/// Applies [`rewrite_url`] to the URL attributes of every tag in `html`. `md_links`
/// applies only to `href`. Everything else, including comments and the contents of
/// `<script>` and `<style>`, is copied byte for byte, as are values that don't change.
pub fn rewrite_html(html: &str, md_links: bool, feed: Option<&FeedBase>) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        rest = &rest[lt..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            let end = comment.find("-->").map_or(rest.len(), |i| "<!--".len() + i + "-->".len());
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let name_len = rest[1..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .unwrap_or(rest.len() - 1);
        if !rest[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            // A closing tag, `<!doctype>`, or a literal `<`.
            out.push('<');
            rest = &rest[1..];
            continue;
        }
        let name = rest[1..=name_len].to_ascii_lowercase();
        out.push_str(&rest[..=name_len]);
        rest = rewrite_attributes(&rest[1 + name_len..], &mut out, md_links, feed);
        if RAW_TEXT.contains(&name.as_str()) {
            let end = find_ignore_case(rest, &format!("</{name}")).unwrap_or(rest.len());
            out.push_str(&rest[..end]);
            rest = &rest[end..];
        }
    }
    out.push_str(rest);
    out
}

/// Copies the attributes of one start tag into `out`, rewriting URL values, and returns
/// what follows the tag's `>`.
fn rewrite_attributes<'a>(mut rest: &'a str, out: &mut String, md_links: bool, feed: Option<&FeedBase>) -> &'a str {
    let is_space = |c: char| c.is_ascii_whitespace();
    loop {
        let gap = rest.len() - rest.trim_start_matches(|c: char| is_space(c) || c == '/').len();
        out.push_str(&rest[..gap]);
        rest = &rest[gap..];
        if rest.is_empty() {
            return rest;
        }
        if let Some(after) = rest.strip_prefix('>') {
            out.push('>');
            return after;
        }

        // An attribute name runs to whitespace, `/`, `>` or `=` (a leading `=` is part of it).
        let first = rest.chars().next().map_or(0, char::len_utf8);
        let name_len =
            rest[first..].find(|c: char| is_space(c) || matches!(c, '/' | '>' | '=')).map_or(rest.len(), |i| i + first);
        let name = &rest[..name_len];
        out.push_str(name);
        rest = &rest[name_len..];

        let before_eq = rest.len() - rest.trim_start_matches(is_space).len();
        let Some(after_eq) = rest[before_eq..].strip_prefix('=') else {
            continue; // No value; the loop copies the whitespace.
        };
        let before_value = after_eq.len() - after_eq.trim_start_matches(is_space).len();
        let value_start = before_eq + 1 + before_value;
        out.push_str(&rest[..value_start]);
        rest = &rest[value_start..];

        let (quote, value, len) = match rest.chars().next() {
            Some(q @ ('"' | '\'')) => match rest[1..].find(q) {
                Some(end) => (Some(q), &rest[1..=end], end + 2),
                // Unterminated: leave the rest of the tag alone.
                None => (None, "", rest.len()),
            },
            _ => {
                let end = rest.find(|c: char| is_space(c) || c == '>').unwrap_or(rest.len());
                (Some('"'), &rest[..end], end)
            }
        };
        let original = &rest[..len];
        rest = &rest[len..];
        match quote.and_then(|q| rewrite_value(name, value, md_links, feed).map(|v| (q, v))) {
            Some((q, value)) => {
                out.push(q);
                out.push_str(&html::escape(&value));
                out.push(q);
            }
            None => out.push_str(original),
        }
    }
}

/// The new value of an attribute, or `None` if it isn't a URL attribute or doesn't change.
fn rewrite_value(name: &str, raw: &str, md_links: bool, feed: Option<&FeedBase>) -> Option<String> {
    let name = name.to_ascii_lowercase();
    if !URL_ATTRS.contains(&name.as_str()) {
        return None;
    }
    let value = html::decode_entities(raw);
    let new = if name == "srcset" {
        rewrite_srcset(&value, feed)
    } else {
        rewrite_url(value.trim(), md_links && name == "href", feed)
    };
    (new != value && new != value.trim()).then_some(new)
}

/// `srcset` is a comma-separated list of `url [descriptor]`. A URL can itself contain
/// commas (`data:` URLs do), so it's split the way browsers split it: the URL runs to the
/// next whitespace, minus trailing commas, and descriptors run to the next comma.
fn rewrite_srcset(value: &str, feed: Option<&FeedBase>) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    loop {
        let gap = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',').len();
        out.push_str(&rest[..gap]);
        rest = &rest[gap..];
        if rest.is_empty() {
            return out;
        }
        let token = &rest[..rest.find(|c: char| c.is_ascii_whitespace()).unwrap_or(rest.len())];
        let url = token.trim_end_matches(',');
        out.push_str(&rewrite_url(url, false, feed));
        rest = &rest[url.len()..];
        if url.len() == token.len() {
            let mut depth = 0usize;
            let end = rest
                .char_indices()
                .find(|&(_, c)| {
                    match c {
                        '(' => depth += 1,
                        ')' => depth = depth.saturating_sub(1),
                        ',' if depth == 0 => return true,
                        _ => {}
                    }
                    false
                })
                .map_or(rest.len(), |(i, _)| i);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
        }
    }
}

fn find_ignore_case(haystack: &str, needle: &str) -> Option<usize> {
    let needle = needle.as_bytes();
    haystack.as_bytes().windows(needle.len()).position(|w| w.eq_ignore_ascii_case(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> FeedBase {
        FeedBase { site: "https://ex.com".into(), dir: "https://ex.com/posts/p/".into() }
    }

    fn site(html: &str) -> String {
        rewrite_html(html, true, None)
    }

    fn feed(html: &str) -> String {
        rewrite_html(html, false, Some(&base()))
    }

    #[test]
    fn md_to_html_cases() {
        assert_eq!(md_to_html("index.md"), "./");
        assert_eq!(md_to_html("INDEX.MD"), "./");
        assert_eq!(md_to_html("a/index.md?x#y"), "a/?x#y");
        assert_eq!(md_to_html("notes.md"), "notes.html");
        assert_eq!(md_to_html("a.b.md"), "a.b.html");
        assert_eq!(md_to_html(".md"), ".md");
        assert_eq!(md_to_html("pic.png"), "pic.png");
        assert_eq!(md_to_html("dir.md/pic.png"), "dir.md/pic.png");
    }

    #[test]
    fn url_classification() {
        assert_eq!(classify("https://a"), UrlKind::Absolute);
        assert_eq!(classify("mailto:x"), UrlKind::Absolute);
        assert_eq!(classify("//cdn/x"), UrlKind::Absolute);
        assert_eq!(classify("#x"), UrlKind::SamePage);
        assert_eq!(classify(""), UrlKind::SamePage);
        assert_eq!(classify("/a"), UrlKind::RootRelative);
        assert_eq!(classify("a/b:c"), UrlKind::Relative);
        assert_eq!(classify("./a"), UrlKind::Relative);
        assert_eq!(classify("1abc:x"), UrlKind::Relative);
    }

    #[test]
    fn site_rewrites_only_md_hrefs() {
        assert_eq!(site(r#"<a href="notes.md#x">n</a>"#), r#"<a href="notes.html#x">n</a>"#);
        assert_eq!(site(r#"<a class=x href='../o/index.md'>"#), r#"<a class=x href='../o/'>"#);
        assert_eq!(site(r#"<img src="pic.md">"#), r#"<img src="pic.md">"#);
        assert_eq!(site(r#"<a href="https://x.com/a.md">"#), r#"<a href="https://x.com/a.md">"#);
    }

    #[test]
    fn feed_absolutizes_every_url_attribute() {
        assert_eq!(
            feed(r#"<img src="pic.png" width="4"><video poster=/p.jpg src='v.mp4'></video>"#),
            r#"<img src="https://ex.com/posts/p/pic.png" width="4"><video poster="https://ex.com/p.jpg" src='https://ex.com/posts/p/v.mp4'></video>"#
        );
        assert_eq!(feed(r##"<a href="#top">"##), r##"<a href="#top">"##);
        assert_eq!(feed(r#"<a href="mailto:a@b.c">"#), r#"<a href="mailto:a@b.c">"#);
        // HTML posts don't get .md rewriting: the feed shows the same link as the site.
        assert_eq!(feed(r#"<a href="x.md">"#), r#"<a href="https://ex.com/posts/p/x.md">"#);
    }

    #[test]
    fn unchanged_markup_is_byte_identical() {
        let doc = "<!doctype html>\n<P CLASS = \"a\" data-x>t &amp; 1 < 2</p>\n<br/><input disabled>";
        assert_eq!(feed(doc), doc);
        assert_eq!(site(doc), doc);
    }

    #[test]
    fn attribute_syntax_variants() {
        assert_eq!(feed("<IMG SRC = \"a.png\">"), "<IMG SRC = \"https://ex.com/posts/p/a.png\">");
        assert_eq!(feed("<img\n  src=\"a.png\"\n/>"), "<img\n  src=\"https://ex.com/posts/p/a.png\"\n/>");
        assert_eq!(feed("<img src=a.png>"), "<img src=\"https://ex.com/posts/p/a.png\">");
        assert_eq!(feed("<img alt=\"x > y\" src=a.png>"), "<img alt=\"x > y\" src=\"https://ex.com/posts/p/a.png\">");
        assert_eq!(feed("<img data-src=\"a.png\">"), "<img data-src=\"a.png\">");
    }

    #[test]
    fn entities_are_decoded_and_reescaped() {
        assert_eq!(feed(r#"<a href="a?x=1&amp;y=2">"#), r#"<a href="https://ex.com/posts/p/a?x=1&amp;y=2">"#);
        assert_eq!(site(r#"<a href="&#110;otes.md">"#), r#"<a href="notes.html">"#);
    }

    #[test]
    fn comments_and_raw_text_are_skipped() {
        let doc = r#"<!-- <img src="a.png"> --><script>x = '<img src="a.png">'</script><style>a{}</style><img src="b.png">"#;
        assert_eq!(
            feed(doc),
            r#"<!-- <img src="a.png"> --><script>x = '<img src="a.png">'</script><style>a{}</style><img src="https://ex.com/posts/p/b.png">"#
        );
        assert_eq!(feed("<!-- <img src=a.png>"), "<!-- <img src=a.png>");
        assert_eq!(feed("<SCRIPT>'<a href=x>'</Script>"), "<SCRIPT>'<a href=x>'</Script>");
    }

    #[test]
    fn broken_markup_is_left_alone() {
        assert_eq!(feed("<img src=\"a.png"), "<img src=\"a.png");
        assert_eq!(feed("a < b <"), "a < b <");
        assert_eq!(feed("<img src"), "<img src");
        assert_eq!(feed("<img src="), "<img src=");
        assert_eq!(feed("</a><1>"), "</a><1>");
        assert_eq!(feed("<img é=1 src=a.png ü>"), "<img é=1 src=\"https://ex.com/posts/p/a.png\" ü>");
    }

    #[test]
    fn srcset_candidates_are_rewritten() {
        assert_eq!(
            feed(r#"<img srcset="a.png 1x, /b.png 2x,c.png">"#),
            r#"<img srcset="https://ex.com/posts/p/a.png 1x, https://ex.com/b.png 2x,https://ex.com/posts/p/c.png">"#
        );
        // A data: URL contains a comma but is one candidate.
        assert_eq!(
            feed(r#"<img srcset="data:image/png;base64,AAAA 1x, d.png 2x">"#),
            r#"<img srcset="data:image/png;base64,AAAA 1x, https://ex.com/posts/p/d.png 2x">"#
        );
    }
}

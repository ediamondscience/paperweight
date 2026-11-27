//! Markdown -> HTML with pulldown-cmark (DECISIONS #15), in one parse per file.

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};

use crate::links::{FeedBase, rewrite_html, rewrite_url};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    /// Text of the first `# ` heading, which is removed from `body` so the page skeleton
    /// can render it alongside the post's dates (DECISIONS #8).
    pub title: Option<String>,
    /// Plain text of the first paragraph that has any text (DECISIONS #8).
    pub summary: String,
    pub body: String,
    /// The body again with relative links made absolute, for RSS readers. Only produced
    /// when a [`FeedBase`] is given.
    pub feed_body: Option<String>,
}

/// CommonMark plus the common GitHub extensions. Deliberately no heading attributes or
/// other styling syntax (DECISIONS #21), and no "smart" punctuation rewriting.
fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_FOOTNOTES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
}

pub fn render(source: &str, feed: Option<&FeedBase>) -> Rendered {
    let mut events = join_html_lines(Parser::new_ext(source, options()));
    let title = take_title(&mut events);
    let summary = summary(&events);

    let mut body = String::with_capacity(source.len() * 3 / 2);
    html::push_html(&mut body, events.iter().cloned().map(|e| rewrite_links(e, None)));
    let feed_body = feed.map(|base| {
        let mut out = String::with_capacity(body.len());
        html::push_html(&mut out, events.into_iter().map(|e| rewrite_links(e, Some(base))));
        out
    });
    Rendered { title, summary, body, feed_body }
}

/// pulldown-cmark emits an HTML block one line at a time. Joining the lines lets
/// [`rewrite_html`] see a tag that spans several lines, or a whole `<script>`, at once.
fn join_html_lines<'a>(parser: impl Iterator<Item = Event<'a>>) -> Vec<Event<'a>> {
    let mut events: Vec<Event> = Vec::new();
    for event in parser {
        if let (Event::Html(line), Some(Event::Html(block))) = (&event, events.last_mut()) {
            *block = format!("{block}{line}").into();
            continue;
        }
        events.push(event);
    }
    events
}

/// Removes the first level-1 heading from `events` and returns its text.
fn take_title(events: &mut Vec<Event>) -> Option<String> {
    let start = events
        .iter()
        .position(|e| matches!(e, Event::Start(Tag::Heading { level: HeadingLevel::H1, .. })))?;
    let len = events[start..]
        .iter()
        .position(|e| matches!(e, Event::End(TagEnd::Heading(HeadingLevel::H1))))?;
    let heading: Vec<Event> = events.drain(start..=start + len).collect();
    let text = plain_text(&heading);
    (!text.is_empty()).then_some(text)
}

fn summary(events: &[Event]) -> String {
    let mut rest = events;
    while let Some(start) = rest.iter().position(|e| matches!(e, Event::Start(Tag::Paragraph))) {
        let Some(len) = rest[start..].iter().position(|e| matches!(e, Event::End(TagEnd::Paragraph))) else {
            break;
        };
        let text = plain_text(&rest[start..start + len]);
        if !text.is_empty() {
            return text;
        }
        rest = &rest[start + len..];
    }
    String::new()
}

/// The visible text in `events`, whitespace-collapsed. Image alt text is skipped.
fn plain_text(events: &[Event]) -> String {
    let mut text = String::new();
    let mut in_image = 0usize;
    for event in events {
        match event {
            Event::Start(Tag::Image { .. }) => in_image += 1,
            Event::End(TagEnd::Image) => in_image = in_image.saturating_sub(1),
            Event::Text(t) | Event::Code(t) if in_image == 0 => text.push_str(t),
            Event::SoftBreak | Event::HardBreak => text.push(' '),
            _ => {}
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn rewrite_links<'a>(event: Event<'a>, feed: Option<&FeedBase>) -> Event<'a> {
    match event {
        Event::Start(Tag::Link { link_type, dest_url, title, id }) => Event::Start(Tag::Link {
            link_type,
            dest_url: rewrite_url(&dest_url, true, feed).into(),
            title,
            id,
        }),
        Event::Start(Tag::Image { link_type, dest_url, title, id }) => Event::Start(Tag::Image {
            link_type,
            dest_url: rewrite_url(&dest_url, false, feed).into(),
            title,
            id,
        }),
        // Raw HTML gets the same treatment (DECISIONS #26).
        Event::Html(raw) => Event::Html(rewrite_html(&raw, true, feed).into()),
        Event::InlineHtml(raw) => Event::InlineHtml(rewrite_html(&raw, true, feed).into()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> FeedBase {
        FeedBase { site: "https://ex.com".into(), dir: "https://ex.com/posts/p/".into() }
    }

    #[test]
    fn extracts_and_removes_the_first_h1() {
        let r = render("intro\n\n# The *Title* `x`\n\nbody\n\n# Second\n", None);
        assert_eq!(r.title.as_deref(), Some("The Title x"));
        assert!(!r.body.contains("The <em>Title"), "{}", r.body);
        assert!(r.body.contains("<h1>Second</h1>"), "{}", r.body);
    }

    #[test]
    fn setext_h1_counts_too() {
        assert_eq!(render("Hello\n=====\n\nbody", None).title.as_deref(), Some("Hello"));
    }

    #[test]
    fn no_h1_means_no_title() {
        let r = render("## Not a title\n\ntext", None);
        assert_eq!(r.title, None);
        assert!(r.body.contains("<h2>Not a title</h2>"));
    }

    #[test]
    fn summary_is_first_paragraph_with_text() {
        let r = render("# T\n\n![alt text](pic.png)\n\nFirst *real*\nparagraph.\n\nSecond.", None);
        assert_eq!(r.summary, "First real paragraph.");
    }

    #[test]
    fn summary_is_empty_without_paragraphs() {
        assert_eq!(render("# Only a title", None).summary, "");
    }

    #[test]
    fn extensions_are_enabled() {
        let r = render("| a |\n|---|\n| b |\n\n~~gone~~\n\n- [x] done\n\nnote[^1]\n\n[^1]: foot\n", None);
        assert!(r.body.contains("<table>"), "{}", r.body);
        assert!(r.body.contains("<del>gone</del>"), "{}", r.body);
        assert!(r.body.contains("type=\"checkbox\""), "{}", r.body);
        assert!(r.body.contains("footnote"), "{}", r.body);
    }

    #[test]
    fn heading_attribute_syntax_is_not_enabled() {
        let r = render("## Hi {#id .class}", None);
        assert!(r.body.contains("{#id .class}"), "{}", r.body);
    }

    #[test]
    fn raw_html_passes_through() {
        let r = render("<p style=\"color:red\">red</p>\n\ninline <b>bold</b>", None);
        assert!(r.body.contains("<p style=\"color:red\">red</p>"), "{}", r.body);
        assert!(r.body.contains("<b>bold</b>"), "{}", r.body);
    }

    #[test]
    fn code_blocks_get_language_classes() {
        let r = render("```rust\nfn main() {}\n```", None);
        assert!(r.body.contains("class=\"language-rust\""), "{}", r.body);
    }

    #[test]
    fn md_links_point_at_rendered_pages() {
        let r = render(
            "[a](../other/index.md) [b](notes.md#part) [c](/posts/x/index.md) [d](https://x.com/README.md) [e](index.md)",
            None,
        );
        assert!(r.body.contains("href=\"../other/\""), "{}", r.body);
        assert!(r.body.contains("href=\"notes.html#part\""), "{}", r.body);
        assert!(r.body.contains("href=\"/posts/x/\""), "{}", r.body);
        assert!(r.body.contains("href=\"https://x.com/README.md\""), "{}", r.body);
        assert!(r.body.contains("href=\"./\""), "{}", r.body);
    }

    #[test]
    fn non_md_links_and_images_are_untouched_in_the_body() {
        let r = render("[a](pic.png) ![b](pic.png) [c](#top) [d](mailto:a@b.c)", None);
        assert!(r.body.contains("href=\"pic.png\""));
        assert!(r.body.contains("src=\"pic.png\""));
        assert!(r.body.contains("href=\"#top\""));
        assert!(r.body.contains("href=\"mailto:a@b.c\""));
    }

    #[test]
    fn feed_body_has_absolute_links() {
        let r = render("![i](pic.png) [o](../o/index.md) [r](/css/x.css) [f](#fn) [e](https://e.org)", Some(&base()));
        let feed = r.feed_body.unwrap();
        assert!(feed.contains("src=\"https://ex.com/posts/p/pic.png\""), "{feed}");
        assert!(feed.contains("href=\"https://ex.com/posts/p/../o/\""), "{feed}");
        assert!(feed.contains("href=\"https://ex.com/css/x.css\""), "{feed}");
        assert!(feed.contains("href=\"#fn\""), "{feed}");
        assert!(feed.contains("href=\"https://e.org\""), "{feed}");
        // The page body itself keeps relative links.
        assert!(r.body.contains("src=\"pic.png\""));
    }

    #[test]
    fn raw_html_links_follow_the_same_rules() {
        let src = "<figure>\n<img\n  src=\"pic.png\" width=\"400\">\n</figure>\n\nSee <a href=\"notes.md\">notes</a> and\n<a\nhref=\"/x/index.md\">x</a>.\n";
        let r = render(src, Some(&base()));
        assert!(r.body.contains("src=\"pic.png\""), "{}", r.body);
        assert!(r.body.contains("<a href=\"notes.html\">"), "{}", r.body);
        assert!(r.body.contains("href=\"/x/\""), "{}", r.body);
        let feed = r.feed_body.unwrap();
        assert!(feed.contains("<img\n  src=\"https://ex.com/posts/p/pic.png\" width=\"400\">"), "{feed}");
        assert!(feed.contains("href=\"https://ex.com/posts/p/notes.html\""), "{feed}");
        assert!(feed.contains("href=\"https://ex.com/x/\""), "{feed}");
    }

    #[test]
    fn code_that_shows_html_is_not_rewritten() {
        let r = render("`<a href=\"x.md\">`\n\n    <img src=\"a.png\">\n", Some(&base()));
        assert!(r.body.contains("&lt;a href=\"x.md\"&gt;"), "{}", r.body);
        assert!(r.feed_body.unwrap().contains("&lt;img src=\"a.png\"&gt;"));
    }

    #[test]
    fn no_feed_base_means_no_feed_body() {
        assert_eq!(render("hi", None).feed_body, None);
    }
}

//! `/feed.xml`: RSS 2.0 with full post content (DECISIONS #20).

use std::fmt::Write;

pub struct Item<'a> {
    pub title: &'a str,
    /// Absolute URL of the post.
    pub link: String,
    /// RFC 2822 date.
    pub pub_date: &'a str,
    /// The post's full HTML, with absolute links.
    pub content: &'a str,
}

/// Escapes text for XML, dropping characters XML 1.0 forbids outright (most control
/// characters), which would otherwise make the whole feed unparseable.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// `site_url` has no trailing slash.
pub fn rss(site_title: &str, site_url: &str, items: &[Item]) -> String {
    let title = escape(site_title);
    let url = escape(site_url);
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    out.push_str("<rss version=\"2.0\" xmlns:atom=\"http://www.w3.org/2005/Atom\">\n<channel>\n");
    let _ = writeln!(out, "<title>{title}</title>");
    let _ = writeln!(out, "<link>{url}/</link>");
    let _ = writeln!(out, "<description>{title}</description>");
    let _ = writeln!(out, "<atom:link href=\"{url}/feed.xml\" rel=\"self\" type=\"application/rss+xml\"/>");
    for item in items {
        let link = escape(&item.link);
        out.push_str("<item>\n");
        let _ = writeln!(out, "<title>{}</title>", escape(item.title));
        let _ = writeln!(out, "<link>{link}</link>");
        let _ = writeln!(out, "<guid isPermaLink=\"true\">{link}</guid>");
        let _ = writeln!(out, "<pubDate>{}</pubDate>", escape(item.pub_date));
        let _ = writeln!(out, "<description>{}</description>", escape(item.content));
        out.push_str("</item>\n");
    }
    out.push_str("</channel>\n</rss>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_a_feed() {
        let items = [Item {
            title: "Fish & Chips",
            link: "https://ex.com/posts/fish/".into(),
            pub_date: "Thu, 1 Jan 2026 10:00:00 +0000",
            content: "<p>Hi <a href=\"https://ex.com/x\">x</a></p>",
        }];
        let xml = rss("My \"Blog\"", "https://ex.com", &items);
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<rss version=\"2.0\""));
        assert!(xml.contains("<title>My &quot;Blog&quot;</title>"), "{xml}");
        assert!(xml.contains("<link>https://ex.com/</link>"), "{xml}");
        assert!(xml.contains("<atom:link href=\"https://ex.com/feed.xml\""), "{xml}");
        assert!(xml.contains("<title>Fish &amp; Chips</title>"), "{xml}");
        assert!(xml.contains("<guid isPermaLink=\"true\">https://ex.com/posts/fish/</guid>"), "{xml}");
        assert!(xml.contains("<pubDate>Thu, 1 Jan 2026 10:00:00 +0000</pubDate>"), "{xml}");
        assert!(xml.contains("<description>&lt;p&gt;Hi &lt;a href=&quot;https://ex.com/x&quot;&gt;x&lt;/a&gt;&lt;/p&gt;</description>"), "{xml}");
        assert!(xml.ends_with("</channel>\n</rss>\n"));
    }

    #[test]
    fn empty_feed_is_valid() {
        let xml = rss("T", "https://ex.com", &[]);
        assert!(!xml.contains("<item>"));
        assert!(xml.contains("</channel>"));
    }

    #[test]
    fn strips_characters_xml_forbids() {
        assert_eq!(escape("a\u{0}b\u{c}c\td\ne"), "abc\td\ne");
    }
}

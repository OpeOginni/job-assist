//! HTML job descriptions to plain text: one line per paragraph, heading or list item.
//! Same aim as career-ops `providers/_html-to-text.mjs` (MIT), written smaller.

const BLOCKS: &[&str] = &[
    "p",
    "div",
    "br",
    "ul",
    "ol",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "tr",
    "table",
    "section",
    "article",
    "header",
    "footer",
    "blockquote",
    "pre",
    "hr",
    "dl",
    "dt",
    "dd",
];
const SKIPPED: &[&str] = &["script", "style", "head", "title"];
/// Tags that sit inside a line. With `BLOCKS`, `SKIPPED`, `li`, `td` and `th`, the tags whose
/// escaped form (`&lt;strong&gt;`) shows a whole description was escaped.
const INLINE: &[&str] = &[
    "a", "b", "i", "u", "em", "strong", "span", "font", "small", "sup", "sub", "img", "tbody",
    "thead", "body", "html",
];

pub fn html_to_text(html: &str) -> String {
    // Greenhouse escapes its HTML (`&lt;p&gt;`): unescape once more when the text has no tag of
    // its own and an escaped one. "vector&lt;int&gt;" in a description is text either way.
    let unescaped;
    let html = if !has_tags(html) && has_escaped_tags(html) {
        unescaped = html_escape::decode_html_entities(html).into_owned();
        &unescaped
    } else {
        html
    };

    let mut out = Lines::default();
    // Plain text keeps its own line breaks.
    if !has_tags(html) {
        for line in html.lines() {
            out.text(line);
            out.break_line();
        }
        return out.lines.join("\n");
    }
    let mut rest = html;
    let mut skipping: Option<String> = None;
    while !rest.is_empty() {
        let Some(open) = rest.find('<') else {
            if skipping.is_none() {
                out.text(rest);
            }
            break;
        };
        let tag_and_rest = &rest[open + 1..];
        if !starts_tag(tag_and_rest) {
            if skipping.is_none() {
                out.text(&rest[..open + 1]);
            }
            rest = tag_and_rest;
            continue;
        }
        if skipping.is_none() {
            out.text(&rest[..open]);
        }
        // A comment ends at `-->`, whatever `>` it holds.
        if let Some(comment) = tag_and_rest.strip_prefix("!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let Some(close) = tag_end(tag_and_rest) else {
            if skipping.is_none() {
                out.text(&rest[open..]);
            }
            break;
        };
        let tag = &tag_and_rest[..close];
        rest = &tag_and_rest[close + 1..];

        let closing = tag.starts_with('/');
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if let Some(skip) = &skipping {
            if closing && *skip == name {
                skipping = None;
            }
            continue;
        }
        // Browsers ignore the `/` in `<script/>`: skip to its closing tag when there is one.
        if !closing
            && SKIPPED.contains(&name.as_str())
            && !(tag.ends_with('/') && !rest.to_ascii_lowercase().contains(&format!("</{name}")))
        {
            skipping = Some(name);
        } else if name == "li" {
            // An empty item leaves no dash behind.
            if closing && out.current.trim() == "-" {
                out.current.clear();
            }
            out.break_line();
            // A nested list's first item reuses the dash its parent left open.
            if !closing && out.current.is_empty() {
                out.current.push_str("- ");
            }
        } else if BLOCKS.contains(&name.as_str()) {
            out.break_line();
        } else if name == "td" || name == "th" {
            out.text(" ");
        }
    }
    out.break_line();
    out.lines.join("\n")
}

/// A tag starts with a letter, `/`, `!` or `?`; any other `<` is text ("Salary < $100k").
fn starts_tag(after_lt: &str) -> bool {
    after_lt.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?'))
}

fn has_tags(html: &str) -> bool {
    html.match_indices('<')
        .any(|(i, _)| starts_tag(&html[i + 1..]))
}

/// An escaped HTML tag such as `&lt;p&gt;` or `&lt;/li&gt;`, named in lowercase as feeds write
/// them: "List&lt;Table&gt;" is not one.
fn has_escaped_tags(html: &str) -> bool {
    html.match_indices("&lt;").any(|(i, lt)| {
        let after = &html[i + lt.len()..];
        let after = after.strip_prefix('/').unwrap_or(after);
        let name: String = after
            .chars()
            .take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            .collect();
        let rest = &after[name.len()..];
        (rest.starts_with("&gt;") || rest.starts_with([' ', '/']))
            && [BLOCKS, SKIPPED, INLINE, &["li", "td", "th"]]
                .iter()
                .any(|list| list.contains(&name.as_str()))
    })
}

/// Where a tag's `>` is, past any `>` inside a quoted attribute value (`title="a > b"`). A quote
/// still open at the next `<` was never closed: the first `>` ends the tag.
fn tag_end(tag_and_rest: &str) -> Option<usize> {
    let first = tag_and_rest.find('>')?;
    let mut quote: Option<char> = None;
    let mut after_equals = false;
    for (i, c) in tag_and_rest.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) if c == '<' => return Some(first),
            Some(_) => {}
            None if c == '>' => return Some(i),
            None if after_equals && matches!(c, '"' | '\'') => quote = Some(c),
            None => {}
        }
        if quote.is_none() && !c.is_whitespace() {
            after_equals = c == '=';
        }
    }
    Some(first)
}

#[derive(Default)]
struct Lines {
    lines: Vec<String>,
    current: String,
}

impl Lines {
    fn text(&mut self, raw: &str) {
        let decoded = html_escape::decode_html_entities(raw).replace('\u{a0}', " ");
        for word_or_space in decoded.split_inclusive(char::is_whitespace) {
            let word = word_or_space.trim_end();
            let spaced = word.len() != word_or_space.len();
            if !word.is_empty() {
                self.current.push_str(word);
            }
            if spaced && !self.current.is_empty() && !self.current.ends_with(' ') {
                self.current.push(' ');
            }
        }
    }

    fn break_line(&mut self) {
        let line = self.current.trim();
        // `<li><p>text</p></li>`: keep the dash with its text.
        if line == "-" {
            return;
        }
        if !line.is_empty() {
            self.lines.push(line.to_string());
        }
        self.current.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::html_to_text;

    #[test]
    fn paragraphs_lists_and_entities() {
        let html = "<h2>About</h2><p>We&rsquo;re  small &amp;\n kind.</p><ul><li><p>Write SQL</p></li><li>Ship&nbsp;it</li></ul><script>x()</script>";
        assert_eq!(
            html_to_text(html),
            "About\nWe’re small & kind.\n- Write SQL\n- Ship it"
        );
    }

    #[test]
    fn escaped_html() {
        let html = "&lt;p&gt;One&lt;/p&gt;&lt;p&gt;Two &amp;amp; three&lt;br&gt;four&lt;/p&gt;";
        assert_eq!(html_to_text(html), "One\nTwo & three\nfour");
    }

    #[test]
    fn plain_text_passes_through() {
        assert_eq!(html_to_text("Just text, 5 < 6."), "Just text, 5 < 6.");
        assert_eq!(
            html_to_text("About us\r\n\n  We  care.\n- Nights &amp; weekends"),
            "About us\nWe care.\n- Nights & weekends"
        );
    }

    #[test]
    fn bare_angle_brackets_are_text() {
        assert_eq!(html_to_text("<p>Salary < $100k</p>"), "Salary < $100k");
        assert_eq!(html_to_text("&lt;p&gt;5 &lt; 6&lt;/p&gt;"), "5 < 6");
        assert_eq!(
            html_to_text("< 3 years, > 99% uptime"),
            "< 3 years, > 99% uptime"
        );
    }

    #[test]
    fn nested_and_empty_list_items() {
        assert_eq!(
            html_to_text("<ul><li><ul><li>Child</li></ul></li></ul>"),
            "- Child"
        );
        assert_eq!(html_to_text("<ul><li></li></ul><p>After</p>"), "After");
    }

    #[test]
    fn many_self_closed_tags_stay_fast() {
        let html = "<p>line<br/></p>".repeat(50_000);
        let start = std::time::Instant::now();
        assert_eq!(html_to_text(&html).lines().count(), 50_000);
        assert!(
            start.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn code_in_descriptions_keeps_its_brackets() {
        // Few tags and many escaped brackets: still one unescape, by the browser's rules.
        assert_eq!(
            html_to_text(
                "<p>C++: vector&lt;int&gt;, map&lt;string, int&gt;, Java List&lt;T&gt;</p>"
            ),
            "C++: vector<int>, map<string, int>, Java List<T>"
        );
        assert_eq!(
            html_to_text("Experience with vector&lt;int&gt; and Optional&lt;Table&gt;"),
            "Experience with vector<int> and Optional<Table>"
        );
        // Escaped HTML holding code: unescaped once, the code stays text.
        assert_eq!(
            html_to_text(
                "&lt;p&gt;Use vector&amp;lt;int&amp;gt;&lt;/p&gt;&lt;ul&gt;&lt;li&gt;C++&lt;/li&gt;&lt;/ul&gt;"
            ),
            "Use vector<int>\n- C++"
        );
        assert_eq!(
            html_to_text("&lt;strong&gt;Role&lt;/strong&gt; &lt;br/&gt;Data"),
            "Role\nData"
        );
    }

    #[test]
    fn angle_brackets_inside_attributes() {
        assert_eq!(
            html_to_text("<p><a title=\"pay > 50k\" href='x'>Apply</a> now</p>"),
            "Apply now"
        );
        assert_eq!(
            html_to_text("<p data-x='a>b' class=\"c\">One</p><p>Two</p>"),
            "One\nTwo"
        );
        // A quote that never closes does not swallow the rest.
        assert_eq!(html_to_text("<p title=\"oops>Text</p>"), "Text");
        assert_eq!(html_to_text("<p class=it's>Text</p>"), "Text");
        let broken = "<p title=\"x>line</p>".repeat(50_000);
        let start = std::time::Instant::now();
        assert_eq!(html_to_text(&broken).lines().count(), 50_000);
        assert!(
            start.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn comments_and_self_closed_scripts() {
        assert_eq!(
            html_to_text("<!--[if gte mso 9]><xml>meta</xml><![endif]--><p>Role</p>"),
            "Role"
        );
        assert_eq!(
            html_to_text("<script type=\"text/javascript\"/>alert(1)</script><p>Role</p>"),
            "Role"
        );
    }
}

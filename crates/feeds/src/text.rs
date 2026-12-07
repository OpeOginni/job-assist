//! HTML job descriptions to plain text: one line per paragraph, heading or list item.
//! Same aim as career-ops `providers/_html-to-text.mjs` (MIT), written smaller.

const BLOCKS: &[&str] = &[
    "p", "div", "br", "ul", "ol", "h1", "h2", "h3", "h4", "h5", "h6", "tr", "table", "section",
    "article", "header", "footer", "blockquote", "pre", "hr", "dl", "dt", "dd",
];
const SKIPPED: &[&str] = &["script", "style", "head", "title"];

pub fn html_to_text(html: &str) -> String {
    // Greenhouse escapes its HTML (`&lt;p&gt;`): unescape once more when that is the case.
    let unescaped;
    let html = if html.contains("&lt;") && html.matches("&lt;").count() > html.matches('<').count() {
        unescaped = html_escape::decode_html_entities(html).into_owned();
        &unescaped
    } else {
        html
    };

    let mut out = Lines::default();
    let mut rest = html;
    let mut skipping: Option<String> = None;
    while !rest.is_empty() {
        let Some(open) = rest.find('<') else {
            if skipping.is_none() {
                out.text(rest);
            }
            break;
        };
        if skipping.is_none() {
            out.text(&rest[..open]);
        }
        let tag_and_rest = &rest[open + 1..];
        let Some(close) = tag_and_rest.find('>') else {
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
        if !closing && SKIPPED.contains(&name.as_str()) && !tag.ends_with('/') {
            skipping = Some(name);
        } else if name == "li" {
            out.break_line();
            if !closing {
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
        assert_eq!(html_to_text(html), "About\nWe’re small & kind.\n- Write SQL\n- Ship it");
    }

    #[test]
    fn escaped_html() {
        let html = "&lt;p&gt;One&lt;/p&gt;&lt;p&gt;Two &amp;amp; three&lt;br&gt;four&lt;/p&gt;";
        assert_eq!(html_to_text(html), "One\nTwo & three\nfour");
    }

    #[test]
    fn plain_text_passes_through() {
        assert_eq!(html_to_text("Just text, 5 < 6."), "Just text, 5 < 6.");
    }
}

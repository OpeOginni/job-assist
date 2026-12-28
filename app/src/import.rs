//! Adding a CV from a file: pull the text out here, let the assistant tidy its lines, and keep its
//! version only when it changed no words.

use std::io::Read;
use std::path::Path;

use reader_core::{CancelToken, Document};
use reader_export::{Format, Options, TextMode, export};
use serde_json::json;

use crate::opencode::{AGENT, Client, ModelRef};
use crate::paths::Paths;
use crate::store::{Profile, read_json};

pub const NO_TEXT: &str =
    "We couldn't read any text in that file. Try a Word file, or paste your CV here.";
/// A CV is a few pages; anything larger is not one.
const MAX_FILE: u64 = 20 * 1024 * 1024;
/// The most text a Word file's parts may unpack to, all together. A small file can unpack to
/// gigabytes; a CV's text is far less than this.
const MAX_DOCX_TEXT: u64 = 16 * 1024 * 1024;

/// The text of a PDF, Word (.docx) or plain text file.
pub fn extract(path: &Path) -> Result<String, String> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "pdf" | "docx" | "txt" | "md") {
        return Err("Choose a PDF, a Word file (.docx) or a text file.".into());
    }
    let size = std::fs::metadata(path)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?
        .len();
    if size > MAX_FILE {
        return Err("That file is larger than 20 MB, too large for a CV. Try a smaller copy, or paste your CV here.".into());
    }
    let text = match ext.as_str() {
        // A panic here would leave the import running for ever.
        "pdf" => std::panic::catch_unwind(|| pdf_text(path))
            .ok()
            .flatten()
            .ok_or(NO_TEXT)?,
        "docx" => docx_text(path)?,
        _ => decode_text(
            &std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?,
        ),
    };
    if text.split_whitespace().next().is_none() {
        return Err(NO_TEXT.into());
    }
    Ok(text)
}

/// A PDF's lines in reading order. None when a page can't be read: a CV with a page missing would look
/// whole.
fn pdf_text(path: &Path) -> Option<String> {
    let doc = Document::open(path).ok()?;
    let pages: Vec<usize> = (0..doc.page_count()).collect();
    let options = Options {
        format: Format::Text,
        text_mode: TextMode::Lines,
        ..Options::default()
    };
    let mut text = Vec::new();
    let report = export(&doc, &pages, &options, None, &CancelToken::new(), &mut text).ok()?;
    report
        .failed_pages
        .is_empty()
        .then(|| String::from_utf8(text).ok())?
}

/// A text file's characters: UTF-8, UTF-16 with a byte-order mark, else Windows-1252.
fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |bytes: &[u8], word: fn([u8; 2]) -> u16| {
        String::from_utf16_lossy(
            &bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&c| word(c))
                .collect::<Vec<_>>(),
        )
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.to_owned(),
            Err(_) => bytes.iter().map(|&b| windows_1252(b)).collect(),
        },
    }
}

fn windows_1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9F => HIGH[(b - 0x80) as usize],
        _ => b as char,
    }
}

/// The text of the headers (contact details often sit there), then `word/document.xml`: the
/// `w:t` runs, a line break per paragraph.
fn docx_text(path: &Path) -> Result<String, String> {
    let unreadable = |_| {
        "That Word file could not be opened. Save it again as .docx, or paste your CV here."
            .to_owned()
    };
    let file =
        std::fs::File::open(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(unreadable)?;
    let mut headers: Vec<String> = zip
        .file_names()
        // A name that cannot be read is not one of Word's own.
        .filter_map(Result::ok)
        .filter(|n| {
            n.strip_prefix("word/header")
                .and_then(|r| r.strip_suffix(".xml"))
                .is_some_and(|r| r.chars().all(|c| c.is_ascii_digit()))
        })
        .map(|n| n.into_owned())
        .collect();
    headers.sort();
    let mut out = String::new();
    let mut left = MAX_DOCX_TEXT;
    let mut read = |name: &str| -> Result<String, String> {
        let mut xml = Vec::new();
        zip.by_name(name)
            .map_err(unreadable)?
            .take(left + 1)
            .read_to_end(&mut xml)
            .map_err(|e| e.to_string())?;
        left = left.checked_sub(xml.len() as u64).ok_or(
            "That Word file holds far more than a CV. Save it again as .docx, or paste your CV here.",
        )?;
        let xml = String::from_utf8(xml).map_err(|e| e.to_string())?;
        Ok(document_xml_text(&xml))
    };
    let mut seen = Vec::new();
    for name in &headers {
        let text = read(name)?;
        // The first, even and odd page headers often say the same.
        if !text.trim().is_empty() && !seen.contains(&text) {
            out.push_str(&text);
            seen.push(text);
        }
    }
    out.push_str(&read("word/document.xml")?);
    Ok(out)
}

fn document_xml_text(xml: &str) -> String {
    let mut out = String::new();
    let mut in_text = false;
    // Inside `<mc:Fallback>`: a copy of the content just before it, for older Word versions.
    let mut fallback = 0usize;
    let mut rest = xml;
    while let Some(open) = rest.find('<') {
        if in_text && fallback == 0 {
            out.push_str(&unescape(&rest[..open]));
        }
        let Some(close) = rest[open..].find('>') else {
            break;
        };
        let tag = &rest[open + 1..open + close];
        let closing = tag.starts_with('/');
        let empty = tag.ends_with('/');
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_ascii_whitespace() || c == '/')
            .next()
            .unwrap_or_default();
        match name {
            "mc:Fallback" if closing => fallback = fallback.saturating_sub(1),
            "mc:Fallback" if !empty => fallback += 1,
            _ if fallback > 0 => {}
            "w:t" => in_text = !closing && !empty,
            "w:tab" if !closing => out.push('\t'),
            "w:br" | "w:cr" if !closing => out.push('\n'),
            "w:p" if closing => out.push('\n'),
            _ => {}
        }
        rest = &rest[open + close + 1..];
    }
    out
}

/// XML text with its entities and character references decoded.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let decoded = rest.find(';').filter(|&end| end <= 12).and_then(|end| {
            let c = match &rest[1..end] {
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "amp" => '&',
                name => {
                    let n = name
                        .strip_prefix("#x")
                        .or_else(|| name.strip_prefix("#X"))
                        .map(|h| u32::from_str_radix(h, 16));
                    let n = n
                        .or_else(|| name.strip_prefix('#').map(str::parse::<u32>))?
                        .ok()?;
                    char::from_u32(n)?
                }
            };
            Some((c, end))
        });
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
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

/// Words for the check: split on white space, bullet marks stripped, empty ones dropped. A minus
/// sign stays when a digit follows it ("-5%").
fn words(text: &str) -> Vec<&str> {
    const BULLETS: &[char] = &[
        '•', '●', '▪', '◦', '·', '‣', '∙', '○', '■', '□', '►', '➢', '✓', '*', '-', '–', '—',
        '\u{f0b7}', '\u{f0a7}',
    ];
    text.split_whitespace()
        .map(|w| {
            let mut w = w.trim_end_matches(BULLETS);
            while let Some(c) = w.chars().next().filter(|c| BULLETS.contains(c)) {
                if c == '-' && w[1..].starts_with(|d: char| d.is_ascii_digit()) {
                    break;
                }
                w = &w[c.len_utf8()..];
            }
            w
        })
        .filter(|w| !w.is_empty())
        .collect()
}

/// The tidy CV is the raw text with only line breaks moved: its words appear in `raw` in the same
/// order, unchanged, and at least nine in ten of the raw letters are kept (page numbers and
/// repeated headers may go). A word run together in the file may be split ("EXPERIENCEData"), and
/// one broken by a hyphen at a line end may be joined ("manage-" "ment").
pub fn same_words(tidy: &str, raw: &str) -> bool {
    let raw = words(raw);
    let total: usize = raw.iter().map(|w| w.len()).sum();
    let mut kept = 0;
    // The raw word being read, and what is left of it after a split.
    let (mut i, mut cur) = (0, raw.first().copied().unwrap_or_default());
    let tidy = words(tidy);
    for (n, &t) in tidy.iter().enumerate() {
        let split = cur.len() < raw.get(i).map_or(0, |w| w.len());
        // Where `t` is found: the raw word it ends in, what is left of that word, letters kept.
        let mut found = None;
        for j in i..raw.len() {
            let w = if j == i { cur } else { raw[j] };
            if w == t {
                found = Some((j + 1, "", t.len()));
                break;
            }
            // A split: the rest of the raw word must be where the next tidy word starts.
            if let Some(rest) = w.strip_prefix(t).filter(|r| !r.is_empty())
                && tidy
                    .get(n + 1)
                    .is_some_and(|next| rest.starts_with(next) || next.starts_with(rest))
            {
                found = Some((j, rest, t.len()));
                break;
            }
            if let Some(mut left) = t.strip_prefix(w) {
                let mut k = j;
                while !left.is_empty() && k + 1 < raw.len() {
                    k += 1;
                    match left
                        .strip_prefix(raw[k])
                        .or_else(|| left.strip_prefix('-').and_then(|l| l.strip_prefix(raw[k])))
                    {
                        Some(l) => left = l,
                        None => break,
                    }
                }
                if left.is_empty() && k > j {
                    found = Some((
                        k + 1,
                        "",
                        w.len() + raw[j + 1..=k].iter().map(|w| w.len()).sum::<usize>(),
                    ));
                    break;
                }
            }
            // What is left of a split word is the next word: it cannot be skipped.
            if split {
                return false;
            }
        }
        let Some((next, rest, letters)) = found else {
            return false;
        };
        kept += letters;
        i = next;
        cur = if rest.is_empty() {
            raw.get(i).copied().unwrap_or_default()
        } else {
            rest
        };
    }
    kept * 10 >= total * 9
}

/// What a CV import produced: the CV text to show, the profile with empty fields filled, and
/// which of roles, their other names, locations and level the import filled. `note`: why the
/// assistant could not read the CV, when it could not.
pub struct Imported {
    pub cv: String,
    pub profile: Profile,
    pub filled: Filled,
    pub note: Option<String>,
}

/// The profile fields an import filled.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Filled {
    pub roles: bool,
    pub other_titles: bool,
    pub locations: bool,
    pub seniority: bool,
}

/// Saves the raw text, has the assistant tidy it (`ja-profile`), keeps the tidy version only when
/// it passes [`same_words`], saves the CV and fills the profile fields that are still empty.
/// When the assistant says the text is not a CV, nothing is saved. The conversation is deleted at
/// the end: it belongs to no job.
pub fn import_cv(
    client: Option<&Client>,
    model: Option<&ModelRef>,
    paths: &Paths,
    raw: &str,
) -> Result<Imported, String> {
    crate::store::write_text(&paths.app_file("cv.raw.txt"), raw)?;
    let _ = std::fs::remove_file(paths.app_file("profile.suggested.json"));
    let (tidy, note) = match (client, model) {
        (Some(client), Some(model)) => match tidy(client, model, paths) {
            Ok(tidy) => (tidy, None),
            Err(e) => {
                eprintln!("The CV could not be tidied: {e}");
                (None, Some(not_read(&e)))
            }
        },
        _ => (None, None),
    };
    let mut done = finish_cv(paths, raw, tidy)?;
    done.note = note;
    Ok(done)
}

/// Said when the assistant could not read the CV: it is saved as given, and nothing was filled.
fn not_read(why: &str) -> String {
    format!(
        "Your CV is saved, but the assistant could not read it to fill in your job search. {why}"
    )
}

/// What [`import_cv`] does once the assistant is done: `tidy` is its `cv.tidy.txt`, when it wrote one.
fn finish_cv(paths: &Paths, raw: &str, tidy: Option<String>) -> Result<Imported, String> {
    let suggested = read_json::<serde_json::Value>(&paths.app_file("profile.suggested.json")).ok();
    if let Some(error) = suggested.as_ref().and_then(|v| v["error"].as_str()) {
        return Err(format!("That doesn't look like a CV: {}", error.trim()));
    }
    let tidied = tidy
        .as_deref()
        .is_some_and(|t| t.split_whitespace().next().is_some() && same_words(t, raw));
    let cv = if tidied {
        tidy.unwrap_or_default()
    } else {
        raw.to_owned()
    };
    let cv = cv.trim().to_owned();
    paths.save_cv(&cv)?;

    // The CV is saved either way; a profile that cannot be read is left alone.
    let suggested = suggested.and_then(|v| serde_json::from_value::<Profile>(v).ok());
    let mut filled = Filled::default();
    let fill = |profile: &mut Profile| {
        let Some(suggested) = suggested else {
            return false;
        };
        if profile.target_roles.is_empty() && !suggested.target_roles.is_empty() {
            profile.target_roles = suggested.target_roles;
            filled.roles = true;
            // Other names only for the roles they go with.
            if profile.other_titles.is_empty() && !suggested.other_titles.is_empty() {
                profile.other_titles = suggested.other_titles;
                filled.other_titles = true;
            }
        }
        let mut places: Vec<String> = suggested
            .locations
            .iter()
            .map(|l| crate::store::town(l))
            .collect();
        places.retain(|p| !p.is_empty());
        if profile.locations.is_empty() && !places.is_empty() {
            profile.locations = places;
            filled.locations = true;
        }
        if profile.seniority.trim().is_empty() && !suggested.seniority.trim().is_empty() {
            profile.seniority = suggested.seniority;
            filled.seniority = true;
        }
        filled != Filled::default()
    };
    let profile = match paths.update_profile(fill) {
        Ok(profile) => profile,
        Err(e) if e == crate::store::PROFILE_UNREAD => Profile::default(),
        Err(e) => return Err(e),
    };
    if !tidied {
        eprintln!(
            "The CV is kept as the file gave it: the tidied version changed words or was missing."
        );
    }
    Ok(Imported {
        cv,
        profile,
        filled,
        note: None,
    })
}

/// Runs `ja-profile` and returns the `cv.tidy.txt` it wrote. `cv.txt` stays as it is until the
/// result is checked and saved.
fn tidy(client: &Client, model: &ModelRef, paths: &Paths) -> Result<Option<String>, String> {
    let out = paths.app_file("cv.tidy.txt");
    let _ = std::fs::remove_file(&out);
    let session =
        client.create_session_as(AGENT, "Read a new CV", model, json!({ "kind": "import" }))?;
    let result = (|| {
        client.prompt(&session, "Read the new CV.", "ja-profile")?;
        client.wait(&session)?;
        match client.outcome(&session)?.as_str() {
            "succeeded" => Ok(std::fs::read_to_string(&out).ok()),
            // Why, in plain words: a refused key, a reached limit.
            _ => client.finished(&session).map(|_| None),
        }
    })();
    let _ = client.delete_session(&session);
    let _ = std::fs::remove_file(&out);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/fixtures");

    /// The CV's own lines, without the `[n] ` numbers.
    fn cv_lines() -> Vec<String> {
        std::fs::read_to_string(format!("{FIXTURES}/cv.md"))
            .unwrap()
            .lines()
            .filter_map(|l| l.split_once("] ").map(|(_, t)| t.trim().to_owned()))
            .filter(|l| !l.is_empty())
            .collect()
    }

    /// Letters and digits only, one space between words: the rendered PDF sets "(2018 - 2024)"
    /// without the brackets.
    pub(crate) fn tokens(text: &str) -> String {
        let words: Vec<&str> = text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        format!(" {} ", words.join(" "))
    }

    #[test]
    fn reads_pdf_and_docx() {
        for name in ["cv.pdf", "cv.docx"] {
            let text = extract(&Path::new(FIXTURES).join(name)).unwrap();
            let all = tokens(&text);
            // The rendered PDF sets the summary without its heading.
            for line in cv_lines()
                .iter()
                .filter(|l| !(name == "cv.pdf" && *l == "SUMMARY"))
            {
                assert!(
                    all.contains(&tokens(line)),
                    "{name} is missing {line:?}\n{text}"
                );
            }
        }
        let docx = extract(&Path::new(FIXTURES).join("cv.docx")).unwrap();
        assert!(
            docx.lines()
                .any(|l| l == "Mathematics Teacher, Greenfield College, Lagos (2018 - 2024)"),
            "{docx}"
        );
    }

    /// The reader before Darkline panicked on this font map, as it did on a LaTeX CV's icons.
    #[test]
    fn reads_a_pdf_with_an_unknown_font_map() {
        let mut pdf = String::from("%PDF-1.4\n");
        let mut at = Vec::new();
        for (n, object) in [
            "<</Type/Catalog/Pages 2 0 R>>",
            "<</Type/Pages/Kids[3 0 R]/Count 1>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]/Contents 4 0 R/Resources<</Font<</F 5 0 R>>>>>>",
            "<</Length 29>>stream\nBT /F 12 Tf 9 99 Td (A) Tj ET\nendstream",
            "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/ToUnicode/Unknown>>",
        ]
        .iter()
        .enumerate()
        {
            at.push(pdf.len());
            pdf += &format!("{} 0 obj{object}endobj\n", n + 1);
        }
        let xref = pdf.len();
        pdf += "xref\n0 6\n0000000000 65535 f \n";
        for at in at {
            pdf += &format!("{at:010} 00000 n \n");
        }
        pdf += &format!("trailer<</Size 6/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF");
        let path = std::env::temp_dir().join(format!("jsa-{}.pdf", uuid::Uuid::new_v4().simple()));
        std::fs::write(&path, pdf).unwrap();
        let read = extract(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(read.unwrap().trim(), "A");
    }

    #[test]
    fn docx_paragraphs_are_lines() {
        let xml = r#"<w:document><w:body><w:p><w:pPr/><w:r><w:t>Amara</w:t></w:r><w:r><w:t xml:space="preserve"> Okafor</w:t></w:r></w:p><w:p><w:r><w:t>R&amp;D</w:t><w:tab/><w:t>2024</w:t></w:r></w:p><w:p/></w:body></w:document>"#;
        assert_eq!(document_xml_text(xml), "Amara Okafor\nR&D\t2024\n");
    }

    #[test]
    fn word_check() {
        let raw = "• Built a tracker in Excel\nused by 14 teachers.\n- SQL";
        assert!(same_words(
            "Built a tracker in Excel used by 14 teachers.\nSQL",
            raw
        ));
        assert!(
            !same_words("Built a tracker in Excel used by 40 teachers.", raw),
            "a changed number"
        );
        assert!(
            !same_words("Built a tracker in Excel in Excel", raw),
            "a word used more often"
        );
        assert!(!same_words("built a tracker", raw), "case counts");
    }

    #[test]
    fn rejects_unknown_files() {
        assert!(extract(Path::new("cv.odt")).is_err());
    }

    #[test]
    fn word_check_keeps_most_words() {
        let raw = (1..=50)
            .map(|i| format!("word{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(same_words(&raw, &raw));
        assert!(
            !same_words("word1 word2 word3 word4 word5", &raw),
            "a truncated CV"
        );
        let most: String = raw
            .split(' ')
            .filter(|w| *w != "word50" && *w != "word49")
            .collect::<Vec<_>>()
            .join("\n");
        assert!(same_words(&most, &raw), "a page number or two may go");
    }

    #[test]
    fn word_check_keeps_signs() {
        let raw = "Cut costs by -5% in 2023";
        assert!(same_words("Cut costs by -5% in 2023", raw));
        assert!(!same_words("Cut costs by 5% in 2023", raw), "a sign flip");
        assert!(
            same_words("Built it\nSQL", "- Built it\n• SQL"),
            "bullet marks still go"
        );
    }

    #[test]
    fn word_check_allows_line_breaks() {
        assert!(
            same_words(
                "EXPERIENCE\nData Analyst, Acme",
                "EXPERIENCEData Analyst, Acme"
            ),
            "a split"
        );
        assert!(
            same_words(
                "Led change management for 4 teams",
                "Led change manage-\nment for 4 teams"
            ),
            "a hyphen join"
        );
        assert!(
            same_words("Co-founder of a club", "Co-\nfounder of a club"),
            "a real hyphen kept"
        );
        assert!(
            !same_words("Led 5 teams", "Led 50 teams"),
            "a split that drops a digit"
        );
        assert!(same_words(
            "Data skills: Database design",
            "Data skills: Database design"
        ));
    }

    fn temp_paths() -> Paths {
        let root =
            std::env::temp_dir().join(format!("jsa-import-{}", uuid::Uuid::new_v4().simple()));
        let paths = Paths {
            data: root.join("data"),
            oc_config: root.join("c"),
            oc_home: root.join("h"),
            logins: root.join("deadbolt"),
            logs: root.join("l"),
        };
        paths.ensure().unwrap();
        paths
    }

    #[test]
    fn not_a_cv_saves_nothing() {
        let paths = temp_paths();
        paths.save_cv("Amara Okafor\nTeacher").unwrap();
        std::fs::write(
            paths.app_file("profile.suggested.json"),
            r#"{"error": "This is a shopping list."}"#,
        )
        .unwrap();
        let err = finish_cv(&paths, "eggs milk bread", None).err().unwrap();
        assert!(err.contains("shopping list"), "{err}");
        assert_eq!(paths.load_cv(), "Amara Okafor\nTeacher");
    }

    #[test]
    fn import_fills_only_empty_fields() {
        let paths = temp_paths();
        let mut profile = Profile {
            locations: vec!["Lagos".into()],
            ..Profile::default()
        };
        paths.save_profile(&profile).unwrap();
        std::fs::write(paths.app_file("profile.suggested.json"), r#"{"target_roles": ["Staff Nurse"], "other_titles": ["Registered Nurse", "Ward Nurse"], "locations": ["Abuja"], "seniority": ""}"#).unwrap();
        let done = finish_cv(
            &paths,
            "Amara Okafor\nTeacher",
            Some("Amara Okafor\nTeacher".into()),
        )
        .unwrap();
        assert_eq!(
            done.filled,
            Filled {
                roles: true,
                other_titles: true,
                ..Filled::default()
            }
        );
        assert_eq!(
            paths.load_profile().all_titles(),
            ["Staff Nurse", "Registered Nurse", "Ward Nurse"]
        );
        profile.target_roles = vec!["Staff Nurse".into()];
        assert_eq!(
            (done.profile.target_roles, done.profile.locations),
            (profile.target_roles.clone(), profile.locations.clone())
        );
        assert_eq!(paths.load_cv(), "Amara Okafor\nTeacher");

        // An address fills in its town, not its town and its country as two places.
        profile.locations.clear();
        paths.save_profile(&profile).unwrap();
        std::fs::write(
            paths.app_file("profile.suggested.json"),
            r#"{"locations": ["Lagos, Nigeria"]}"#,
        )
        .unwrap();
        let done = finish_cv(&paths, "Amara Okafor\nTeacher", None).unwrap();
        assert_eq!(done.profile.locations, ["Lagos"]);
    }

    #[test]
    fn text_files_in_other_encodings() {
        let mut le = vec![0xFF, 0xFE];
        le.extend("Zoë – CV".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(decode_text(&le), "Zoë – CV");
        let mut be = vec![0xFE, 0xFF];
        be.extend("Zoë – CV".encode_utf16().flat_map(u16::to_be_bytes));
        assert_eq!(decode_text(&be), "Zoë – CV");
        assert_eq!(decode_text(b"Zo\xEB \x96 \x93CV\x94"), "Zoë – “CV”");
        assert_eq!(decode_text("\u{feff}Zoë".as_bytes()), "Zoë");
        let dir = temp_paths().data;
        std::fs::write(dir.join("cv.txt"), b"Ren\xE9e Dupont").unwrap();
        assert_eq!(extract(&dir.join("cv.txt")).unwrap(), "Renée Dupont");
    }

    #[test]
    fn large_files_are_refused() {
        let path = temp_paths().data.join("huge.txt");
        std::fs::File::create(&path)
            .unwrap()
            .set_len(MAX_FILE + 1)
            .unwrap();
        assert!(extract(&path).unwrap_err().contains("20 MB"));
    }

    #[test]
    fn docx_details() {
        let fallback = r#"<w:p><mc:AlternateContent><mc:Choice><w:t>Box</w:t></mc:Choice><mc:Fallback><w:pict><w:t>Box</w:t></w:pict></mc:Fallback></mc:AlternateContent></w:p>"#;
        assert_eq!(document_xml_text(fallback), "Box\n", "text boxes once");
        assert_eq!(
            document_xml_text(
                "<w:p><w:t>a</w:t><w:br></w:br><w:t>b</w:t><w:tab></w:tab><w:t>c</w:t><w:cr></w:cr></w:p>"
            ),
            "a\nb\tc\n\n"
        );
        assert_eq!(
            document_xml_text(
                "<w:p><w:t\nxml:space=\"preserve\">a b</w:t><w:t\txml:space=\"preserve\"> c</w:t></w:p>"
            ),
            "a b c\n"
        );
        assert_eq!(
            document_xml_text(
                "<w:p><w:t>2018 &#8211; 2024 &#x2013; &amp;lt; &#xZZ; &amp;</w:t></w:p>"
            ),
            "2018 – 2024 – &lt; &#xZZ; &\n"
        );
    }

    #[test]
    fn docx_headers_come_first() {
        use std::io::Write;
        let path = temp_paths().data.join("cv.docx");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, text) in [
            ("word/document.xml", "Experience"),
            ("word/header2.xml", "amara@example.com"),
            ("word/header1.xml", "Amara Okafor"),
            ("word/header3.xml", "Amara Okafor"),
        ] {
            zip.start_file(name, options).unwrap();
            zip.write_all(format!("<w:hdr><w:p><w:t>{text}</w:t></w:p></w:hdr>").as_bytes())
                .unwrap();
        }
        zip.finish().unwrap();
        assert_eq!(
            extract(&path).unwrap(),
            "Amara Okafor\namara@example.com\nExperience\n"
        );
    }

    #[test]
    fn docx_that_unpacks_to_too_much_is_refused() {
        use std::io::Write;
        let path = temp_paths().data.join("cv.docx");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        // Each part alone is under the limit; together they are over it.
        let half = vec![b' '; MAX_DOCX_TEXT as usize / 2 + 1];
        for name in ["word/header1.xml", "word/document.xml"] {
            zip.start_file(name, options).unwrap();
            zip.write_all(&half).unwrap();
        }
        zip.finish().unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() < MAX_FILE);
        assert!(extract(&path).unwrap_err().contains("far more than a CV"));
    }
}

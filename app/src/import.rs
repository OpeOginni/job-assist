//! Adding a CV from a file: pull the text out here, let the assistant tidy its lines, and keep its
//! version only when it changed no words.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use serde_json::json;

use crate::opencode::{AGENT, Client};
use crate::paths::Paths;
use crate::store::{Profile, read_json};

pub const NO_TEXT: &str = "We couldn't read any text in that file. Try a Word file, or paste your CV here.";

/// The text of a PDF, Word (.docx) or plain text file.
pub fn extract(path: &Path) -> Result<String, String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let text = match ext.as_str() {
        "pdf" => pdf_extract::extract_text(path).map_err(|_| NO_TEXT.to_owned())?,
        "docx" => docx_text(path)?,
        "txt" | "md" => std::fs::read_to_string(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?,
        _ => return Err("Choose a PDF, a Word file (.docx) or a text file.".into()),
    };
    if text.split_whitespace().next().is_none() {
        return Err(NO_TEXT.into());
    }
    Ok(text)
}

/// The text of `word/document.xml`: the `w:t` runs, a line break per paragraph.
fn docx_text(path: &Path) -> Result<String, String> {
    let unreadable = |_| "That Word file could not be opened. Save it again as .docx, or paste your CV here.".to_owned();
    let file = std::fs::File::open(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(unreadable)?;
    let mut xml = String::new();
    zip.by_name("word/document.xml").map_err(unreadable)?.read_to_string(&mut xml).map_err(|e| e.to_string())?;
    Ok(document_xml_text(&xml))
}

fn document_xml_text(xml: &str) -> String {
    let mut out = String::new();
    let mut in_text = false;
    let mut rest = xml;
    while let Some(open) = rest.find('<') {
        if in_text {
            out.push_str(&unescape(&rest[..open]));
        }
        let Some(close) = rest[open..].find('>') else { break };
        let tag = &rest[open + 1..open + close];
        let name = tag.trim_start_matches('/').split([' ', '/']).next().unwrap_or_default();
        match name {
            "w:t" => in_text = !tag.starts_with('/') && !tag.ends_with('/'),
            "w:tab" => out.push('\t'),
            "w:br" | "w:cr" => out.push('\n'),
            "w:p" if tag.starts_with('/') => out.push('\n'),
            _ => {}
        }
        rest = &rest[open + close + 1..];
    }
    out
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Words for the check: split on white space, bullet marks stripped, empty ones dropped.
fn words(text: &str) -> HashMap<&str, usize> {
    const BULLETS: &[char] = &['•', '●', '▪', '◦', '·', '‣', '∙', '○', '■', '□', '►', '➢', '✓', '*', '-', '–', '—', '\u{f0b7}', '\u{f0a7}'];
    let mut counts = HashMap::new();
    for word in text.split_whitespace().map(|w| w.trim_matches(BULLETS)).filter(|w| !w.is_empty()) {
        *counts.entry(word).or_insert(0) += 1;
    }
    counts
}

/// Every word of `tidy` occurs in `raw` at least as often: nothing was added or changed.
pub fn same_words(tidy: &str, raw: &str) -> bool {
    let have = words(raw);
    words(tidy).into_iter().all(|(word, n)| have.get(word).is_some_and(|&m| m >= n))
}

/// What a CV import produced: the CV text to show, and the profile with empty fields filled.
pub struct Imported {
    pub cv: String,
    pub profile: Profile,
}

/// Saves the raw text, has the assistant tidy it (`ja-profile`), keeps the tidy version only when
/// it passes [`same_words`], saves the CV and fills the profile fields that are still empty.
/// The conversation is deleted at the end: it belongs to no job.
pub fn import_cv(client: Option<&Client>, model: Option<&str>, paths: &Paths, raw: &str) -> Result<Imported, String> {
    std::fs::write(paths.data.join("cv.raw.txt"), raw).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(paths.data.join("profile.suggested.json"));
    let tidy = match (client, model) {
        (Some(client), Some(model)) => tidy(client, model, paths).unwrap_or_else(|e| {
            eprintln!("The CV could not be tidied: {e}");
            None
        }),
        _ => None,
    };
    let tidied = tidy.as_deref().is_some_and(|t| t.split_whitespace().next().is_some() && same_words(t, raw));
    let cv = if tidied { tidy.unwrap_or_default() } else { raw.to_owned() };
    let cv = cv.trim().to_owned();
    paths.save_cv(&cv)?;

    let mut profile = paths.load_profile();
    if let Ok(suggested) = read_json::<Profile>(&paths.data.join("profile.suggested.json")) {
        if profile.target_roles.is_empty() {
            profile.target_roles = suggested.target_roles;
        }
        if profile.locations.is_empty() {
            profile.locations = suggested.locations;
        }
        if profile.seniority.trim().is_empty() {
            profile.seniority = suggested.seniority;
        }
        paths.save_profile(&profile)?;
    }
    if !tidied {
        eprintln!("The CV is kept as the file gave it: the tidied version changed words or was missing.");
    }
    Ok(Imported { cv, profile })
}

/// Runs `ja-profile` and returns the `cv.txt` it wrote.
fn tidy(client: &Client, model: &str, paths: &Paths) -> Result<Option<String>, String> {
    let _ = std::fs::remove_file(paths.data.join("cv.txt"));
    let session = client.create_session_as(AGENT, "Read a new CV", model, json!({ "kind": "import" }))?;
    let result = (|| {
        client.prompt(&session, "Read the new CV.", "ja-profile")?;
        client.wait(&session)?;
        if client.outcome(&session)? != "succeeded" {
            return Ok(None);
        }
        Ok(std::fs::read_to_string(paths.data.join("cv.txt")).ok())
    })();
    let _ = client.delete_session(&session);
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
        let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        format!(" {} ", words.join(" "))
    }

    #[test]
    fn reads_pdf_and_docx() {
        for name in ["cv.pdf", "cv.docx"] {
            let text = extract(&Path::new(FIXTURES).join(name)).unwrap();
            let all = tokens(&text);
            // The rendered PDF sets the summary without its heading.
            for line in cv_lines().iter().filter(|l| !(name == "cv.pdf" && *l == "SUMMARY")) {
                assert!(all.contains(&tokens(line)), "{name} is missing {line:?}\n{text}");
            }
        }
        let docx = extract(&Path::new(FIXTURES).join("cv.docx")).unwrap();
        assert!(docx.lines().any(|l| l == "Mathematics Teacher, Greenfield College, Lagos (2018 - 2024)"), "{docx}");
    }

    #[test]
    fn docx_paragraphs_are_lines() {
        let xml = r#"<w:document><w:body><w:p><w:pPr/><w:r><w:t>Amara</w:t></w:r><w:r><w:t xml:space="preserve"> Okafor</w:t></w:r></w:p><w:p><w:r><w:t>R&amp;D</w:t><w:tab/><w:t>2024</w:t></w:r></w:p><w:p/></w:body></w:document>"#;
        assert_eq!(document_xml_text(xml), "Amara Okafor\nR&D\t2024\n");
    }

    #[test]
    fn word_check() {
        let raw = "• Built a tracker in Excel\nused by 14 teachers.\n- SQL";
        assert!(same_words("Built a tracker in Excel used by 14 teachers.\nSQL", raw));
        assert!(!same_words("Built a tracker in Excel used by 40 teachers.", raw), "a changed number");
        assert!(!same_words("Built a tracker in Excel in Excel", raw), "a word used more often");
        assert!(!same_words("built a tracker", raw), "case counts");
    }

    #[test]
    fn rejects_unknown_files() {
        assert!(extract(Path::new("cv.odt")).is_err());
    }
}

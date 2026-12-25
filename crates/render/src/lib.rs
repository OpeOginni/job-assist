//! Turns a `CvDoc` or `LetterDoc` into a PDF and page images, using the Typst compiler as a
//! library. Templates and the Source Sans 3 fonts are compiled into the binary; no files or
//! packages are read. The system's installed fonts are a fallback, used only for characters
//! Source Sans 3 lacks (Arabic, Hebrew, Devanagari, CJK).

mod pdf;

pub use pdf::pdf_pages;

use std::path::PathBuf;
use std::sync::{LazyLock, OnceLock};

use jsa_doc::{CvDoc, LetterDoc, needs_joiners};
use serde_json::{Value as Json, json};
use typst::diag::{FileError, FileResult, SourceDiagnostic};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::layout::{Frame, FrameItem};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook, FontInfo};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_layout::PagedDocument;

pub enum Paper {
    A4,
    Letter,
}

/// One rendered page, 2 pixels per point. `rgba` is row-major RGBA8 with premultiplied
/// alpha; pages have a white background, so every pixel is opaque in practice.
pub struct Page {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The PDF and an image of each of its pages, from the same compile.
pub struct Rendered {
    pub pdf: Vec<u8>,
    pub pages: Vec<Page>,
    /// Typst's warnings, such as a character no installed font has, which prints as a box.
    pub warnings: Vec<String>,
}

pub fn render_cv(doc: &CvDoc, paper: Paper) -> Result<Rendered, String> {
    let data = serde_json::to_value(doc).map_err(|e| e.to_string())?;
    compile(include_str!("../templates/cv.typ"), data, &doc.lang, paper)
}

/// `sender` supplies the name and contact lines for the letterhead; `date` is already formatted.
pub fn render_letter(
    doc: &LetterDoc,
    sender: &CvDoc,
    date: &str,
    paper: Paper,
) -> Result<Rendered, String> {
    let paragraphs: Vec<String> = doc
        .paragraphs
        .iter()
        .map(|p| {
            p.iter()
                .map(|s| s.text.trim())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    let data = json!({
        "name": sender.name.text,
        "contact": sender.contact.iter().map(|c| &c.text).collect::<Vec<_>>(),
        "date": date,
        "greeting": doc.greeting,
        "paragraphs": paragraphs,
        "closing": doc.closing,
        "signature": doc.signature,
    });
    compile(
        include_str!("../templates/letter.typ"),
        data,
        &sender.lang,
        paper,
    )
}

/// Characters that applicant-tracking systems misread: smart quotes, long dashes, ellipsis,
/// non-breaking and zero-width spaces, arrows, emoji. Applied to all text before rendering.
/// `lang` is the text's language code: only English turns arrows into "to" and "from". The
/// zero-width joiner and non-joiner stay next to letters of scripts that need them (Persian,
/// Urdu, Hindi).
///
/// The map follows `normalizeTextForATS` in career-ops `generate-pdf.mjs`
/// (https://github.com/santifer/career-ops, MIT licence).
pub fn normalize_ats(text: &str, lang: &str) -> String {
    let english = lang_code(lang) == "en";
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    // After an arrow, middle dot or bullet, the whitespace that follows it is dropped.
    let mut skip_space = false;
    while let Some(c) = chars.next() {
        if skip_space && c.is_whitespace() {
            continue;
        }
        skip_space = false;
        // Emoji and their variation selectors: the bundled font has none, so they would print as
        // empty boxes. "🚀 Shipped" becomes "Shipped".
        if matches!(c, '\u{1F000}'..='\u{1FAFF}' | '\u{2600}'..='\u{27BF}' | '\u{2B00}'..='\u{2BFF}' | '\u{FE00}'..='\u{FE0F}' | '\u{20E3}' | '\u{E0000}'..='\u{E007F}')
        {
            skip_space = out.is_empty() || out.ends_with(char::is_whitespace);
            continue;
        }
        // Characters that swallow the whitespace around them.
        let joined = match c {
            '\u{2192}' if english => Some(" to "),
            '\u{2190}' if english => Some(" from "),
            '\u{2191}' | '\u{2193}' => Some(" "),
            // A Catalan l·l is a letter pair inside a word, not a separator.
            '\u{00B7}'
                if out.ends_with(['l', 'L'])
                    && chars.peek().is_some_and(|n| matches!(n, 'l' | 'L')) =>
            {
                None
            }
            '\u{00B7}' | '\u{2022}' => Some(" | "),
            _ => None,
        };
        if let Some(r) = joined {
            out.truncate(out.trim_end().len());
            out.push_str(r);
            skip_space = true;
            continue;
        }
        match c {
            '\u{2014}' | '\u{2013}' => out.push('-'),
            '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' => out.push('"'),
            '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' => out.push('\''),
            '\u{2026}' => out.push_str("..."),
            '\u{200C}' | '\u{200D}'
                if out.chars().next_back().is_some_and(needs_joiners)
                    || chars.peek().is_some_and(|n| needs_joiners(*n)) =>
            {
                out.push(c)
            }
            '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}' => {}
            '\u{00A0}' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn normalize_json(value: &mut Json, lang: &str) {
    match value {
        Json::String(s) => *s = normalize_ats(s, lang),
        Json::Array(items) => items.iter_mut().for_each(|v| normalize_json(v, lang)),
        Json::Object(map) => map.values_mut().for_each(|v| normalize_json(v, lang)),
        _ => {}
    }
}

/// Source Sans 3 first, then the system's fonts, each read from disk when first used.
struct Fonts {
    book: LazyHash<FontBook>,
    bundled: Vec<Font>,
    system: Vec<(PathBuf, u32, OnceLock<Option<Font>>)>,
}

static FONTS: LazyLock<Fonts> = LazyLock::new(|| {
    let files: [&'static [u8]; 3] = [
        include_bytes!("../fonts/SourceSans3-Regular.otf"),
        include_bytes!("../fonts/SourceSans3-Bold.otf"),
        include_bytes!("../fonts/SourceSans3-It.otf"),
    ];
    let bundled: Vec<Font> = files
        .into_iter()
        .flat_map(|f| Font::iter(Bytes::new(f)))
        .collect();
    let mut book = FontBook::from_fonts(bundled.iter());
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let mut system = Vec::new();
    for face in db.faces() {
        let path = match &face.source {
            fontdb::Source::File(p) | fontdb::Source::SharedFile(p, _) => p.clone(),
            fontdb::Source::Binary(_) => continue,
        };
        // An installed copy of Source Sans 3 must not stand in for the bundled one, and macOS's
        // LastResort draws a box for every character, which hides a missing one.
        if face
            .families
            .iter()
            .any(|(f, _)| f == "Source Sans 3" || f.contains("LastResort"))
        {
            continue;
        }
        if let Some(info) = db.with_face_data(face.id, FontInfo::new).flatten() {
            book.push(info);
            system.push((path, face.index, OnceLock::new()));
        }
    }
    Fonts {
        book: LazyHash::new(book),
        bundled,
        system,
    }
});
static LIBRARY: LazyLock<LazyHash<Library>> = LazyLock::new(|| LazyHash::new(Library::default()));
/// The document's data, read by the template as `json("/data.json")`.
static DATA: LazyLock<FileId> = LazyLock::new(|| {
    RootedPath::new(VirtualRoot::Project, VirtualPath::new("data.json").unwrap()).intern()
});

/// A Typst world holding one template and its data and nothing else: no files, packages or clock.
struct DocWorld {
    main: Source,
    data: Bytes,
}

impl World for DocWorld {
    fn library(&self) -> &LazyHash<Library> {
        &LIBRARY
    }
    fn book(&self) -> &LazyHash<FontBook> {
        &FONTS.book
    }
    fn main(&self) -> FileId {
        self.main.id()
    }
    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            Ok(self.main.clone())
        } else {
            Err(FileError::AccessDenied)
        }
    }
    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == *DATA {
            Ok(self.data.clone())
        } else {
            Err(FileError::AccessDenied)
        }
    }
    fn font(&self, index: usize) -> Option<Font> {
        let fonts = &*FONTS;
        if let Some(font) = fonts.bundled.get(index) {
            return Some(font.clone());
        }
        let (path, face, slot) = fonts.system.get(index - fonts.bundled.len())?;
        slot.get_or_init(|| Font::new(Bytes::new(std::fs::read(path).ok()?), *face))
            .clone()
    }
    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        None
    }
}

/// A language code Typst accepts ("fr" from "fr-CA"), or "en".
fn lang_code(lang: &str) -> String {
    let code = lang
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if (2..=3).contains(&code.len()) && code.chars().all(|c| c.is_ascii_lowercase()) {
        code
    } else {
        "en".into()
    }
}

fn compile(template: &str, data: Json, lang: &str, paper: Paper) -> Result<Rendered, String> {
    let (document, warnings) = typeset(template, data, lang, paper)?;
    let pdf = typst_pdf::pdf(&document, &typst_pdf::PdfOptions::default()).map_err(errors)?;
    let options = typst_render::RenderOptions {
        pixel_per_pt: 2.0.into(),
        render_bleed: false,
    };
    let pages = document
        .pages()
        .iter()
        .map(|page| {
            let pixmap = typst_render::render(page, &options);
            Page {
                width: pixmap.width(),
                height: pixmap.height(),
                rgba: pixmap.take(),
            }
        })
        .collect();
    Ok(Rendered {
        pdf,
        pages,
        warnings,
    })
}

/// The laid-out pages, with Typst's warnings and the characters no font has.
fn typeset(
    template: &str,
    mut data: Json,
    lang: &str,
    paper: Paper,
) -> Result<(PagedDocument, Vec<String>), String> {
    let lang = lang_code(lang);
    normalize_json(&mut data, &lang);
    data["paper"] = match paper {
        Paper::A4 => "a4",
        Paper::Letter => "us-letter",
    }
    .into();
    data["lang"] = lang.into();
    let world = DocWorld {
        main: Source::detached(template),
        data: Bytes::new(data.to_string().into_bytes()),
    };
    let compiled = typst::compile::<PagedDocument>(&world);
    let mut warnings: Vec<String> = compiled
        .warnings
        .iter()
        .map(|d| d.message.to_string())
        .collect();
    let document = compiled.output.map_err(errors)?;
    for page in document.pages() {
        missing_glyphs(&page.frame, &mut warnings);
    }
    Ok((document, warnings))
}

/// Characters no font has, which print as empty boxes. Typst lays them out without a warning.
fn missing_glyphs(frame: &Frame, out: &mut Vec<String>) {
    for (_, item) in frame.items() {
        match item {
            FrameItem::Group(group) => missing_glyphs(&group.frame, out),
            FrameItem::Text(text) => {
                for glyph in text.glyphs.iter().filter(|g| g.id == 0) {
                    let warning = format!(
                        "no font has \"{}\", so it prints as an empty box",
                        &text.text[glyph.range()]
                    );
                    if !out.contains(&warning) {
                        out.push(warning);
                    }
                }
            }
            _ => {}
        }
    }
}

fn errors(diags: impl IntoIterator<Item = SourceDiagnostic>) -> String {
    diags
        .into_iter()
        .map(|d| d.message.to_string())
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests;

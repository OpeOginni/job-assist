//! Turns a `CvDoc` or `LetterDoc` into a PDF and page images, using the Typst compiler as a
//! library. Templates and fonts are compiled into the binary; no system fonts, files or
//! packages are read, so output is the same on every machine.

use std::sync::LazyLock;

use jsa_doc::{CvDoc, LetterDoc};
use serde_json::{Value as Json, json};
use typst::diag::{FileError, FileResult, SourceDiagnostic};
use typst::foundations::{Bytes, Datetime, Dict, Duration, IntoValue};
use typst::syntax::{FileId, Source};
use typst::text::{Font, FontBook};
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
}

pub fn render_cv(doc: &CvDoc, paper: Paper) -> Result<Rendered, String> {
    let data = serde_json::to_value(doc).map_err(|e| e.to_string())?;
    compile(include_str!("../templates/cv.typ"), data, paper)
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
    compile(include_str!("../templates/letter.typ"), data, paper)
}

/// Characters that applicant-tracking systems misread: smart quotes, long dashes, ellipsis,
/// non-breaking and zero-width spaces, arrows, emoji. Applied to all text before rendering.
///
/// The map follows `normalizeTextForATS` in career-ops `generate-pdf.mjs`
/// (https://github.com/santifer/career-ops, MIT licence).
pub fn normalize_ats(text: &str) -> String {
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
            '\u{2192}' => Some(" to "),
            '\u{2190}' => Some(" from "),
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
            '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}' => {}
            '\u{00A0}' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn normalize_json(value: &mut Json) {
    match value {
        Json::String(s) => *s = normalize_ats(s),
        Json::Array(items) => items.iter_mut().for_each(normalize_json),
        Json::Object(map) => map.values_mut().for_each(normalize_json),
        _ => {}
    }
}

static FONTS: LazyLock<Vec<Font>> = LazyLock::new(|| {
    let files: [&'static [u8]; 3] = [
        include_bytes!("../fonts/SourceSans3-Regular.otf"),
        include_bytes!("../fonts/SourceSans3-Bold.otf"),
        include_bytes!("../fonts/SourceSans3-It.otf"),
    ];
    files
        .into_iter()
        .flat_map(|f| Font::iter(Bytes::new(f)))
        .collect()
});
static BOOK: LazyLock<LazyHash<FontBook>> =
    LazyLock::new(|| LazyHash::new(FontBook::from_fonts(FONTS.iter())));

/// A Typst world holding one template and nothing else: no files, packages or clock.
struct DocWorld {
    library: LazyHash<Library>,
    main: Source,
}

impl World for DocWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }
    fn book(&self) -> &LazyHash<FontBook> {
        &BOOK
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
    fn file(&self, _id: FileId) -> FileResult<Bytes> {
        Err(FileError::AccessDenied)
    }
    fn font(&self, index: usize) -> Option<Font> {
        FONTS.get(index).cloned()
    }
    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        None
    }
}

fn compile(template: &str, mut data: Json, paper: Paper) -> Result<Rendered, String> {
    normalize_json(&mut data);
    let paper = match paper {
        Paper::A4 => "a4",
        Paper::Letter => "us-letter",
    };
    let mut inputs = Dict::new();
    inputs.insert("data".into(), data.to_string().into_value());
    inputs.insert("paper".into(), paper.into_value());
    let world = DocWorld {
        library: LazyHash::new(Library::builder().with_inputs(inputs).build()),
        main: Source::detached(template),
    };
    let document: PagedDocument = typst::compile(&world).output.map_err(errors)?;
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
    Ok(Rendered { pdf, pages })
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

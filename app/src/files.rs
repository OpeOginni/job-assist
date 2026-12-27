//! The person's documents besides the CV, in `Documents/` in their data folder: what they added
//! (certificates, references, spreadsheets, web pages, pictures) and what the assistant made for
//! them in the chat.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rune::{FileDialogOptions, Pixels, Tx};

use crate::import;
use crate::paths::Paths;
use crate::state::{self, State};

pub const DIR: &str = "Documents";
/// The text of a PDF or Word document, for the assistant, as `<name>.txt` in here.
const TEXT_DIR: &str = "Document text";
/// The kinds the assistant can read, and the only ones the app lists and opens: nothing a click
/// would run as a program.
const KINDS: &[&str] = &[
    "pdf", "docx", "txt", "md", "csv", "tsv", "html", "htm", "json", "png", "jpg", "jpeg", "webp",
];
const MAX_FILE: u64 = 20 * 1024 * 1024;

fn kind(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_lowercase();
    KINDS.contains(&ext.as_str()).then_some(ext)
}

fn text_path(paths: &Paths, name: &str) -> PathBuf {
    paths.app_file(TEXT_DIR).join(format!("{name}.txt"))
}

/// What is in `Documents/` now: each name with when it last changed and its size.
pub type Snapshot = HashMap<String, (SystemTime, u64)>;

pub fn snapshot(paths: &Paths) -> Snapshot {
    std::fs::read_dir(paths.data.join(DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let meta = entry.metadata().ok()?;
            kind(Path::new(&name))?;
            (meta.is_file() && !name.starts_with('.')).then_some(())?;
            Some((name, (meta.modified().ok()?, meta.len())))
        })
        .collect()
}

fn newest_first(files: Snapshot) -> Vec<String> {
    let mut files: Vec<_> = files.into_iter().collect();
    files.sort_by(|(a, (at, _)), (b, (bt, _))| bt.cmp(at).then_with(|| a.cmp(b)));
    files.into_iter().map(|(name, _)| name).collect()
}

/// The names in `Documents/`, newest first.
pub fn list(paths: &Paths) -> Vec<String> {
    newest_first(snapshot(paths))
}

/// The documents made or changed since `before`.
pub fn changed(paths: &Paths, before: &Snapshot) -> Vec<String> {
    let mut now = snapshot(paths);
    now.retain(|name, seen| before.get(name) != Some(seen));
    newest_first(now)
}

/// Copies a file into `Documents/`, with its text beside the app's files when it is a PDF or Word
/// document. Returns its name there. A name already taken gets a number; nothing is overwritten.
pub fn add(paths: &Paths, path: &Path) -> Result<String, String> {
    let given = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let Some(ext) = kind(path) else {
        return Err(format!(
            "{given} is a kind of file the assistant can't read. Use PDF, Word (.docx), text, CSV, HTML or a picture. Save a spreadsheet as CSV first."
        ));
    };
    let failed = |e: std::io::Error| format!("{given} could not be added: {e}");
    if std::fs::metadata(path).map_err(failed)?.len() > MAX_FILE {
        return Err(format!("{given} is larger than 20 MB. Try a smaller copy."));
    }
    let text = match ext.as_str() {
        "pdf" | "docx" => Some(import::extract(path).map_err(|_| {
            format!("We couldn't read any text in {given}. If it is a scan, add a picture of it (PNG or JPG) instead.")
        })?),
        _ => None,
    };
    let dir = paths.data.join(DIR);
    std::fs::create_dir_all(&dir).map_err(failed)?;
    let name = free_name(&dir, &given);
    if let Some(text) = text {
        let to = text_path(paths, &name);
        std::fs::create_dir_all(to.parent().unwrap_or(&dir)).map_err(failed)?;
        std::fs::write(to, text).map_err(failed)?;
    }
    std::fs::copy(path, dir.join(&name)).map_err(failed)?;
    Ok(name)
}

/// `name` in `dir`, or "name 2", "name 3"... when it is taken: nothing is ever overwritten.
fn free_name(dir: &Path, given: &str) -> String {
    let path = Path::new(given);
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    std::iter::once(given.to_owned())
        .chain((2..).map(|n| format!("{stem} {n}{ext}")))
        .find(|name| !dir.join(name).exists())
        .unwrap_or_else(|| given.to_owned())
}

/// Where the assistant reads a document, from the data folder.
pub fn readable(paths: &Paths, name: &str) -> String {
    match text_path(paths, name).is_file() {
        true => format!("{}/{TEXT_DIR}/{name}.txt", crate::paths::APP_FILES),
        false => format!("{DIR}/{name}"),
    }
}

/// "Add a document": the person picks files. With `attach` they also go with the next message.
pub fn pick(tx: &mut Tx, attach: bool) {
    let options = FileDialogOptions {
        title: "Add documents".into(),
        ..Default::default()
    }
    .filter("Documents and pictures", KINDS);
    tx.open_files(options, move |s: &mut State, picked, _| match picked {
        Ok(Some(files)) => add_all(s, files, attach),
        Ok(None) => {}
        Err(e) => s.files_note = Some(format!("The file could not be opened: {e}")),
    });
}

/// Adds files the person picked or dropped. With `attach` they also go with the next message.
/// Files that come while others are being read wait their turn.
pub fn add_all(s: &mut State, files: Vec<PathBuf>, attach: bool) {
    if files.is_empty() {
        return;
    }
    if s.adding_files {
        s.files_next.extend(files.into_iter().map(|f| (f, attach)));
        return;
    }
    s.files_note = None;
    s.adding_files = true;
    if attach {
        s.files_reading = files
            .iter()
            .filter_map(|f| Some(f.file_name()?.to_string_lossy().into_owned()))
            .collect();
    }
    let paths = s.paths.clone();
    // Reading a long PDF takes a moment.
    let work = move || files.iter().map(|f| add(&paths, f)).collect::<Vec<_>>();
    let done = move |s: &mut State, added: Vec<Result<String, String>>| {
        s.adding_files = false;
        s.files_reading.clear();
        let mut problems = Vec::new();
        for file in added {
            match file {
                Ok(name) if attach => s.chat_files.push(name),
                Ok(_) => {}
                Err(e) => problems.push(e),
            }
        }
        let next = std::mem::take(&mut s.files_next);
        if let Some(attach) = next.first().map(|(_, attach)| *attach) {
            let (now, later): (Vec<_>, Vec<_>) = next.into_iter().partition(|(_, a)| *a == attach);
            add_all(s, now.into_iter().map(|(f, _)| f).collect(), attach);
            s.files_next.extend(later);
        }
        if !problems.is_empty() {
            s.files_note = Some(problems.join(" "));
        }
        s.documents = list(&s.paths);
    };
    match s.handle.clone() {
        None => done(s, work()),
        Some(handle) => drop(std::thread::spawn(move || {
            let added = work();
            handle.update(move |s, _| done(s, added));
        })),
    }
}

/// Files picked or dropped for the next message that are still being read, or waiting to be.
pub fn attaching(s: &State) -> Vec<String> {
    let waiting = s.files_next.iter().filter(|(_, attach)| *attach);
    s.files_reading
        .iter()
        .cloned()
        .chain(waiting.filter_map(|(f, _)| Some(f.file_name()?.to_string_lossy().into_owned())))
        .collect()
}

/// Opens a document in the program the computer uses for it.
pub fn open(s: &mut State, name: &str) {
    if list(&s.paths).iter().any(|n| n == name) {
        state::reveal(s, &s.paths.data.join(DIR).join(name));
    } else {
        s.error = Some(format!("{name} is no longer in your documents."));
    }
}

/// What a document is and how big, for the person: "PDF · 84 KB", or just "PDF" when its size
/// can't be read.
pub fn about(paths: &Paths, name: &str) -> String {
    let (_, kind, _, _) = crate::ui::look::file_kind(name);
    match std::fs::metadata(paths.data.join(DIR).join(name)) {
        Ok(m) => format!("{kind} · {}", size(m.len())),
        Err(_) => kind.to_owned(),
    }
}

/// "84 KB", "1.2 MB".
fn size(bytes: u64) -> String {
    match bytes {
        b if b < 1024 => format!("{b} bytes"),
        b if b < 1024 * 1024 => format!("{} KB", b.div_ceil(1024)),
        b => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
    }
}

/// A document open in the chat's quick preview.
pub struct Preview {
    pub name: String,
    pub body: PreviewBody,
}

pub enum PreviewBody {
    Loading,
    Text(String),
    Markdown(String),
    /// A CSV or TSV file: its first rows, each a list of cells.
    Table(Vec<Vec<String>>),
    Image(Pixels, u32, u32),
    /// A PDF's first pages, each with its size, and how many it has in all.
    Pages(Vec<(Pixels, u32, u32)>, usize),
    Failed(String),
}

/// The most text a preview shows, and the most rows of a table.
const PREVIEW_CHARS: usize = 60_000;
const PREVIEW_ROWS: usize = 200;
/// The most pages of a PDF a preview shows: each is a picture held in memory.
const PREVIEW_PAGES: usize = 10;

/// Opens the quick preview of a document. PDF and Word text, and pictures, are read off the UI
/// thread.
pub fn preview(s: &mut State, name: &str) {
    if !list(&s.paths).iter().any(|n| n == name) {
        s.error = Some(format!("{name} is no longer in your documents."));
        return;
    }
    s.doc_preview = Some(Preview {
        name: name.to_owned(),
        body: PreviewBody::Loading,
    });
    let Some(handle) = s.handle.clone() else {
        return;
    };
    let path = s.paths.data.join(DIR).join(name);
    let name = name.to_owned();
    std::thread::spawn(move || {
        let body = load_preview(&path);
        handle.update(move |s, _| {
            if let Some(p) = s.doc_preview.as_mut().filter(|p| p.name == name) {
                p.body = body;
            }
        });
    });
}

fn load_preview(path: &Path) -> PreviewBody {
    let ext = kind(path).unwrap_or_default();
    let cut = |mut text: String| {
        if text.chars().count() > PREVIEW_CHARS {
            text = text.chars().take(PREVIEW_CHARS).collect();
            text.push_str("\n\n… Open the file to see the rest.");
        }
        text
    };
    let read = || std::fs::read_to_string(path).map_err(|e| e.to_string());
    let body = match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" => {
            image::open(path).map_err(|e| e.to_string()).map(|img| {
                // Big photos are shrunk: the preview is at most a window wide.
                let img = if img.width().max(img.height()) > 2400 {
                    img.thumbnail(2400, 2400)
                } else {
                    img
                };
                let rgba = img.into_rgba8();
                let (w, h) = rgba.dimensions();
                PreviewBody::Image(Pixels::from_rgba(w, h, rgba.into_raw()), w, h)
            })
        }
        "csv" | "tsv" => {
            read().map(|t| PreviewBody::Table(table(&t, if ext == "tsv" { '\t' } else { ',' })))
        }
        "md" => read().map(|t| PreviewBody::Markdown(cut(t))),
        "html" | "htm" => read().map(|t| PreviewBody::Text(cut(jsa_feeds::html_to_text(&t)))),
        "pdf" => std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| jsa_render::pdf_pages(bytes, PREVIEW_PAGES))
            .map(|(pages, all)| {
                let pages = pages.into_iter().map(|p| {
                    let (w, h) = (p.width, p.height);
                    (Pixels::from_rgba(w, h, p.rgba), w, h)
                });
                PreviewBody::Pages(pages.collect(), all)
            })
            // One that cannot be drawn may still have its words.
            .or_else(|_| import::extract(path).map(|t| PreviewBody::Text(cut(t))))
            .map_err(|_| "The PDF can't be shown.".to_owned()),
        "docx" => import::extract(path)
            .map(|t| PreviewBody::Text(cut(t)))
            .map_err(|_| "No text could be read from this file.".to_owned()),
        _ => read().map(|t| PreviewBody::Text(cut(t))),
    };
    body.unwrap_or_else(|e| {
        eprintln!("Preview of {} failed: {e}", path.display());
        PreviewBody::Failed("This file can't be previewed here. Open it to see it.".into())
    })
}

/// The first rows of a CSV or TSV file. Quoted cells may hold the separator, quotes ("") and
/// line breaks.
fn table(text: &str, sep: char) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell) = (Vec::new(), Vec::new(), String::new());
    let (mut quoted, mut chars) = (false, text.chars().peekable());
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => row.push(std::mem::take(&mut cell)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
                if rows.len() == PREVIEW_ROWS {
                    return rows;
                }
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// Puts a copy of a document in the Downloads folder, under a free name. The app keeps its own
/// copy, so the chat's card and the assistant can still use it.
pub fn save_to_downloads(s: &mut State, name: &str) {
    let from = s.paths.data.join(DIR).join(name);
    let Some(dir) = dirs::download_dir().or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
    else {
        s.error = Some("Your Downloads folder could not be found.".into());
        return;
    };
    let to = dir.join(free_name(&dir, name));
    match std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(&from, &to)) {
        Ok(_) => {
            s.downloaded.insert(name.to_owned(), to);
        }
        Err(e) => s.error = Some(format!("{name} could not be saved to Downloads: {e}")),
    }
}

pub fn remove(s: &mut State, name: &str) {
    if !list(&s.paths).iter().any(|n| n == name) {
        return;
    }
    if let Err(e) = std::fs::remove_file(s.paths.data.join(DIR).join(name)) {
        s.error = Some(format!("{name} could not be deleted: {e}"));
    } else {
        let _ = std::fs::remove_file(text_path(&s.paths, name));
        s.chat_files.retain(|n| n != name);
        for (_, files) in s.chat_drafts.values_mut() {
            files.retain(|n| n != name);
        }
    }
    s.documents = list(&s.paths);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file dropped on the chat while a Profile upload is read waits its turn: Send waits too.
    #[test]
    fn a_waiting_attachment_holds_the_message() {
        let root =
            std::env::temp_dir().join(format!("jsa-files-{}", uuid::Uuid::new_v4().simple()));
        let mut s = State::open(Paths::under(root.join("data"), root), None);
        s.adding_files = true;
        add_all(&mut s, vec!["/x/reference.pdf".into()], false);
        assert!(attaching(&s).is_empty(), "not for the message");
        add_all(&mut s, vec!["/x/certificate.pdf".into()], true);
        assert_eq!(attaching(&s), ["certificate.pdf"]);
        crate::chat::send(&mut s, "Check this".into());
        assert!(s.chat_messages.is_empty());
    }

    #[test]
    fn spreadsheets_preview_as_rows_with_quoted_cells() {
        let rows = table(
            "Company,Note\r\n\"Acme, Inc\",\"Says \"\"hi\"\"\nthen bye\"\nKuda,",
            ',',
        );
        assert_eq!(
            rows,
            vec![
                vec!["Company", "Note"],
                vec!["Acme, Inc", "Says \"hi\"\nthen bye"],
                vec!["Kuda", ""],
            ]
        );
        assert_eq!(table("a\tb\n", '\t'), vec![vec!["a", "b"]]);
    }

    #[test]
    fn previews_read_each_kind() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures");
        assert!(
            matches!(load_preview(&fixtures.join("cv.pdf")), PreviewBody::Pages(p, all) if p.len() == all && all > 0)
        );
        let root =
            std::env::temp_dir().join(format!("jsa-preview-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("page.html"),
            "<style>p{}</style><h1>Hello</h1><p>there</p>",
        )
        .unwrap();
        assert!(
            matches!(load_preview(&root.join("page.html")), PreviewBody::Text(t) if t.contains("Hello") && !t.contains("p{}"))
        );
        std::fs::write(root.join("notes.md"), "# Notes").unwrap();
        assert!(matches!(
            load_preview(&root.join("notes.md")),
            PreviewBody::Markdown(_)
        ));
        std::fs::write(root.join("broken.png"), "not a picture").unwrap();
        assert!(matches!(
            load_preview(&root.join("broken.png")),
            PreviewBody::Failed(_)
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn documents_are_kept_apart_and_readable() {
        let root =
            std::env::temp_dir().join(format!("jsa-files-{}", uuid::Uuid::new_v4().simple()));
        let paths = Paths::under(root.join("data"), root.clone());
        paths.ensure().unwrap();
        let csv = root.join("jobs.csv");
        std::fs::write(&csv, "title,company\n").unwrap();
        assert_eq!(add(&paths, &csv).unwrap(), "jobs.csv");
        let before = snapshot(&paths);
        assert_eq!(
            add(&paths, &csv).unwrap(),
            "jobs 2.csv",
            "never overwritten"
        );
        assert_eq!(changed(&paths, &before), ["jobs 2.csv"]);
        assert_eq!(readable(&paths, "jobs.csv"), "Documents/jobs.csv");

        let pdf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/cv.pdf");
        let name = add(&paths, &pdf).unwrap();
        let text = std::fs::read_to_string(paths.data.join(readable(&paths, &name))).unwrap();
        assert!(text.split_whitespace().count() > 20, "{text}");

        let program = root.join("run.bat");
        std::fs::write(&program, "echo").unwrap();
        assert!(add(&paths, &program).is_err());
        std::fs::copy(&program, paths.data.join(DIR).join("run.bat")).unwrap();
        assert!(
            !list(&paths).contains(&"run.bat".to_owned()),
            "never offered to open"
        );
        let _ = std::fs::remove_dir_all(root);
    }
}

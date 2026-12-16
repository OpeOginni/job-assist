//! The person's documents besides the CV, in `Documents/` in their data folder: what they added
//! (certificates, references, spreadsheets, web pages, pictures) and what the assistant made for
//! them in the chat.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rune::{FileDialogOptions, Tx};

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
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = std::iter::once(given.clone())
        .chain((2..).map(|n| format!("{stem} {n}.{ext}")))
        .find(|name| !dir.join(name).exists())
        .unwrap_or_else(|| given.clone());
    if let Some(text) = text {
        let to = text_path(paths, &name);
        std::fs::create_dir_all(to.parent().unwrap_or(&dir)).map_err(failed)?;
        std::fs::write(to, text).map_err(failed)?;
    }
    std::fs::copy(path, dir.join(&name)).map_err(failed)?;
    Ok(name)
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

fn add_all(s: &mut State, files: Vec<PathBuf>, attach: bool) {
    if s.adding_files || files.is_empty() {
        return;
    }
    s.files_note = None;
    s.adding_files = true;
    let paths = s.paths.clone();
    // Reading a long PDF takes a moment.
    let work = move || files.iter().map(|f| add(&paths, f)).collect::<Vec<_>>();
    let done = move |s: &mut State, added: Vec<Result<String, String>>| {
        s.adding_files = false;
        for file in added {
            match file {
                Ok(name) if attach => s.chat_files.push(name),
                Ok(_) => {}
                Err(e) => s.files_note = Some(e),
            }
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

/// Opens a document in the program the computer uses for it.
pub fn open(s: &mut State, name: &str) {
    if list(&s.paths).iter().any(|n| n == name) {
        state::reveal(s, &s.paths.data.join(DIR).join(name));
    } else {
        s.error = Some(format!("{name} is no longer in your documents."));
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
    }
    s.documents = list(&s.paths);
}

#[cfg(test)]
mod tests {
    use super::*;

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

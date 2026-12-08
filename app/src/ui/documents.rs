//! A job's CV and cover letter: the button that prepares them, and once they are ready, their
//! pages, the PDFs, a way to correct a line by hand, and a box for asking for a change.

use rune::{El, TextEdit, Tx, col, el, row};

use super::icons;
use super::look::{self, Look, On, Tone, space, ty};
use crate::prepare::{self, LineEdit, Preview};
use crate::state::State;
use crate::store::{Job, Score, Status};

/// "Prepare my application", for a scored job the assistant is not working on.
pub fn prepare_button(s: &State, job: &Job, score: Option<&Score>, t: &Look) -> Option<El> {
    let ready = job.status == Status::Scored
        && score.is_some_and(|sc| sc.error.is_none())
        && s.run_for(&job.id).is_none();
    let id = job.id.clone();
    ready.then(|| {
        look::primary("Prepare my application")
            .icon(&icons::FILE_USER)
            .small()
            .build(t)
            .key("prepare")
            .on_press(move |s: &mut State| prepare::start(s, &id, None))
    })
}

/// What sits under the job's header: why preparing stopped, and the documents once ready.
pub fn sections(s: &State, job: &Job, t: &Look) -> Vec<El> {
    let mut out = Vec::new();
    if let Some(failed) = s
        .per_job
        .get(&job.id)
        .and_then(|p| p.prepare_failed.as_ref())
    {
        let (id, direction) = (job.id.clone(), failed.direction.clone());
        // Again with the person's direction, when it was a redo.
        let again = look::primary("Try again")
            .icon(&icons::REFRESH_CW)
            .small()
            .build(t)
            .on_press(move |s: &mut State| prepare::start(s, &id, direction.clone()));
        let actions = row()
            .gap(space::S)
            .flex_wrap()
            .children(super::setup_button(&failed.problem, t))
            .child(again);
        out.push(
            look::notice(
                &icons::CIRCLE_ALERT,
                Tone::Bad,
                "Preparing your application did not finish",
                Some(failed.problem.clone()),
                Some(actions),
                t,
            )
            .key("prepare-failed"),
        );
    }
    if shows_documents(s, job) {
        out.push(documents(s, job, t));
    }
    out
}

/// The documents show whenever checked ones are on disk, whatever the person marks the
/// application as afterwards, and not while they are being prepared again.
pub fn shows_documents(s: &State, job: &Job) -> bool {
    s.run_for(&job.id).is_none()
        && (s.preview.as_ref().is_some_and(|p| p.job_id == job.id)
            || prepare::has_documents(&s.paths.job_dir(&job.id)))
}

fn documents(s: &State, job: &Job, t: &Look) -> El {
    let preview = s.preview.as_ref().filter(|p| p.job_id == job.id);
    let letter = s.showing_letter;
    // What was sent stays as it was sent.
    let sent = job.status == Status::Sent
        || crate::apply::shown(s, &job.id).is_some_and(|a| a.state == "submitted");
    let editing = s.line_edit.as_ref().filter(|e| e.job_id == job.id && !sent);
    let (cv_pdf, letter_pdf) = prepare::pdfs(&s.paths.job_dir(&job.id));
    let pdf = if letter { letter_pdf } else { cv_pdf };
    let switch = row()
        .role("radiogroup")
        .label("Which document")
        .gap(space::S)
        .child(
            look::choice("CV", !letter, t)
                .key("doc-cv")
                .on_press(|s: &mut State| s.showing_letter = false),
        )
        .child(
            look::choice("Cover letter", letter, t)
                .key("doc-letter")
                .on_press(|s: &mut State| s.showing_letter = true),
        );
    let open = look::secondary("Open PDF", On::Sheet).icon(&icons::EXTERNAL_LINK).small().build(t).key("open-pdf").on_press_tx(move |s: &mut State, tx: &mut Tx| {
        if !pdf.is_file() {
            s.error = Some(format!("The PDF could not be opened: {} is missing. Prepare the application again to make it.", pdf.display()));
        } else if let Err(e) = tx.open_path(&pdf) {
            s.error = Some(format!("The PDF could not be opened: {e}"));
        }
    });
    let id = job.id.clone();
    let edit = (!sent && preview.is_some()).then(|| match editing {
        Some(_) => look::secondary("Done", On::Sheet)
            .icon(&icons::CHECK)
            .small()
            .build(t)
            .key("edit-done")
            .on_press(|s: &mut State| s.line_edit = None),
        None => look::secondary("Edit text", On::Sheet)
            .icon(&icons::PENCIL)
            .small()
            .build(t)
            .key("edit-text")
            .help("Correct a line yourself")
            .on_press(move |s: &mut State| {
                s.line_edit = Some(LineEdit {
                    job_id: id.clone(),
                    open: None,
                    problems: Vec::new(),
                });
            }),
    });
    let bar = row()
        .w_full()
        .gap(space::M)
        .center_y()
        .flex_wrap()
        .child(switch)
        .child(el().grow(1.0))
        .child(row().gap(space::S).children(edit).child(open));

    let failed = s
        .preview_error
        .as_ref()
        .filter(|(id, _)| *id == job.id)
        .map(|(_, e)| e);
    let pages = match (preview, editing) {
        (Some(p), Some(edit)) => lines(p, edit, letter, t),
        (Some(p), None) => {
            let pages = if letter { &p.letter } else { &p.cv };
            let name = if letter { "Cover letter" } else { "CV" };
            col()
                .w_full()
                .gap(space::M)
                .children(pages.iter().enumerate().map(|(i, page)| {
                    // A hairline frame, so a white page still reads on the white sheet.
                    col()
                        .key(format!("{}-page-{i}", if letter { "letter" } else { "cv" }))
                        .w_full()
                        .padding(1.0)
                        .fill(t.c.line_strong)
                        .child(
                            el().role("img")
                                .label(format!("{name}, page {} of {}", i + 1, pages.len()))
                                .w_full()
                                .pixels(page),
                        )
                }))
        }
        (None, _) => match failed {
            Some(problem) => row().w_full().py(space::L).child(look::with_icon(
                &icons::CIRCLE_ALERT,
                problem.clone(),
                look::ty::META_STRONG,
                t.c.ink_2,
                t.c.hint,
            )),
            None => row()
                .w_full()
                .gap(space::M)
                .center_y()
                .py(space::L)
                .child(look::spinner(look::ICON, t.c.hint, t))
                .child(look::meta("Laying out the pages", t)),
        },
    };

    let left_out = preview
        .map(|p| &p.left_out)
        .filter(|l| !l.is_empty())
        .map(|lines| {
            let n = lines.len();
            let title = format!(
                "We left out {n} line{} we could not back up from your CV or answers",
                if n == 1 { "" } else { "s" }
            );
            col()
                .key("left-out")
                .w_full()
                .gap(space::S)
                .child(look::with_icon(
                    &icons::CIRCLE_MINUS,
                    title,
                    look::ty::META_STRONG,
                    t.c.ink_2,
                    t.c.hint,
                ))
                .children(lines.iter().map(|l| {
                    look::meta(format!("{}: \u{201C}{}\u{201D}", l.document, l.text), t)
                        .pl(space::L + 2.0)
                }))
        });

    let no_font = preview.map(|p| &p.no_font).filter(|c| !c.is_empty()).map(|chars| {
        let words = format!("Some characters have no font and print as empty boxes: {}. Change them with Edit text.", chars.join(" "));
        look::with_icon(&icons::TRIANGLE_ALERT, words, ty::META_STRONG, t.c.ink_2, t.c.caution.fg).key("no-font")
    });

    let id = job.id.clone();
    let asked = !s.direction.text.trim().is_empty();
    let redo = look::primary("Redo with this change")
        .icon(&icons::REFRESH_CW)
        .small()
        .disabled(!asked)
        .build(t)
        .key("redo");
    let redo = if asked {
        redo.on_press(move |s: &mut State| {
            let direction = s.direction.text.clone();
            prepare::start(s, &id, Some(direction));
        })
    } else {
        redo
    };
    let change = col()
        .key("change")
        .w_full()
        .gap(space::S)
        .child(look::words(
            "Change something",
            look::ty::BODY_STRONG,
            t.c.ink,
        ))
        .child(look::text_area(
            &s.direction,
            "Change something",
            "For example: lead with my teaching experience, or mention that I speak French.",
            3,
            |s: &mut State| &mut s.direction,
            t,
        ))
        .child(row().w_full().child(redo));

    look::section(
        "documents",
        "Your CV and cover letter",
        Some("Written for this job from your CV and answers. Every line was checked against them."),
        col()
            .w_full()
            .gap(space::L)
            .child(bar)
            .children(no_font)
            .children(left_out)
            .child(pages)
            .children((!sent && editing.is_none()).then_some(change)),
        t,
    )
}

/// The document as lines to correct by hand. The open one is a box with Save; the app checks
/// it against the CV and makes the PDFs again, without the assistant.
fn lines(p: &Preview, edit: &LineEdit, letter: bool, t: &Look) -> El {
    let claims = if letter {
        p.letter_doc.claims()
    } else {
        p.cv_doc.claims()
    };
    let mut rows = col().key("doc-lines").role("list").label("Lines").w_full();
    for (i, claim) in claims
        .into_iter()
        .filter(|c| prepare::editable(c) && !c.text.trim().is_empty())
        .enumerate()
    {
        if i > 0 {
            rows = rows.child(look::rule(t));
        }
        let open = edit
            .open
            .as_ref()
            .filter(|(l, path, _)| *l == letter && *path == claim.path);
        rows = rows.child(match open {
            Some((_, _, text)) => line_editor(edit, text, t),
            None => {
                let (path, words) = (claim.path.clone(), claim.text.clone());
                look::list_row(false, t)
                    .key(format!("line-{}", claim.path))
                    .role("button")
                    .label(format!("Correct: {}", claim.text))
                    .px(space::M)
                    .py(space::M)
                    .gap(space::M)
                    .items_start()
                    .child(
                        look::body(claim.text.clone(), t)
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    )
                    .child(look::glyph(&icons::PENCIL, look::ICON_SMALL, t.c.hint).mt(4.0))
                    .on_press(move |s: &mut State| {
                        if let Some(edit) = s.line_edit.as_mut() {
                            edit.open = Some((letter, path.clone(), TextEdit::new(&words)));
                            edit.problems.clear();
                        }
                    })
            }
        });
    }
    col()
        .w_full()
        .gap(space::S)
        .child(look::meta("Pick a line to correct a typo or a word. The app checks it against your CV and makes the PDFs again. Anything new has to go in your CV on the Profile screen first.", t))
        .child(rows)
}

/// Shown only while the job has no run: saving holds the run, which hides the documents.
fn line_editor(edit: &LineEdit, text: &TextEdit, t: &Look) -> El {
    let save = look::primary("Save")
        .icon(&icons::SAVE)
        .small()
        .build(t)
        .key("save-line")
        .on_press(prepare::save_line);
    let cancel = look::secondary("Cancel", On::Sheet)
        .small()
        .build(t)
        .key("cancel-line")
        .on_press(|s: &mut State| {
            if let Some(edit) = s.line_edit.as_mut() {
                edit.open = None;
                edit.problems.clear();
            }
        });
    col()
        .key("line-editor")
        .w_full()
        .py(space::M)
        .gap(space::S)
        .child(look::text_area(
            text,
            "The line",
            "Leave it empty to take the line out",
            3,
            |s: &mut State| {
                &mut s
                    .line_edit
                    .as_mut()
                    .and_then(|e| e.open.as_mut())
                    .expect("a line is open")
                    .2
            },
            t,
        ))
        .children(edit.problems.iter().map(|p| {
            look::with_icon(
                &icons::CIRCLE_ALERT,
                p.clone(),
                ty::META_STRONG,
                t.c.ink,
                t.c.bad.fg,
            )
        }))
        .child(row().gap(space::S).child(save).child(cancel))
}

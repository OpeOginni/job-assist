//! A job's CV and cover letter: the button that prepares them, and once they are ready, their
//! pages, the PDFs, and a box for asking for a change.

use rune::{El, Tx, col, el, row};

use super::icons;
use super::look::{self, Look, On, Tone, space};
use crate::prepare;
use crate::state::State;
use crate::store::{Job, Score};

/// "Prepare my application", for a scored job the assistant is not working on.
pub fn prepare_button(s: &State, job: &Job, score: Option<&Score>, t: &Look) -> Option<El> {
    let ready = job.status == "scored"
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
    if let Some(failed) = s.prepare_failed.iter().find(|f| f.job_id == job.id) {
        let (id, direction) = (job.id.clone(), failed.direction.clone());
        out.push(
            look::notice(
                &icons::CIRCLE_ALERT,
                Tone::Bad,
                "Preparing your application did not finish",
                Some(failed.problem.clone()),
                // Again with the person's direction, when it was a redo.
                Some(
                    look::primary("Try again")
                        .icon(&icons::REFRESH_CW)
                        .small()
                        .build(t)
                        .on_press(move |s: &mut State| prepare::start(s, &id, direction.clone())),
                ),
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
    s.run_for(&job.id).is_none() && prepare::has_documents(&s.paths.job_dir(&job.id))
}

fn documents(s: &State, job: &Job, t: &Look) -> El {
    let preview = s.preview.as_ref().filter(|p| p.job_id == job.id);
    let letter = s.showing_letter;
    let pdf = s
        .paths
        .job_dir(&job.id)
        .join(if letter { "letter.pdf" } else { "cv.pdf" });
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
    let bar = row()
        .w_full()
        .gap(space::M)
        .center_y()
        .flex_wrap()
        .child(switch)
        .child(el().grow(1.0))
        .child(open);

    let failed = s
        .preview_error
        .as_ref()
        .filter(|(id, _)| *id == job.id)
        .map(|(_, e)| e);
    let pages = match preview {
        Some(p) => {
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
        None => match failed {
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

    // What was sent stays as it was sent.
    let sent = job.status == "sent"
        || crate::apply::shown(s, &job.id).is_some_and(|a| a.state == "submitted");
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
            .children(left_out)
            .child(pages)
            .children((!sent).then_some(change)),
        t,
    )
}

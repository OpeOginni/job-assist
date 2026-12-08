//! The person's saved answers (`answers.json`), on the Profile screen: every answer given to the
//! assistant, reused on every form, with a way to change or delete each.

use rune::{El, TextEdit, col, row};

use super::icons;
use super::look::{self, IconKind, Look, On, space, ty};
use crate::state::State;
use crate::store::Answer;

pub fn sheet(s: &State, t: &Look) -> El {
    let answers: Vec<&Answer> = s.answers.iter().rev().collect();
    let mut rows = col()
        .key("answer-list")
        .role("list")
        .label("Saved answers")
        .w_full();
    for (i, a) in answers.iter().enumerate() {
        if i > 0 {
            rows = rows.child(look::rule(t));
        }
        rows = rows.child(answer(s, a, t));
    }
    let content = if answers.is_empty() {
        look::hint(
            "Nothing yet. When the assistant asks you something, your answer shows here.",
            t,
        )
    } else {
        rows
    };
    look::sheet(t).key("answers").child(look::section(
        "answers-section",
        "Your saved answers",
        Some("What you told the assistant. It reuses these on every application form, and your CV and letters may quote them. Change or delete any that are wrong."),
        content,
        t,
    ))
}

fn answer(s: &State, a: &Answer, t: &Look) -> El {
    let job = a
        .job_id
        .as_ref()
        .and_then(|id| s.jobs.iter().find(|(job, _)| job.id == *id))
        .map(|(job, _)| format!("For {}", super::jobs::job_name(job)));
    let meta = look::dotted([look::short_date(&a.date), job.unwrap_or_default()]);
    let head = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .child(look::words(a.question.clone(), ty::BODY_STRONG, t.c.ink))
        .children((!meta.is_empty()).then(|| look::meta(meta, t)));
    let editing = s
        .answer_edit
        .as_ref()
        .filter(|(id, _)| *id == a.id)
        .map(|(_, text)| text);
    let body = match editing {
        Some(text) => {
            let id = a.id.clone();
            let save = look::primary("Save")
                .icon(&icons::SAVE)
                .small()
                .build(t)
                .key("save-answer")
                .on_press(move |s: &mut State| {
                    let words = s
                        .answer_edit
                        .as_ref()
                        .map(|(_, e)| e.text.trim().to_owned())
                        .unwrap_or_default();
                    if !words.is_empty() {
                        change(s, &id, Some(&words));
                    }
                });
            let cancel = look::secondary("Cancel", On::Sheet)
                .small()
                .build(t)
                .on_press(|s: &mut State| s.answer_edit = None);
            col()
                .w_full()
                .gap(space::S)
                .child(look::text_area(
                    text,
                    "Your answer",
                    "Your answer",
                    2,
                    |s: &mut State| &mut s.answer_edit.as_mut().expect("an answer is open").1,
                    t,
                ))
                .child(row().gap(space::S).child(save).child(cancel))
        }
        None => look::body(a.answer.clone(), t),
    };
    let (edit_id, edit_words, delete_id) = (a.id.clone(), a.answer.clone(), a.id.clone());
    let tools = row()
        .gap(6.0)
        .child(
            look::icon_button(&icons::PENCIL, "Change this answer", IconKind::Plain, t).on_press(
                move |s: &mut State| {
                    s.answer_edit = Some((edit_id.clone(), TextEdit::new(&edit_words)))
                },
            ),
        )
        .child(
            look::icon_button(&icons::TRASH_2, "Delete this answer", IconKind::Danger, t)
                .on_press(move |s: &mut State| change(s, &delete_id, None)),
        );
    col()
        .key(format!("answer-{}", a.id))
        .role("listitem")
        .w_full()
        .py(space::M)
        .gap(space::S)
        .child(
            row()
                .w_full()
                .gap(space::M)
                .items_start()
                .child(head)
                .children(editing.is_none().then_some(tools)),
        )
        .child(body)
}

/// Changes an answer's words, or deletes it with `None`.
fn change(s: &mut State, id: &str, words: Option<&str>) {
    match s.paths.change_answer(id, words) {
        Ok(()) => s.answer_edit = None,
        Err(e) => {
            eprintln!("answers.json: {e}");
            s.error = Some("Your answers could not be saved. Please try again.".into());
        }
    }
    s.answers = s.paths.load_answers();
}

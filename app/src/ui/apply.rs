//! Applying, on the job's sheet: the button that fills the form, the review before anything is
//! sent with the choice of who sends it, and the record of what was sent.

use rune::{El, Pixels, Tx, col, el, row};

use super::icons;
use super::look::{self, Look, On, Tone, space, ty};
use crate::apply::{self, Step};
use crate::state::{self, State};
use crate::store::{Application, Job, LeftField, SentField, Status};

/// What automatic submission does, said wherever a fill it covers is started or waits.
pub const AUTO_NOTE: &str = "The assistant then submits the form automatically, without another review, unless something is left for you.";

/// "Fill application form" once the documents are ready; "Fill form again" after a fill.
pub fn apply_button(s: &State, job: &Job, t: &Look) -> Option<El> {
    if !apply::can_fill(s, job) {
        return None;
    }
    let id = job.id.clone();
    let again = job.status == Status::Filled || apply::shown(s, &job.id).is_some();
    let button = if again {
        look::secondary("Fill form again", On::Sheet).icon(&icons::REFRESH_CW)
    } else if crate::find::needs_source(&job.url) && job.apply_url.is_empty() {
        look::primary("Find application form").icon(&icons::SEARCH)
    } else {
        look::primary("Fill application form").icon(&icons::SEND)
    };
    Some(
        button
            .build(t)
            .key("fill-form")
            .on_press(move |s: &mut State| apply::start_fill(s, &id)),
    )
}

/// Sends a reviewed form, the way the person picked under it: the next step, always in reach.
pub fn send_button(s: &State, job: &Job, t: &Look) -> Option<El> {
    let app = apply::shown(s, &job.id)?;
    if job.marked_applied()
        || s.run_for(&job.id).is_some()
        || s.apply_queued(&job.id)
        || !apply::reviewable(app)
    {
        return None;
    }
    let id = job.id.clone();
    Some(
        if s.submit_for_me && apply::can_submit_for_me(app).is_ok() {
            look::primary("Approve and submit now")
                .icon(&icons::SEND)
                .build(t)
                .key("approve-submit")
                .on_press(move |s: &mut State| apply::approve_and_submit(s, &id))
        } else {
            look::primary("Check and send in Chrome")
                .icon(&icons::brand::GOOGLECHROME)
                .build(t)
                .key("hand-over")
                .on_press(move |s: &mut State| apply::hand_over(s, &id))
        },
    )
}

/// Takes a waiting fill off the queue: the only thing to do with it until its turn comes.
pub fn cancel_button(s: &State, job: &Job, t: &Look) -> Option<El> {
    let id = job.id.clone();
    s.apply_queued(&job.id).then(|| {
        look::secondary("Cancel", On::Sheet)
            .build(t)
            .key("cancel-queued")
            .on_press(move |s: &mut State| apply::withdraw(s, &id))
    })
}

/// What the button that starts a fill says: with automatic submission on, that it also sends.
pub fn confirm_label(s: &State, job: &Job) -> &'static str {
    if apply::submits_automatically(s, job) {
        "Allow, fill and submit"
    } else {
        "Allow and fill form"
    }
}

/// What sits under the job's header: why the last step stopped, then the review or the record.
pub fn sections(s: &State, job: &Job, t: &Look) -> Vec<El> {
    let mut out = Vec::new();
    if s.run_for(&job.id).is_some() || job.marked_applied() {
        return out;
    }
    if s.apply_queued(&job.id) {
        let then = if s.apply_automatic(&job.id) {
            AUTO_NOTE
        } else {
            "You'll review it before submission."
        };
        out.push(
            look::notice(
                &icons::CLOCK,
                Tone::Quiet,
                "Waiting for its turn",
                Some(format!(
                    "The assistant will fill this form after the earlier ones. {then}"
                )),
                None,
                t,
            )
            .key("apply-queued"),
        );
        return out;
    }
    if let Some(url) = s.per_job.get(&job.id).and_then(|p| p.pending_form.clone()) {
        let host = url::Url::parse(&url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_default();
        let open = look::secondary("Open site", On::Sheet)
            .small()
            .build(t)
            .key("inspect-form")
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if let Err(e) = tx.open_url(&url) {
                    s.error = Some(e.to_string());
                }
            });
        out.push(look::notice(
            &icons::EXTERNAL_LINK,
            Tone::Quiet,
            "Check the application site",
            Some(format!(
                "Filling the form may share your details, CV and letter with {host}. {}",
                if apply::submits_automatically(s, job) {
                    AUTO_NOTE
                } else {
                    "You’ll review it before submission."
                }
            )),
            Some(open),
            t,
        ));
        return out;
    }
    if job.status == Status::Ready && s.per_job.get(&job.id).is_some_and(|p| p.applying_manually) {
        let id = job.id.clone();
        out.push(look::notice(
            &icons::EXTERNAL_LINK,
            Tone::Quiet,
            "Finish on the job site",
            Some("After you send the form, choose “I've applied” to update your tracker.".into()),
            Some(
                look::secondary("Go back", On::Sheet)
                    .small()
                    .build(t)
                    .key("cancel-manual")
                    .on_press(move |s: &mut State| s.per_job_mut(&id).applying_manually = false),
            ),
            t,
        ));
        return out;
    }
    if let Some(failed) = s.per_job.get(&job.id).and_then(|p| p.apply_failed.as_ref()) {
        let id = job.id.clone();
        // A submit that stopped may have sent the form: the person checks Chrome, never a refill.
        let again = match failed.step {
            Step::Fill => Some(
                look::primary("Try again")
                    .icon(&icons::REFRESH_CW)
                    .small()
                    .build(t)
                    .on_press(move |s: &mut State| apply::start_fill(s, &id)),
            ),
            Step::Continue => Some(
                look::primary(continue_label(s, job))
                    .icon(&icons::REFRESH_CW)
                    .small()
                    .build(t)
                    .on_press(move |s: &mut State| apply::continue_fill(s, &id)),
            ),
            Step::HandOver => Some(
                look::primary("Try again")
                    .icon(&icons::REFRESH_CW)
                    .small()
                    .build(t)
                    .on_press(move |s: &mut State| apply::hand_over(s, &id)),
            ),
            Step::Submit => None,
        };
        if failed.extension {
            let help = super::setup::extension_help(
                s,
                "The assistant fills in forms in your own Chrome, so the app needs its extension there. Nothing is sent without your say.",
                t,
            );
            out.push(
                col()
                    .key("apply-failed")
                    .w_full()
                    .gap(space::M)
                    .child(help)
                    .children(again.map(|b| row().pl(40.0 + space::L).child(b))),
            );
        } else {
            out.push(
                look::notice(
                    &icons::CIRCLE_ALERT,
                    Tone::Bad,
                    failed.title(),
                    Some(failed.problem.clone()),
                    again,
                    t,
                )
                .key("apply-failed"),
            );
        }
    }
    let Some(shown) = s.application.as_ref().filter(|a| a.job_id == job.id) else {
        return out;
    };
    let app = &shown.app;
    if app.state == "submitted" {
        out.push(sent(s, job, app, shown.shot.as_ref(), t));
    } else if apply::reviewable(app) {
        out.push(review(s, job, app, shown.shot.as_ref(), t));
    } else if app.state == "failed" {
        out.push(not_finished(job, app, t));
    }
    out
}

fn review(s: &State, job: &Job, app: &Application, shot: Option<&Pixels>, t: &Look) -> El {
    let mut body = col().w_full().gap(space::L);
    if app.state == "handed_over" {
        let id = job.id.clone();
        body = body.child(
            look::notice(
                &icons::brand::GOOGLECHROME,
                Tone::Accent,
                "The form is open in Chrome for you",
                Some("Finish anything marked for you and click Submit there. If the app did not notice, tell it here.".into()),
                Some(look::secondary("I submitted it", On::Sheet).icon(&icons::CHECK).small().build(t).key("i-submitted").on_press(move |s: &mut State| apply::mark_sent(s, &id))),
                t,
            )
            .key("handed-over"),
        );
    }
    if !app.left_for_you.is_empty() {
        body = body.child(left_for_you(s, job, &app.left_for_you, t));
    }
    body = body.child(fields(&app.fields, t)).children(screenshot(
        s,
        job,
        shot,
        "The form as it looks now",
        t,
    ));
    body = body.child(who_sends(s, app, t));
    look::section(
        "review",
        "Review before sending",
        Some("Nothing is sent until you say so."),
        body,
        t,
    )
}

fn continue_label(s: &State, job: &Job) -> &'static str {
    if apply::submits_automatically(s, job) {
        "Continue and submit"
    } else {
        "Continue filling"
    }
}

fn left_for_you(s: &State, job: &Job, items: &[LeftField], t: &Look) -> El {
    let n = items.len();
    let title = format!(
        "{n} thing{} left for you to do on the form",
        if n == 1 { "" } else { "s" }
    );
    let list = col().w_full().gap(space::S).children(items.iter().map(|l| {
        col()
            .w_full()
            .gap(2.0)
            .child(look::words(l.label.clone(), ty::LABEL, t.c.ink))
            .children((!l.reason.trim().is_empty()).then(|| look::meta(l.reason.clone(), t)))
    }));
    let go_on = apply::can_continue(s, job).then(|| {
        let id = job.id.clone();
        let about = "Once you've finished these steps in Chrome, the assistant can continue.";
        let about = if apply::submits_automatically(s, job) {
            format!("{about} {AUTO_NOTE}")
        } else {
            about.to_owned()
        };
        col()
            .w_full()
            .gap(space::S)
            .child(look::meta(about, t))
            .child(
                row().child(
                    look::secondary(continue_label(s, job), On::Sheet)
                        .small()
                        .build(t)
                        .key("continue-fill")
                        .on_press(move |s: &mut State| apply::continue_fill(s, &id)),
                ),
            )
    });
    look::notice(
        &icons::TRIANGLE_ALERT,
        Tone::Caution,
        &title,
        None,
        Some(col().w_full().gap(space::M).child(list).children(go_on)),
        t,
    )
    .key("left-for-you")
}

/// Every filled field, under where its value came from: that is what the person checks it against.
fn fields(fields: &[SentField], t: &Look) -> El {
    let mut sources: Vec<&str> = Vec::new();
    for f in fields {
        let source = apply::source_words(&f.source);
        if !sources.contains(&source) {
            sources.push(source);
        }
    }
    let groups = sources.into_iter().map(|source| {
        let mine: Vec<_> = fields
            .iter()
            .enumerate()
            .filter(|(_, f)| apply::source_words(&f.source) == source)
            .collect();
        let title = match (source, mine.len()) {
            ("", _) => "Other",
            ("From your answer", 2..) => "From your answers",
            ("Attached file", 2..) => "Attached files",
            _ => source,
        };
        let rows = mine.into_iter().map(|(i, f)| {
            let value = match f.value.trim() {
                "" => "(empty)".to_owned(),
                _ => f.value.clone(),
            };
            row()
                .key(format!("field-{i}"))
                .role("listitem")
                .w_full()
                .py(5.0)
                .gap(space::M)
                .items_start()
                .child(
                    col()
                        .w_frac(0.36)
                        .child(look::words(f.label.clone(), ty::BODY, t.c.ink_2)),
                )
                .child(col().grow(1.0).shrink().min_w(0.0).child(look::words(
                    value,
                    ty::BODY_STRONG,
                    t.c.ink,
                )))
        });
        col()
            .w_full()
            .child(look::line(title.to_owned(), ty::META_STRONG, t.c.hint).pb(space::XS))
            .children(rows)
    });
    col()
        .key("filled-fields")
        .role("list")
        .label("Filled fields")
        .w_full()
        .gap(space::L)
        .children(groups)
}

/// The full-page screenshot in a hairline frame, and a button that opens the file.
fn screenshot(s: &State, job: &Job, shot: Option<&Pixels>, title: &str, t: &Look) -> Option<El> {
    let shot = shot?;
    let path = s.paths.job_dir(&job.id).join("application.png");
    let open = look::secondary("Open screenshot", On::Sheet)
        .icon(&icons::EXTERNAL_LINK)
        .small()
        .build(t)
        .key("open-shot")
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if !path.is_file() {
                s.error = Some(format!("{} is missing.", path.display()));
            } else if let Err(e) = tx.open_path(&path) {
                s.error = Some(format!("The file could not be opened: {e}"));
            }
        });
    Some(
        col()
            .key("form-shot")
            .w_full()
            .gap(space::M)
            .child(
                row()
                    .w_full()
                    .gap(space::M)
                    .center_y()
                    .child(col().grow(1.0).shrink().min_w(0.0).child(look::words(
                        title,
                        ty::BODY_STRONG,
                        t.c.ink,
                    )))
                    .child(open),
            )
            .child(
                col().w_full().padding(1.0).fill(t.c.line_strong).child(
                    el().role("img")
                        .label("Screenshot of the filled form")
                        .w_full()
                        .pixels(shot),
                ),
            ),
    )
}

/// Who sends the form. "I'll submit it myself" is picked unless the person picks otherwise, and
/// "Submit it for me" cannot be picked while anything is left for them.
fn who_sends(s: &State, app: &Application, t: &Look) -> El {
    let blocked = apply::can_submit_for_me(app).err();
    let for_me = s.submit_for_me && blocked.is_none();
    let mine = look::choice("I'll submit it myself", !for_me, t)
        .key("submit-myself")
        .on_press(|s: &mut State| s.submit_for_me = false);
    let theirs = match &blocked {
        None => look::choice("Submit it for me", for_me, t)
            .key("submit-for-me")
            .on_press(|s: &mut State| s.submit_for_me = true),
        Some(_) => look::choice("Submit it for me", false, t)
            .key("submit-for-me")
            .opacity(0.4)
            .aria_disabled(true),
    };
    let about = if for_me {
        "The assistant clicks Submit once, with exactly the values above, and records what the page says."
    } else {
        "Chrome comes to the front with the form. Check it, finish anything left for you, and click Submit yourself."
    };
    col()
        .key("who-sends")
        .w_full()
        .gap(space::M)
        .child(look::words("Who sends it?", ty::BODY_STRONG, t.c.ink))
        .child(row().role("radiogroup").label("Who sends it").gap(space::S).flex_wrap().child(mine).child(theirs))
        .children(blocked.is_some().then(|| {
            row()
                .key("submit-for-me-why")
                .w_full()
                .gap(space::S)
                .items_start()
                .child(look::glyph(&icons::CIRCLE_MINUS, look::ICON_SMALL, t.c.hint).mt(2.0))
                .child(look::meta("\u{201C}Submit it for me\u{201D} is off while anything on the form is left for you, or the form needs filling again.", t).shrink())
        }))
        .child(look::body_2(about, t))
}

/// The record of what was sent: when, by whom, what the page said, and every value.
fn sent(s: &State, job: &Job, app: &Application, shot: Option<&Pixels>, t: &Look) -> El {
    let who = match app.submitted_by.as_deref() {
        Some("assistant") => "The assistant",
        _ => "You",
    };
    let when = app
        .submitted_at
        .as_deref()
        .map(|d| d.split(' ').next().unwrap_or(d))
        .map(look::short_date)
        .unwrap_or_default();
    let title = if when.is_empty() {
        format!("{who} sent this application")
    } else {
        format!("Sent on {when}")
    };
    let path = s.paths.job_dir(&job.id).join("What was sent.txt");
    let open = look::secondary("Open what was sent", On::Sheet)
        .icon(&icons::EXTERNAL_LINK)
        .small()
        .build(t)
        .key("open-sent")
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if !path.is_file() {
                s.error = Some(format!("{} is missing.", path.display()));
            } else if let Err(e) = tx.open_path(&path) {
                s.error = Some(format!("The file could not be opened: {e}"));
            }
        });
    let by = if app.other.get("automatic").is_some_and(|a| a == true) {
        "Submitted automatically by the assistant".to_owned()
    } else {
        format!("Submitted by {}", who.to_lowercase())
    };
    let about = match app.confirmation.as_deref().filter(|c| !c.trim().is_empty()) {
        Some(c) => format!("{by}. The page said: \u{201C}{}\u{201D}", c.trim()),
        None => format!("{by}."),
    };
    let body = col()
        .w_full()
        .gap(space::L)
        .child(row().child(open))
        .child(fields(&app.fields, t))
        .children(screenshot(s, job, shot, "The form as it was sent", t));
    look::section("sent", &title, Some(&about), body, t)
}

/// The form could not be filled or sent: what the page or the assistant said, and the way on.
fn not_finished(job: &Job, app: &Application, t: &Look) -> El {
    // The agent wrote `app.url`: opened only when it is a web address, else the job's own link.
    let url = state::job_url(&app.url).or_else(|| state::job_url(&job.url));
    let id = job.id.clone();
    let reasons = col()
        .w_full()
        .gap(space::S)
        .children(app.left_for_you.iter().map(|l| {
            look::meta(
                if l.reason.trim().is_empty() {
                    l.label.clone()
                } else {
                    format!("{}: {}", l.label, l.reason)
                },
                t,
            )
        }));
    let actions = row()
        .gap(space::S)
        .flex_wrap()
        .children(url.map(|url| {
            look::secondary("Open the form", On::Sheet)
                .icon(&icons::EXTERNAL_LINK)
                .small()
                .build(t)
                .on_press(move |_: &mut State, tx: &mut Tx| {
                    let _ = tx.open_url(&url);
                })
        }))
        .child(
            look::secondary("I submitted it", On::Sheet)
                .icon(&icons::CHECK)
                .small()
                .build(t)
                .key("i-submitted")
                .on_press(move |s: &mut State| apply::mark_sent(s, &id)),
        );
    look::notice(
        &icons::TRIANGLE_ALERT,
        Tone::Caution,
        "The form was not finished",
        None,
        Some(col().w_full().gap(space::M).child(reasons).child(actions)),
        t,
    )
    .key("apply-not-finished")
}

//! Jobs: paste a link to have a job checked, see every job with its score, and read why it
//! scored that way.

use rune::{Anim, Curve, Easing, El, Icon, Transition, Tx, col, row, text};

use super::icons;
use super::look::{self, Brand, IconKind, Look, On, Tone, WIDE_W, space, ty};
use super::notices;
use crate::chat;
use crate::state::{self, JobSort, Phase, Run, State};
use crate::store::{Job, Requirement, Score, Status};

const LIST_W: f32 = 272.0;

pub fn page(s: &State, t: &Look) -> El {
    let top = col()
        .w_full()
        .gap(space::M)
        .child(look::page_header("Jobs", "Every job you found or pasted, and how well it fits you. Prepare and send an application from here.", Some(find_button(s, t)), t))
        .child(add_bar(s, t))
        .children(find_lines(s, t))
        .children(notices(s, t));

    // With no job open the list has the page to itself, a row a line; an open job takes the right.
    let body = if s.jobs.is_empty() {
        look::scroll_area("jobs-empty", empty(s, t), t)
    } else {
        row()
            .key("jobs-split")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(space::L)
            .child(list(s, t))
            .children(s.selected_job().is_some().then(|| {
                col()
                    .key("detail-col")
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .h_full()
                    .min_h(0.0)
                    .children(s.selected_job().map(|(job, score)| {
                        // Another job replaces this one whole: the old one goes at once and the
                        // new one rises into place, so the two never show on top of each other.
                        look::scroll_area(
                            &format!("detail-{}", job.id),
                            detail(s, job, score.as_ref(), t).mb(space::L),
                            t,
                        )
                        .transition(Transition::asymmetric(
                            Transition::offset(0.0, 6.0).combined(Transition::opacity()),
                            Transition::none(),
                        ))
                        .transition_motion(Curve::tween(0.2, Easing::EASE_OUT), Anim::INSTANT)
                        // Opening from the whole list is an instant change; this still rises in.
                        .enter_in_instant()
                    }))
            }))
    };

    col()
        .key("jobs")
        .w_full()
        .max_w(WIDE_W)
        .self_center()
        .h_full()
        .min_h(0.0)
        .pl(space::L + space::S)
        .pr(space::L + space::S)
        .pt(space::L + space::XS)
        .gap(space::L)
        .child(top)
        .child(body)
        // Escape closes the open job, back to the whole list.
        .on_key(|s: &mut State, ev: &rune::KeyEvent, tx: &mut Tx| {
            let close = matches!(ev.key, rune::Key::Escape) && s.selected.is_some();
            if close {
                close_job(s, tx);
            }
            close
        })
}

/// Back to the whole list. The list widens at once: an open job fading out over rows that grow
/// under it reads as a mess.
fn close_job(s: &mut State, tx: &mut Tx) {
    tx.instant();
    s.select(None);
}

/// Opens a job. From the whole list the list narrows at once and only the job rises in; from
/// another open job the switch animates.
fn open_job(s: &mut State, tx: &mut Tx, id: &str) {
    if s.selected.is_none() {
        tx.instant();
    }
    s.open_job(id);
}

/// The main action: paste a link, press the button.
fn add_bar(s: &State, t: &Look) -> El {
    // A sentence goes to the Assistant, so the button says so.
    let button = match chat::bar_route(&s.url.text) {
        chat::BarRoute::Chat(_) => look::primary("Ask").icon(&icons::SEND),
        _ => look::primary("Check this job").icon(&icons::SEARCH),
    };
    let button = button
        .build(t)
        .on_press(|s: &mut State| chat::submit_bar(s));
    row()
        .key("add-job")
        .w_full()
        .gap(space::S)
        .center_y()
        .child(
            col().key("job-url").grow(1.0).shrink().min_w(0.0).child(
                look::input(
                    &s.url,
                    "Paste a job link or ask the assistant",
                    "Paste a job link, or ask \"Find jobs near me that fit my CV\"",
                    On::Canvas,
                )
                .leading(&icons::LINK)
                .build(
                    |s: &mut State| &mut s.url,
                    Some(Box::new(|s: &mut State, _: &mut Tx| chat::submit_bar(s))),
                    t,
                ),
            ),
        )
        .child(button)
}

fn empty(s: &State, t: &Look) -> El {
    let about = match (&s.phase, s.signed_in()) {
        (Phase::Starting, _) => {
            "The assistant is starting up. Once it is ready, paste a link above and press Check this job."
        }
        (Phase::Ready, false) => "Connect an AI account first, then paste a link above.",
        _ => {
            "Copy the link of a job from any job site, paste it above and press Check this job. It takes a minute or two, and the result shows here."
        }
    };
    let action = (matches!(s.phase, Phase::Ready) && !s.signed_in()).then(|| {
        look::primary("Connect an AI account")
            .icon(&icons::LOG_IN)
            .build(t)
            .on_press(|s: &mut State| s.setup_open = true)
    });
    look::empty_state(&icons::BRIEFCASE, "No jobs yet", about, action, t)
}

// ---- List ---------------------------------------------------------------------------------------

fn list(s: &State, t: &Look) -> El {
    // Jobs marked not for me stay out of the way, unless asked for or open.
    let hidden = |job: &Job| {
        !s.show_not_for_me
            && job.status == Status::NotForMe
            && s.selected.as_deref() != Some(job.id.as_str())
    };
    let hidden_count = s.jobs.iter().filter(|(job, _)| hidden(job)).count();
    let mut order: Vec<_> = s.jobs.iter().filter(|(job, _)| !hidden(job)).collect();
    // The folder lists the newest first; best match puts the highest score first.
    if s.job_sort == JobSort::BestMatch {
        let fit = |score: &Option<Score>| {
            score
                .as_ref()
                .filter(|sc| sc.error.is_none())
                .map_or(-1.0, |sc| sc.score)
        };
        order.sort_by(|a, b| fit(&b.1).total_cmp(&fit(&a.1)));
    }
    // A job that needs the person comes first, then the ones being worked on.
    let asking = |job: &Job| {
        s.questions.iter().any(|q| {
            s.job_for_session(&q.session)
                .is_some_and(|j| j.id == job.id)
        })
    };
    order.sort_by_key(|(job, _)| {
        if asking(job) {
            0
        } else if s.run_for(&job.id).is_some() {
            1
        } else {
            2
        }
    });
    // Pinned jobs in a group of their own above the rest, in the same order inside it.
    let (pinned, rest): (Vec<_>, Vec<_>) = order.into_iter().partition(|(job, _)| job.pinned);
    let any_pinned = !pinned.is_empty();
    let group = |title: &str| {
        look::line(title.to_owned(), ty::META_STRONG, t.c.hint)
            .role("heading")
            .level(2)
            .px(space::M)
            .pt(space::S)
            .pb(space::XS)
    };
    let rows = col()
        .w_full()
        .pb(space::L)
        .children(any_pinned.then(|| group("Pinned")))
        .children(rows_with_rules(s, &pinned, t))
        .children((any_pinned && !rest.is_empty()).then(|| group("Other jobs").mt(space::M)))
        .children(rows_with_rules(s, &rest, t))
        .children((hidden_count > 0 || s.show_not_for_me).then(|| {
            let label = if s.show_not_for_me {
                "Hide jobs marked not for me".to_owned()
            } else {
                format!("Show {hidden_count} marked not for me")
            };
            row().w_full().px(space::M).pt(space::M).child(
                look::secondary(label, On::Canvas)
                    .small()
                    .build(t)
                    .key("not-for-me")
                    .on_press(|s: &mut State| s.show_not_for_me = !s.show_not_for_me),
            )
        }));
    let (sort, next) = match s.job_sort {
        JobSort::BestMatch => ("Best match first", JobSort::Newest),
        JobSort::Newest => ("Newest first", JobSort::BestMatch),
    };
    let sort = look::secondary(sort, On::Canvas)
        .icon(&icons::ARROW_DOWN_WIDE_NARROW)
        .small()
        .build(t)
        .key("job-sort")
        .help("Change the order")
        .on_press(move |s: &mut State| s.job_sort = next);
    let panel = col().key("job-list-panel");
    let panel = if s.selected.is_some() {
        panel.w_frac(0.33).max_w(LIST_W).min_w(212.0)
    } else {
        panel.w_full()
    };
    panel
        .h_full()
        .min_h(0.0)
        .gap(space::S)
        .child(row().w_full().px(space::XS).child(sort))
        .child(
            col()
                .role("list")
                .label("Your jobs")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(look::scroll_area("job-list", rows, t)),
        )
}

/// Rows with an inset hairline between two that are not selected; the selected row's fill
/// separates it on its own.
fn rows_with_rules(s: &State, jobs: &[&(Job, Option<Score>)], t: &Look) -> Vec<El> {
    let picked = |job: &Job| s.selected.as_deref() == Some(job.id.as_str());
    let mut out = Vec::new();
    for (i, (job, score)) in jobs.iter().map(|j| (&j.0, &j.1)).enumerate() {
        if i > 0 {
            let rule = !picked(job) && !picked(&jobs[i - 1].0);
            out.push(
                row()
                    .w_full()
                    .px(space::M)
                    .py(2.0)
                    .a11y_hidden()
                    .children(rule.then(|| look::rule(t)))
                    .min_h(5.0),
            );
        }
        out.push(list_row(s, job, score.as_ref(), t));
    }
    out
}

pub fn job_name(job: &Job) -> String {
    if !job.title.is_empty() {
        return job.title.clone();
    }
    // Before the posting is read, the link is all there is: show where it is from.
    let host = host(job);
    if host.is_empty() {
        job.url.clone()
    } else {
        format!("Job on {host}")
    }
}

fn host(job: &Job) -> String {
    job.url
        .split("://")
        .nth(1)
        .unwrap_or(&job.url)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .trim_start_matches("www.")
        .to_owned()
}

/// Who the employer is, for the tile: the company, else the site the link is on.
pub fn employer(job: &Job) -> String {
    if job.company.is_empty() {
        host(job)
    } else {
        job.company.clone()
    }
}

/// Where a job stands, in a tone, an icon and a few words, for lists.
pub fn standing(s: &State, job: &Job, score: Option<&Score>) -> (Tone, &'static Icon, String) {
    if let Some(run) = s.run_for(&job.id) {
        let tone = if s.waiting(run) {
            Tone::Accent
        } else {
            Tone::Quiet
        };
        return (tone, &icons::MESSAGE_CIRCLE_QUESTION_MARK, s.status_of(run));
    }
    match (job.status, score) {
        (Status::Scored, Some(score)) if score.error.is_none() => {
            (band_tone(score), band_icon(score), score.band().to_owned())
        }
        (Status::Unreadable, _) => (
            Tone::Caution,
            &icons::TRIANGLE_ALERT,
            job.status.words().into(),
        ),
        (Status::Failed, _) => (Tone::Bad, &icons::CIRCLE_ALERT, job.status.words().into()),
        (Status::New | Status::Found, _) => (Tone::Quiet, &icons::CLOCK, job.status.words().into()),
        (other, _) => (Tone::Quiet, &icons::CIRCLE_CHECK, other.words().into()),
    }
}

/// Whether the job's row should show a spinner: the assistant is working on it, not waiting.
pub fn busy(s: &State, job: &Job) -> bool {
    s.run_for(&job.id).is_some_and(|r| !s.waiting(r))
}

pub fn band_tone(score: &Score) -> Tone {
    match score.score {
        x if x >= 4.0 => Tone::Good,
        x if x >= 3.0 => Tone::Caution,
        _ => Tone::Quiet,
    }
}

fn band_icon(score: &Score) -> &'static Icon {
    match score.score {
        x if x >= 4.0 => &icons::CIRCLE_CHECK,
        x if x >= 3.0 => &icons::CONTRAST,
        _ => &icons::CIRCLE_MINUS,
    }
}

/// The score as a small chip: the number on the band's tint.
pub fn score_chip(score: &Score, t: &Look) -> El {
    look::figure_chip(format!("{:.1}", score.score), band_tone(score), t)
        .key("score-chip")
        .label(format!("Score {:.1} out of 5", score.score))
}

/// Where the job came from: the site's mark and name, or the link's host.
pub fn source(job: &Job, t: &Look) -> El {
    let brand = Brand::job_site(&job.source).or_else(|| Brand::from_url(&job.url));
    match brand {
        Some(b) => row()
            .gap(6.0)
            .center_y()
            .min_w(0.0)
            .shrink()
            .child(look::brand_mark(b, look::ICON_SMALL, t))
            .child(look::line(b.name(), ty::META, t.c.ink_2)),
        None => look::with_icon(&icons::LINK, host(job), ty::META, t.c.ink_2, t.c.hint),
    }
}

/// Where the job came from, in words: the site's name, or the link's host.
fn source_name(job: &Job) -> String {
    Brand::job_site(&job.source)
        .or_else(|| Brand::from_url(&job.url))
        .map(|b| b.name().to_owned())
        .unwrap_or_else(|| host(job))
}

fn list_row(s: &State, job: &Job, score: Option<&Score>, t: &Look) -> El {
    let id = job.id.clone();
    let selected = s.selected.as_deref() == Some(job.id.as_str());
    let (tone, i, words) = standing(s, job, score);
    let scored = score.filter(|sc| {
        sc.error.is_none() && job.status == Status::Scored && s.run_for(&job.id).is_none()
    });
    let foot = match scored {
        Some(sc) => row()
            .w_full()
            .gap(space::S)
            .center_y()
            .child(score_chip(sc, t))
            .child(look::line(words, ty::META_STRONG, tone.tint(t).fg)),
        None => row()
            .w_full()
            .child(look::status(tone, busy(s, job), i, &words, t)),
    };
    let meta =
        Some(look::dotted([job.company.clone(), job.location.clone()])).filter(|m| !m.is_empty());
    // With no job open the list is wide: where it stands goes on the right, beside the title.
    // Beside an open job the list is narrow, so its rows are set a size smaller and tighter.
    let wide = s.selected.is_none();
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(job_name(job))
                .font(if wide {
                    ty::BODY_STRONG
                } else {
                    ty::LABEL_STRONG
                })
                .color(t.c.ink)
                .max_lines(2)
                .w_full()
                .min_w(0.0),
        )
        .children(meta.map(|m| look::line(m, ty::META, t.c.ink_2).w_full()));
    let row = look::list_row(selected, t)
        .key(format!("job-{}", job.id))
        .role("listitem")
        .label(job_name(job))
        .px(space::M)
        .py(if wide { space::M } else { 10.0 })
        .gap(if wide { space::M } else { 10.0 });
    let row = if wide {
        row.center_y()
            .child(look::employer_logo(
                &employer(job),
                s.logo(&job.id),
                28.0,
                t,
            ))
            .child(words)
            .child(foot.w_fit().shrink().min_w(0.0).max_w(280.0))
    } else {
        row.items_start()
            .child(look::employer_logo(&employer(job), s.logo(&job.id), 24.0, t).mt(1.0))
            .child(words.child(foot.mt(6.0)))
    };
    // The open job's row closes it again.
    row.on_press_tx(move |s: &mut State, tx: &mut Tx| match selected {
        true => close_job(s, tx),
        false => open_job(s, tx, &id),
    })
}

// ---- Detail -------------------------------------------------------------------------------------

/// The selected job: one sheet. Inside, sections are separated by space and a title.
fn detail(s: &State, job: &Job, score: Option<&Score>, t: &Look) -> El {
    let run = s.run_for(&job.id);
    // The header, its actions and any open tool, then a hairline before the body.
    let top = col()
        .w_full()
        .gap(space::L)
        .child(detail_header(s, job, score, t))
        .children(job_tools(s, job, t))
        .child(look::rule(t).mt(space::XS));
    let content = look::sheet(t)
        .key(format!("detail-body-{}", job.id))
        .gap(space::XL)
        .child(top);
    let asked = super::job_questions(s, &job.id, t);
    if !asked.is_empty() {
        return content.children(asked);
    }
    if let Some(run) = run {
        return content.child(working(s, job, run, t));
    }
    let content = content
        .children(super::apply::sections(s, job, t))
        .children(super::documents::sections(s, job, t));
    match (job.status, score) {
        (Status::Unreadable, _) => content.child(unreadable(job, score, t)),
        (Status::Failed, _) => content.child(failed(job, t)),
        (_, Some(score)) if score.error.is_none() => content.children(verdict(score, t)),
        _ => content.child(not_checked(job, t)),
    }
}

/// Who and where with the housekeeping buttons on the right, then the title, where it came
/// from, and the main actions on one row.
fn detail_header(s: &State, job: &Job, score: Option<&Score>, t: &Look) -> El {
    let url = job.url.clone();
    let who = col()
        .grow(1.0)
        .shrink()
        .min_w(140.0)
        .gap(1.0)
        .child(look::line(employer(job), ty::LABEL_STRONG, t.c.ink))
        .children(
            (!job.location.is_empty())
                .then(|| look::line(job.location.clone(), ty::META, t.c.ink_2)),
        );
    let top = row()
        .w_full()
        .gap(space::M)
        .center_y()
        .flex_wrap()
        // Wide enough for the tile and a name; narrower, the buttons wrap under it.
        .child(
            row()
                .grow(1.0)
                .shrink()
                .min_w(192.0)
                .gap(space::M)
                .center_y()
                .child(look::employer_logo(
                    &employer(job),
                    s.logo(&job.id),
                    40.0,
                    t,
                ))
                .child(who),
        )
        .child(
            row()
                .key("job-utilities")
                .gap(6.0)
                .center_y()
                .children(utilities(s, job, score, t)),
        );
    // The site it came from, unless it already names the employer above.
    let site = if job.company.is_empty() {
        String::new()
    } else {
        source_name(job)
    };
    let added = if job.added.is_empty() {
        String::new()
    } else {
        format!("Added {}", look::short_date(&job.added))
    };
    let meta = look::dotted([site, added]);
    let actions = row()
        .key("job-actions")
        .gap(space::S)
        .flex_wrap()
        .children(super::documents::prepare_button(s, job, score, t))
        .children(super::apply::apply_button(s, job, t))
        .child(
            look::secondary("Open posting", On::Sheet)
                .icon(&icons::EXTERNAL_LINK)
                .small()
                .build(t)
                .key("open-posting")
                .on_press_tx(move |_: &mut State, tx: &mut Tx| {
                    let _ = tx.open_url(&url);
                }),
        );
    col()
        .w_full()
        .gap(space::L)
        .child(top)
        .child(
            col()
                .w_full()
                .gap(space::XS)
                .child(
                    look::words(job_name(job), ty::SECTION, t.c.ink)
                        .role("heading")
                        .level(2),
                )
                .children((!meta.is_empty()).then(|| look::words(meta, ty::META, t.c.hint))),
        )
        .child(actions)
}

/// While the assistant works on the job: what it is doing now, how far it is, and that the
/// person can carry on.
fn working(s: &State, job: &Job, run: &Run, t: &Look) -> El {
    let waiting = s.waiting(run);
    let step = s.per_job.get(&job.id).and_then(|p| p.step);
    let preparing = step.and_then(|st| crate::prepare::STEPS.iter().position(|x| *x == st));
    let mark = if waiting {
        look::icon_dot(&icons::MESSAGE_CIRCLE_QUESTION_MARK, Tone::Accent, t)
    } else {
        look::busy_dot(t)
    };
    row()
        .key("working")
        .role("status")
        .w_full()
        .gap(14.0)
        .items_start()
        .child(mark)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .pt(7.0)
                .child(look::words(s.status_of(run), ty::BODY_STRONG, t.c.ink))
                .child(look::body_2(
                    if waiting {
                        "The assistant needs an answer from you before it can carry on. Answer the question at the top of the screen.".to_owned()
                    } else if run.status == crate::prepare::SAVING_LINE {
                        "Checking your change and making the PDFs again. It takes a few seconds.".to_owned()
                    } else if run.status == crate::apply::HANDING_OVER {
                        "Chrome shows the form. Finish anything marked for you and click Submit there, then click Continue in the bar Chrome shows.".to_owned()
                    } else if let Some(i) = preparing {
                        format!(
                            "Step {} of {}. Writing and checking your CV and letter usually takes one to three minutes, plus time for any question it asks you. You can keep using the app while it works.",
                            i + 1,
                            crate::prepare::STEPS.len()
                        )
                    } else if step.is_some() {
                        "Filling in a form takes a few minutes. You can keep using the app while it works; the form shows here when it is ready.".to_owned()
                    } else {
                        "Checking a job takes a minute or two. You can keep using the app while it works; the result shows here when it is ready.".to_owned()
                    },
                    t,
                )),
        )
}

fn not_checked(job: &Job, t: &Look) -> El {
    let id = job.id.clone();
    look::notice(
        &icons::CLOCK,
        Tone::Quiet,
        "Not checked yet",
        Some("The assistant reads the posting and compares it with your CV. It takes a minute or two.".into()),
        Some(look::primary("Check this job").icon(&icons::SEARCH).build(t).on_press(move |s: &mut State| state::score_job(s, &id))),
        t,
    )
    .key("not-checked")
}

fn unreadable(job: &Job, score: Option<&Score>, t: &Look) -> El {
    let id = job.id.clone();
    let url = job.url.clone();
    let reason = score
        .and_then(|sc| sc.error.clone())
        .or_else(|| job.history.last().map(|h| h.note.clone()))
        .unwrap_or_default();
    let about = if reason.is_empty() {
        "Open the posting to check it is still up. If it is, try again.".to_owned()
    } else {
        format!("{reason} Open the posting to check it is still up. If it is, try again.")
    };
    let actions = row()
        .gap(space::S)
        .flex_wrap()
        .child(
            look::primary("Try again")
                .icon(&icons::REFRESH_CW)
                .small()
                .build(t)
                .on_press(move |s: &mut State| state::score_job(s, &id)),
        )
        .child(
            look::secondary("Open posting", On::Sheet)
                .icon(&icons::EXTERNAL_LINK)
                .small()
                .build(t)
                .on_press_tx(move |_: &mut State, tx: &mut Tx| {
                    let _ = tx.open_url(&url);
                }),
        );
    look::notice(
        &icons::TRIANGLE_ALERT,
        Tone::Caution,
        "The assistant could not read this posting",
        Some(about),
        Some(actions),
        t,
    )
}

fn failed(job: &Job, t: &Look) -> El {
    let id = job.id.clone();
    let note = job
        .history
        .last()
        .map(|h| h.note.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Something went wrong part way. Please try again.".into());
    let again = look::primary("Try again")
        .icon(&icons::REFRESH_CW)
        .small()
        .build(t)
        .on_press(move |s: &mut State| state::score_job(s, &id));
    let actions = row()
        .gap(space::S)
        .flex_wrap()
        .children(super::setup_button(&note, t))
        .child(again);
    look::notice(
        &icons::CIRCLE_ALERT,
        Tone::Bad,
        "Checking this job did not finish",
        Some(note),
        Some(actions),
        t,
    )
}

/// The result, most important first: the verdict, things to know, the job's asks against the
/// CV, then what the assistant will ask before writing anything.
fn verdict(score: &Score, t: &Look) -> Vec<El> {
    let tone = band_tone(score);
    let filled = score.score / 5.0;
    let meter = look::meter(filled, tone, t);
    let figure = col()
        .key("score-tile")
        .label(format!("Score {:.1} out of 5", score.score))
        .gap(space::S)
        .child(
            row()
                .gap(6.0)
                .items_end()
                .child(
                    text(format!("{:.1}", score.score))
                        .font(ty::SCORE)
                        .color(t.c.ink),
                )
                .child(text("out of 5").font(ty::META).color(t.c.hint).mb(7.0)),
        )
        .child(meter);
    let mut out = vec![
        col()
            .key("verdict")
            .w_full()
            .gap(space::L)
            .child(
                row()
                    .w_full()
                    .gap(space::XL)
                    .items_start()
                    .flex_wrap()
                    .child(figure)
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(160.0)
                            .gap(space::S)
                            .pt(6.0)
                            .child(look::chip(score.band(), tone, Some(band_icon(score)), t))
                            .child(look::words(band_meaning(score), ty::BODY_STRONG, t.c.ink)),
                    ),
            )
            .child(look::body(score.summary.clone(), t)),
    ];

    if !score.concerns.is_empty() {
        let items = col()
            .w_full()
            .gap(space::M)
            .children(score.concerns.iter().map(|c| {
                row()
                    .w_full()
                    .gap(space::M)
                    .items_start()
                    .child(look::glyph(&icons::TRIANGLE_ALERT, look::ICON, t.c.caution.fg).mt(2.0))
                    .child(look::body(c.clone(), t).shrink())
            }));
        out.push(look::section(
            "things-to-know",
            "Things to know",
            None,
            items,
            t,
        ));
    }

    if !score.requirements.is_empty() {
        let count = |m: &str| score.requirements.iter().filter(|r| r.matched == m).count();
        let (have, partly, missing) = (
            count("strong"),
            count("partial"),
            score.requirements.len() - count("strong") - count("partial"),
        );
        let summary = row()
            .w_full()
            .gap(space::S)
            .flex_wrap()
            .children((have > 0).then(|| {
                look::chip(
                    &format!("You have {have}"),
                    Tone::Good,
                    Some(&icons::CIRCLE_CHECK),
                    t,
                )
            }))
            .children((partly > 0).then(|| {
                look::chip(
                    &format!("Partly {partly}"),
                    Tone::Caution,
                    Some(&icons::CONTRAST),
                    t,
                )
            }))
            .children((missing > 0).then(|| {
                look::chip(
                    &format!("Not on your CV {missing}"),
                    Tone::Quiet,
                    Some(&icons::CIRCLE_MINUS),
                    t,
                )
            }));
        let mut rows = col().w_full();
        for (i, r) in score.requirements.iter().enumerate() {
            if i > 0 {
                rows = rows.child(look::rule(t));
            }
            rows = rows.child(requirement(i, r, t));
        }
        out.push(look::section(
            "asks",
            "What the job asks for",
            Some("Each thing the posting asks for, and what your CV shows for it."),
            col().w_full().gap(space::S).child(summary).child(rows),
            t,
        ));
    }

    if !score.gaps.is_empty() {
        let items = col()
            .w_full()
            .gap(space::M)
            .children(score.gaps.iter().enumerate().map(|(i, g)| {
                row()
                    .w_full()
                    .gap(space::M)
                    .items_start()
                    .child(look::count_dot(i + 1, t))
                    .child(look::body(g.clone(), t).shrink().mt(1.0))
            }));
        out.push(look::section(
            "questions-ahead",
            "Questions the assistant will ask you",
            Some(
                "Before it writes your CV and letter for this job, so they only say what is true.",
            ),
            items,
            t,
        ));
    }
    out
}

fn band_meaning(score: &Score) -> &'static str {
    match score.score {
        x if x >= 4.5 => "A close fit. Worth your time.",
        x if x >= 4.0 => "A good fit, with a few gaps.",
        x if x >= 3.0 => "Some fit. Read the things to know before deciding.",
        _ => "Not a good fit for you right now.",
    }
}

fn requirement(i: usize, r: &Requirement, t: &Look) -> El {
    let (label, tone, mark): (&str, Tone, &'static Icon) = match r.matched.as_str() {
        "strong" => ("You have this", Tone::Good, &icons::CIRCLE_CHECK),
        "partial" => ("Partly", Tone::Caution, &icons::CONTRAST),
        _ => ("Not on your CV", Tone::Quiet, &icons::CIRCLE_MINUS),
    };
    let important = matches!(r.importance.as_str(), "critical" | "high");
    let evidence = match r.matched.as_str() {
        "strong" | "partial" if !r.evidence.is_empty() => {
            Some(format!("From your CV: {}", r.evidence))
        }
        _ if !r.evidence.is_empty() => Some(r.evidence.clone()),
        _ => None,
    };
    let icon_color = if tone == Tone::Quiet {
        t.c.hint
    } else {
        tone.tint(t).fg
    };
    row()
        .key(format!("req-{i}"))
        .w_full()
        .py(14.0)
        .gap(space::M)
        .items_start()
        .child(look::glyph(mark, look::ICON, icon_color).mt(2.0))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(4.0)
                .child(look::words(r.requirement.clone(), ty::BODY_STRONG, t.c.ink))
                .children(evidence.map(|e| look::meta(e, t)))
                .child(
                    row()
                        .gap(space::S)
                        .mt(4.0)
                        .flex_wrap()
                        .child(look::chip(label, tone, None, t))
                        .children(important.then(|| look::chip("Must have", Tone::Quiet, None, t))),
                ),
        )
}

// ---- Finding jobs, pinning, status by hand, folder, delete --------------------------------------

/// "Find jobs": new postings from the employers the person follows and the job sites.
fn find_button(s: &State, t: &Look) -> El {
    if s.finding {
        return look::secondary("Finding jobs", On::Canvas)
            .busy(true)
            .build(t);
    }
    let ready = matches!(s.phase, Phase::Ready) && s.signed_in();
    look::secondary("Find jobs", On::Canvas)
        .icon(&icons::SEARCH)
        .disabled(!ready)
        .build(t)
        .on_press(|s: &mut State| state::find_jobs(s))
}

/// What "Find jobs" is doing, what it found, and one plain line for each thing it could not do.
fn find_lines(s: &State, t: &Look) -> Vec<El> {
    let mut out = Vec::new();
    if s.finding {
        let words = if s.find_progress.is_empty() {
            "Looking for new jobs".to_owned()
        } else {
            s.find_progress.clone()
        };
        out.push(look::status(Tone::Quiet, true, &icons::CLOCK, &words, t).key("find-progress"));
    } else if let Some(n) = s.find_found {
        let words = match n {
            0 => "No new jobs this time. We look again tomorrow.".to_owned(),
            1 => "Found 1 new job.".to_owned(),
            n => format!(
                "Found {n} new jobs. The newest five are checked for you; press Check this job on the others."
            ),
        };
        out.push(
            look::status(Tone::Good, false, &icons::CIRCLE_CHECK, &words, t).key("find-found"),
        );
    }
    for (i, note) in s.find_notes.iter().enumerate() {
        out.push(
            look::with_icon(
                &icons::TRIANGLE_ALERT,
                note.clone(),
                ty::META,
                t.c.ink_2,
                t.c.caution.fg,
            )
            .key(format!("find-note-{i}")),
        );
    }
    if out.is_empty() {
        return out;
    }
    vec![col().key("find-lines").w_full().gap(6.0).children(out)]
}

/// Pin, where it stands, check again, open the folder, delete: square icon buttons, each with
/// a tooltip and an accessible name.
fn utilities(s: &State, job: &Job, score: Option<&Score>, t: &Look) -> Vec<El> {
    let (pin, folder, menu, delete, check) = (
        job.id.clone(),
        job.id.clone(),
        job.id.clone(),
        job.id.clone(),
        job.id.clone(),
    );
    let menu_open = s.status_menu.as_deref() == Some(job.id.as_str());
    let can_recheck = s.run_for(&job.id).is_none()
        && score.is_some_and(|sc| sc.error.is_none())
        && job.status == Status::Scored;
    let on = |yes: bool| if yes { IconKind::On } else { IconKind::Plain };
    let mut out = vec![
        look::icon_button(
            &icons::PIN,
            if job.pinned { "Unpin" } else { "Pin" },
            on(job.pinned),
            t,
        )
        .key("pin")
        .on_press(move |s: &mut State| state::toggle_pin(s, &pin)),
        look::icon_button(&icons::FLAG, "Where it stands", on(menu_open), t)
            .key("status")
            .on_press(move |s: &mut State| {
                s.status_menu = if menu_open { None } else { Some(menu.clone()) };
            }),
    ];
    if can_recheck {
        out.push(
            look::icon_button(&icons::REFRESH_CW, "Check it again", IconKind::Plain, t)
                .key("recheck")
                .on_press(move |s: &mut State| state::score_job(s, &check)),
        );
    }
    out.push(
        look::icon_button(&icons::FOLDER_OPEN, "Open folder", IconKind::Plain, t)
            .key("folder")
            .on_press(move |s: &mut State| state::reveal_job(s, &folder)),
    );
    out.push(
        look::icon_button(
            &icons::TRASH_2,
            "Delete this application",
            IconKind::Danger,
            t,
        )
        .key("delete")
        .on_press(move |s: &mut State| s.confirm_delete = Some(delete.clone())),
    );
    out.push(
        look::icon_button(&icons::X, "Close, back to all jobs", IconKind::Plain, t)
            .key("close-job")
            .on_press_tx(|s: &mut State, tx: &mut Tx| close_job(s, tx)),
    );
    out
}

/// Under the header: the status menu when open, and the confirm sheet before deleting.
fn job_tools(s: &State, job: &Job, t: &Look) -> Vec<El> {
    let mut out = Vec::new();
    if s.status_menu.as_deref() == Some(job.id.as_str()) {
        let choices = row()
            .w_full()
            .gap(space::S)
            .flex_wrap()
            .children(Status::HAND.iter().map(|&(status, words)| {
                let id = job.id.clone();
                look::choice(words, job.status == status, t)
                    .on_press(move |s: &mut State| state::set_status(s, &id, status))
            }));
        out.push(look::section(
            "status-menu",
            "Where does this application stand?",
            Some("Kept in the job's history, and shown in Applications."),
            choices,
            t,
        ));
    }
    if s.confirm_delete.as_deref() == Some(job.id.as_str()) {
        let id = job.id.clone();
        let actions = row()
            .gap(space::S)
            .flex_wrap()
            .child(
                look::primary("Delete it")
                    .icon(&icons::TRASH_2)
                    .small()
                    .build(t)
                    .on_press(move |s: &mut State| {
                        s.confirm_delete = None;
                        state::delete_job(s, &id);
                    }),
            )
            .child(
                look::secondary("Keep it", On::Sheet)
                    .small()
                    .build(t)
                    .on_press(|s: &mut State| s.confirm_delete = None),
            );
        out.push(
            look::notice(
                &icons::TRASH_2,
                Tone::Bad,
                "Delete this application?",
                Some("Its folder, the CV and letter written for it, and the record of what was sent will be removed. This cannot be brought back.".into()),
                Some(actions),
                t,
            )
            .key("confirm-delete"),
        );
    }
    out
}

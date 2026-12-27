//! Jobs: paste a link to have a job checked, see every job with its score, and read why it
//! scored that way.

use rune::{Align, Anim, Curve, Easing, El, Icon, Side, Transition, Tx, col, row, text};

use super::icons;
use super::look::{self, Brand, Look, On, READ_W, Tone, WIDE_W, space, ty};
use super::notices;
use crate::state::{self, JobSort, Phase, Run, State};
use crate::store::{Job, Requirement, Score, Status};
use crate::{chat, find};

/// The list's width beside an open job.
const LIST_W: f32 = 318.0;

pub fn page(s: &State, t: &Look) -> El {
    let said: Vec<El> = find_lines(s, t).into_iter().chain(notices(s, t)).collect();
    let said = (!said.is_empty()).then(|| {
        col()
            .key("jobs-notices")
            .w_full()
            .px(space::L)
            .py(space::M)
            .gap(space::M)
            .border_sides([0.0, 0.0, 1.0, 0.0], t.c.line)
            .children(said)
    });
    // With no job open the list has the page to itself, a row a line; an open job takes the right.
    let body = if s.jobs.is_empty() {
        look::scroll_area("jobs-empty", empty(s, t), t)
    } else {
        row()
            .key("jobs-split")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(list(s, t))
            .children(s.selected_job().map(|(job, score)| {
                col()
                    .key("detail-col")
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .h_full()
                    .min_h(0.0)
                    .fill(t.c.sheet)
                    .border_sides([0.0, 0.0, 0.0, 1.0], t.c.line)
                    .child(detail(s, job, score.as_ref(), t))
            }))
    };

    col()
        .key("jobs")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(add_bar(s, t))
        .children(said)
        .child(body)
}

/// Back to the whole list. The list widens at once: an open job fading out over rows that grow
/// under it reads as a mess.
pub fn close_job(s: &mut State, tx: &mut Tx) {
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

/// One box and one button across the top. What is typed decides what the button does: a link is
/// checked, a sentence goes to the Assistant, and with nothing typed the app looks for jobs.
fn add_bar(s: &State, t: &Look) -> El {
    let ready = matches!(s.phase, Phase::Ready) && s.signed_in();
    let route = chat::bar_route(&s.url.text);
    // The icon says what the box will do with what is in it, as the button does.
    let lead = match route {
        chat::BarRoute::Link => &icons::LINK,
        chat::BarRoute::Chat(_) => &icons::MESSAGE_SQUARE,
        chat::BarRoute::Nothing => &icons::PLUS,
    };
    let button = match route {
        chat::BarRoute::Chat(_) => Some(
            look::primary("Ask the assistant")
                .build(t)
                .on_press(|s: &mut State| chat::submit_bar(s)),
        ),
        chat::BarRoute::Link => Some(
            look::primary("Check this job")
                .build(t)
                .on_press(|s: &mut State| chat::submit_bar(s)),
        ),
        // The empty page has this button in its middle.
        chat::BarRoute::Nothing if offers_find(s) => None,
        chat::BarRoute::Nothing => Some(find_button(s, ready, t)),
    };
    look::top_bar("add-job", t)
        .px(space::L)
        .child(
            col().key("job-url").grow(1.0).shrink().min_w(0.0).child(
                look::input(
                    &s.url,
                    "Paste a job link, or ask for jobs",
                    "Paste a job link, or ask for jobs",
                    On::Canvas,
                )
                .leading(lead)
                .build(
                    |s: &mut State| &mut s.url,
                    Some(Box::new(|s: &mut State, _: &mut Tx| chat::submit_bar(s))),
                    t,
                ),
            ),
        )
        .children(button.map(|b| b.key("add-job-go").self_center()))
}

/// Whether the page is empty and the next step is to look for jobs.
fn offers_find(s: &State) -> bool {
    s.jobs.is_empty() && matches!(s.phase, Phase::Ready) && s.signed_in() && !s.finding
}

/// "Find jobs for me": new postings from the employers the person follows and the job sites.
fn find_button(s: &State, ready: bool, t: &Look) -> El {
    if s.finding {
        return look::primary("Finding jobs").busy(true).build(t);
    }
    let b = look::primary("Find jobs for me").disabled(!ready).build(t);
    if ready {
        b.on_press(|s: &mut State| state::find_jobs(s))
    } else {
        b
    }
}

fn empty(s: &State, t: &Look) -> El {
    let (title, about) = match (&s.phase, s.signed_in()) {
        (Phase::Starting, _) => ("Getting ready", "This takes a few seconds."),
        (Phase::Failed(_), _) => (
            "No jobs yet",
            "Jobs show here once the assistant is running.",
        ),
        (Phase::Ready, false) => (
            "Connect an AI account",
            "The assistant needs one to find jobs and check them against your CV.",
        ),
        _ if s.finding => (
            "Looking for jobs that fit you",
            "This takes a few minutes. You can keep using the app; jobs show here as they come in.",
        ),
        _ => (
            "Let's find you a job",
            "The assistant looks for jobs that fit your CV and checks each one. Seen one you like? Paste its link in the box above.",
        ),
    };
    let action = (matches!(s.phase, Phase::Ready) && !s.signed_in()).then(|| {
        look::primary("Connect an AI account")
            .icon(&icons::LOG_IN)
            .build(t)
            .on_press(|s: &mut State| s.setup_open = true)
    });
    let action = action.or_else(|| offers_find(s).then(|| find_button(s, true, t)));
    look::empty_state(title, about, action, t).pt(96.0)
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
        .gap(2.0)
        .pb(space::L)
        .children(any_pinned.then(|| group("Pinned")))
        .children(
            pinned
                .iter()
                .map(|(job, score)| list_row(s, job, score.as_ref(), t)),
        )
        .children((any_pinned && !rest.is_empty()).then(|| group("Other jobs").mt(space::M)))
        .children(
            rest.iter()
                .map(|(job, score)| list_row(s, job, score.as_ref(), t)),
        )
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
    let shown = s.jobs.len() - if s.show_not_for_me { 0 } else { hidden_count };
    let head = row()
        .w_full()
        .pl(space::M)
        .pr(space::XS)
        .pt(space::S)
        .center_y()
        .child(
            look::line(
                match shown {
                    1 => "1 job".to_owned(),
                    n => format!("{n} jobs"),
                },
                ty::META,
                t.c.hint,
            )
            .grow(1.0),
        )
        .child(
            row()
                .key("job-sort")
                .role("button")
                .label(format!("{sort}. Change the order."))
                .help("Change the order")
                .focusable(true)
                .focus_ring(2.0, 0.0, t.c.accent)
                .h(look::CONTROL_H_SMALL)
                .px(space::S)
                .gap(6.0)
                .center_y()
                .radius(look::radius::CONTROL)
                .fill(t.c.well.alpha(0.0))
                .hover_fill(t.c.well)
                .press_fill(t.c.well_press)
                .child(look::glyph(
                    &icons::ARROW_DOWN_WIDE_NARROW,
                    look::ICON_SMALL,
                    t.c.ink_2,
                ))
                .child(look::line(sort, ty::META_STRONG, t.c.ink_2))
                .on_press(move |s: &mut State| s.job_sort = next),
        );
    let panel = col().key("job-list-panel");
    let panel = if s.selected.is_some() {
        panel.w_frac(0.38).max_w(LIST_W).min_w(232.0).px(space::S)
    } else {
        panel
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .items_center()
            .px(space::L)
            .pt(space::S)
    };
    let inner = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(space::XS)
        .child(head)
        .child(
            col()
                .role("list")
                .label("Your jobs")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(look::scroll_area("job-list", rows, t)),
        );
    panel.h_full().min_h(0.0).child(if s.selected.is_some() {
        inner
    } else {
        inner.max_w(WIDE_W)
    })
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
    if s.apply_queued(&job.id) {
        return (Tone::Quiet, &icons::CLOCK, "Queued".into());
    }
    if let Some(run) = s.run_for(&job.id) {
        let tone = if s.waiting(run) {
            Tone::Accent
        } else {
            Tone::Quiet
        };
        return (tone, &icons::MESSAGE_CIRCLE_QUESTION_MARK, s.status_of(run));
    }
    if let Some(task) = s.per_job.get(&job.id) {
        if task.pending_form.is_some() {
            return (Tone::Accent, &icons::CIRCLE_CHECK, "Confirm site".into());
        }
        if task.apply_failed.is_some() {
            return (
                Tone::Caution,
                &icons::CIRCLE_ALERT,
                "Check application".into(),
            );
        }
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
        // The one status that waits for the person.
        (Status::Filled, _) => (
            Tone::Accent,
            &icons::CIRCLE_CHECK,
            job.status.words().into(),
        ),
        (Status::New | Status::Found, _) => (Tone::Quiet, &icons::CLOCK, job.status.words().into()),
        (other, _) => (Tone::Quiet, &icons::CIRCLE_CHECK, other.words().into()),
    }
}

/// Whether the job's row should show a spinner: the assistant is working on it, not waiting.
pub fn busy(s: &State, job: &Job) -> bool {
    !s.apply_queued(&job.id) && s.run_for(&job.id).is_some_and(|r| !s.waiting(r))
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

fn list_row(s: &State, job: &Job, score: Option<&Score>, t: &Look) -> El {
    let id = job.id.clone();
    let selected = s.selected.as_deref() == Some(job.id.as_str());
    let (tone, i, words) = standing(s, job, score);
    // A match is a word in its colour; anything else that is going on keeps its icon.
    let matched = job.status == Status::Scored
        && score.is_some_and(|sc| sc.error.is_none())
        && s.run_for(&job.id).is_none();
    let foot = if matched {
        let color = if tone == Tone::Quiet {
            t.c.hint
        } else {
            tone.tint(t).fg
        };
        look::line(words, ty::META_STRONG, color)
    } else {
        look::status(tone, busy(s, job), i, &words, t)
    };
    let meta =
        Some(look::dotted([job.company.clone(), job.location.clone()])).filter(|m| !m.is_empty());
    // With no job open the list is wide: where it stands goes on the right, beside the title.
    let wide = s.selected.is_none();
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(1.0)
        .child(
            text(job_name(job))
                .font(ty::BODY_STRONG)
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
        .py(10.0)
        .gap(space::M);
    let logo = look::employer_logo(&employer(job), s.logo(&job.id), 30.0, t);
    let row = if wide {
        row.center_y()
            .child(logo)
            .child(words)
            .child(foot.w_fit().shrink().min_w(0.0).max_w(280.0))
    } else {
        row.items_start()
            .child(logo.mt(2.0))
            .child(words.child(foot.mt(1.0)))
    };
    // The open job's row closes it again.
    row.on_press(move |s: &mut State, tx: &mut Tx| match selected {
        true => close_job(s, tx),
        false => open_job(s, tx, &id),
    })
}

// ---- Detail -------------------------------------------------------------------------------------

/// The selected job, filling the right of the page: its name on top, what the assistant found
/// scrolling under it, and what to do next always in reach at the foot.
fn detail(s: &State, job: &Job, score: Option<&Score>, t: &Look) -> El {
    let column = |e: El| e.w_full().max_w(READ_W).px(space::XL - space::XS);
    let content = column(col().key(format!("detail-body-{}", job.id)))
        .pt(space::XS)
        .pb(space::XL)
        .gap(space::SHEET)
        .children(job_tools(s, job, t))
        .children(findings(s, job, score, t));
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(
            detail_header(s, job, t)
                .w_full()
                .px(space::XL - space::XS)
                .pt(space::L)
                .pb(space::L),
        )
        // Another job replaces this one whole: the old one goes at once and the new one rises
        // into place, so the two never show on top of each other.
        .child(
            look::scroll_area(&format!("detail-{}", job.id), content, t)
                .transition(Transition::asymmetric(
                    Transition::offset(0.0, 6.0).combined(Transition::opacity()),
                    Transition::none(),
                ))
                .transition_motion(Curve::tween(0.2, Easing::EASE_OUT), Anim::INSTANT)
                // Opening from the whole list is an instant change; this still rises in.
                .enter_in_instant(),
        )
        .child(
            col()
                .w_full()
                .border_sides([1.0, 0.0, 0.0, 0.0], t.c.line)
                .child(column(actions(s, job, score, t)).py(space::M)),
        )
}

/// What the assistant found, or what it is doing, or what went wrong.
fn findings(s: &State, job: &Job, score: Option<&Score>, t: &Look) -> Vec<El> {
    let asked = super::job_questions(s, &job.id, t);
    if !asked.is_empty() {
        return asked;
    }
    if let Some(run) = s.run_for(&job.id) {
        return vec![working(s, job, run, t)];
    }
    let mut out = super::apply::sections(s, job, t);
    if (s.apply_queued(&job.id)
        || s.per_job
            .get(&job.id)
            .is_some_and(|p| p.pending_form.is_some()))
        && !job.marked_applied()
    {
        return out;
    }
    out.extend(super::documents::sections(s, job, t));
    match (job.status, score) {
        (Status::Unreadable, _) => out.push(unreadable(s, job, score, t)),
        (Status::Failed, _) => out.push(failed(job, t)),
        (_, Some(score)) if score.error.is_none() => out.extend(verdict(s, job, score, t)),
        _ => out.push(not_checked(t)),
    }
    out
}

/// The job's name, who and where, and the "More" menu and close button on the right.
fn detail_header(s: &State, job: &Job, t: &Look) -> El {
    let added = if job.added.is_empty() {
        String::new()
    } else {
        format!("Added {}", look::short_date(&job.added))
    };
    let meta = look::dotted([employer(job), job.location.clone(), added.clone()]);
    // A narrow header takes a second line rather than cutting the date short.
    let date = meta.len() - added.len()..meta.len();
    row()
        .key("detail-header")
        .gap(14.0)
        .items_start()
        .child(look::employer_logo(&employer(job), s.logo(&job.id), 44.0, t).mt(2.0))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    look::words(job_name(job), ty::HEADLINE, t.c.ink)
                        .role("heading")
                        .level(1),
                )
                .child(look::meta(meta, t).no_wrap_range(date)),
        )
        .child(
            row()
                .key("job-utilities")
                .gap(space::XS)
                .children(job.pinned.then(|| {
                    look::glyph(&icons::PIN, look::ICON_SMALL, t.c.accent)
                        .mt(7.0)
                        .mr(space::XS)
                }))
                .child(
                    look::icon_button(
                        &icons::ELLIPSIS,
                        "More",
                        if s.job_menu {
                            look::IconKind::On
                        } else {
                            look::IconKind::Plain
                        },
                        t,
                    )
                    .key("job-more")
                    .on_press(|s: &mut State| s.job_menu = !s.job_menu),
                )
                .child(
                    look::icon_button(
                        &icons::X,
                        "Close, back to all jobs",
                        look::IconKind::Plain,
                        t,
                    )
                    .key("close-job")
                    .on_press(|s: &mut State, tx: &mut Tx| close_job(s, tx)),
                ),
        )
}

/// The next step for the job, and its posting.
fn actions(s: &State, job: &Job, score: Option<&Score>, t: &Look) -> El {
    let ready = job.status == Status::Ready && s.run_for(&job.id).is_none();
    let actions = row().key("job-actions").gap(space::S).flex_wrap();
    if let Some(cancel) = super::apply::cancel_button(s, job, t) {
        return actions.child(cancel);
    }
    if s.run_for(&job.id).is_none()
        && !job.marked_applied()
        && let Some(url) = s.per_job.get(&job.id).and_then(|p| p.pending_form.clone())
    {
        let id = job.id.clone();
        let cancel = id.clone();
        return actions
            .child(
                look::primary(super::apply::confirm_label(s, job))
                    .build(t)
                    .key("confirm-fill")
                    .on_press(move |s: &mut State| crate::apply::confirm_fill(s, &id, &url)),
            )
            .child(
                look::secondary("Cancel", On::Sheet)
                    .build(t)
                    .key("cancel-fill")
                    .on_press(move |s: &mut State| s.per_job_mut(&cancel).pending_form = None),
            );
    }
    if ready && s.per_job.get(&job.id).is_some_and(|p| p.applying_manually) {
        let folder = job.id.clone();
        let applied = job.id.clone();
        return actions
            .child(
                look::primary("I've applied")
                    .build(t)
                    .key("mark-applied")
                    .on_press(move |s: &mut State| state::set_status(s, &applied, Status::Applied)),
            )
            .child(
                look::secondary("CV and letter", On::Sheet)
                    .icon(&icons::FOLDER_OPEN)
                    .build(t)
                    .key("manual-documents")
                    .on_press(move |s: &mut State| state::reveal_job(s, &folder)),
            );
    }
    let check = unchecked(s, job, score).then(|| {
        let id = job.id.clone();
        look::primary("Check this job")
            .icon(&icons::SEARCH)
            .build(t)
            .key("check-job")
            .on_press(move |s: &mut State| state::score_job(s, &id))
    });
    let id = job.id.clone();
    let url = job.url.clone();
    let site = Brand::job_site(&job.source).or_else(|| Brand::from_url(&job.url));
    let posting = match (ready, site) {
        (true, _) => look::secondary("Apply myself", On::Sheet).icon_end(&icons::EXTERNAL_LINK),
        (_, Some(b)) => look::secondary(format!("Open on {}", b.name()), On::Sheet)
            .mark(look::brand_mark(b, look::ICON_SMALL, t)),
        _ => look::secondary("Open posting", On::Sheet).icon_end(&icons::EXTERNAL_LINK),
    };
    actions
        .children(check)
        .children(super::documents::prepare_button(s, job, score, t))
        .children(super::apply::send_button(s, job, t))
        .children(super::apply::apply_button(s, job, t))
        .child(
            posting
                .build(t)
                .key("open-posting")
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    if let Err(e) = open_web(tx, &url) {
                        s.error = Some(format!("Couldn't open the posting: {e}"));
                    } else if ready {
                        s.per_job_mut(&id).applying_manually = true;
                    }
                }),
        )
}

/// Opens a page in the browser: only an http or https link, never a file or a program.
fn open_web(tx: &mut Tx, link: &str) -> Result<(), String> {
    let link = state::job_url(link).ok_or("its link is not a web address")?;
    tx.open_url(&link).map_err(|e| e.to_string())
}

/// Opens a page in Google Chrome, where Browse's extension runs, so a sign-in there is one the
/// assistant can use. Chrome is started directly, never through a shell. Without Chrome, the
/// default browser opens it.
fn open_in_chrome(tx: &mut Tx, link: &str) -> Result<(), String> {
    let link = state::job_url(link).ok_or("its link is not a web address")?;
    let mut cmd = chrome(&link);
    let started = cmd.as_mut().is_some_and(|cmd| {
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .is_ok()
    });
    match started {
        true => Ok(()),
        false => tx.open_url(&link).map_err(|e| e.to_string()),
    }
}

/// The command that opens `link` in Google Chrome, when Chrome is installed.
fn chrome(link: &str) -> Option<std::process::Command> {
    #[cfg(target_os = "macos")]
    {
        let installed = ["/Applications", "~/Applications"].iter().any(|dir| {
            let dir = dir.replace('~', &std::env::var("HOME").unwrap_or_default());
            std::path::Path::new(&dir)
                .join("Google Chrome.app")
                .exists()
        });
        installed.then(|| {
            let mut cmd = std::process::Command::new("/usr/bin/open");
            cmd.args(["-a", "Google Chrome", link]);
            cmd
        })
    }
    #[cfg(windows)]
    {
        ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
            .iter()
            .filter_map(|var| std::env::var_os(var))
            .map(|dir| std::path::Path::new(&dir).join(r"Google\Chrome\Application\chrome.exe"))
            .find(|exe| exe.exists())
            .map(|exe| {
                let mut cmd = std::process::Command::new(exe);
                cmd.arg(link);
                cmd
            })
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = link;
        None
    }
}

/// What floats above the screen: the open job's "More" menu.
pub fn overlays(s: &State, t: &Look) -> Vec<El> {
    match (s.job_menu, s.selected_job()) {
        (true, Some((job, score))) => vec![job_menu(s, job, score.as_ref(), t)],
        _ => Vec::new(),
    }
}

/// Where it stands, then pin, check again, open the folder, delete.
fn job_menu(s: &State, job: &Job, score: Option<&Score>, t: &Look) -> El {
    let can_recheck = s.run_for(&job.id).is_none()
        && score.is_some_and(|sc| sc.error.is_none())
        && job.status == Status::Scored;
    let act = |key: &str, i, label: &str, danger, f: fn(&mut State, &str)| {
        let id = job.id.clone();
        look::menu_action(i, label, danger, t)
            .key(key.to_owned())
            .on_press(move |s: &mut State| {
                s.job_menu = false;
                f(s, &id);
            })
    };
    // Kept in the job's history, and shown in Applications.
    let stands = Status::HAND.iter().map(|&(status, words)| {
        let id = job.id.clone();
        look::menu_item(None, words, job.status == status, t)
            .key(format!("status-{}", status.as_str()))
            .on_press(move |s: &mut State| {
                s.job_menu = false;
                state::set_status(s, &id, status);
            })
    });
    look::menu(216.0, t)
        .key("job-menu")
        .role("menu")
        .label("More for this job")
        .anchored("job-more", Side::Bottom, Align::End, 6.0)
        .modal(true, |s: &mut State| s.job_menu = false)
        .child(look::menu_heading("Where it stands", t))
        .children(stands)
        .child(look::rule(t))
        .child(act(
            "pin",
            &icons::PIN,
            if job.pinned {
                "Unpin"
            } else {
                "Pin to the top"
            },
            false,
            state::toggle_pin,
        ))
        .children(can_recheck.then(|| {
            act(
                "recheck",
                &icons::REFRESH_CW,
                "Check it again",
                false,
                state::score_job,
            )
        }))
        .child(act(
            "folder",
            &icons::FOLDER_OPEN,
            "Open its folder",
            false,
            state::reveal_job,
        ))
        .child(look::rule(t))
        .child(act("delete", &icons::TRASH_2, "Delete", true, |s, id| {
            s.confirm_delete = Some(id.to_owned())
        }))
}

/// While the assistant works on the job: what it is doing now, how far it is, and that the
/// person can carry on.
fn working(s: &State, job: &Job, run: &Run, t: &Look) -> El {
    let waiting = s.waiting(run);
    let step = s.per_job.get(&job.id).and_then(|p| p.step);
    let preparing = step.and_then(|st| crate::prepare::STEPS.iter().position(|x| *x == st));
    if let (false, Some(at)) = (waiting, preparing) {
        return col()
            .key("working")
            .role("status")
            .w_full()
            .gap(space::L)
            .child(look::steps(crate::prepare::STEPS, at, t))
            .child(look::meta(
                "Usually one to three minutes. You can keep using the app.",
                t,
            ));
    }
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
                    if run.status == crate::apply::HANDING_OVER {
                        "Chrome shows the form. Finish anything marked for you and click Submit there, then click Continue in the bar Chrome shows.".to_owned()
                    } else if s.in_chrome(run) {
                        "The form needs something only you can do, such as a sign-in or a code. Do what the card in Chrome says, then click Continue there. Other applications go on meanwhile.".to_owned()
                    } else if waiting {
                        "The assistant needs an answer from you before it can carry on. Answer the question at the top of the screen.".to_owned()
                    } else if run.status == crate::prepare::SAVING_LINE {
                        "Checking your change and making the PDFs again. It takes a few seconds.".to_owned()
                    } else if run.status == crate::apply::SUBMITTING_AUTO {
                        "Nothing on the form was left for you, so the assistant sends it once, as you allowed when you started it.".to_owned()
                    } else if s.apply_automatic(&job.id) {
                        format!("It takes a few minutes. You can keep using the app. {}", super::apply::AUTO_NOTE)
                    } else if step.is_some() {
                        "It takes a few minutes. You can keep using the app; the form shows here when it is ready.".to_owned()
                    } else {
                        "It takes a minute or two. You can keep using the app; the result shows here.".to_owned()
                    },
                    t,
                )),
        )
}

/// Whether the job waits for its first check: nothing found, nothing running, nothing stuck.
fn unchecked(s: &State, job: &Job, score: Option<&Score>) -> bool {
    s.run_for(&job.id).is_none()
        && !matches!(job.status, Status::Unreadable | Status::Failed)
        && !score.is_some_and(|sc| sc.error.is_none())
}

fn not_checked(t: &Look) -> El {
    look::notice(
        &icons::CLOCK,
        Tone::Quiet,
        "Not checked yet",
        Some("The assistant reads the posting and compares it with your CV. It takes a minute or two.".into()),
        None,
        t,
    )
    .key("not-checked")
}

/// The posting could not be opened: the person pastes its text, or the assistant tries again.
fn unreadable(s: &State, job: &Job, score: Option<&Score>, t: &Look) -> El {
    let (id, again) = (job.id.clone(), job.id.clone());
    let reason = score
        .and_then(|sc| sc.error.clone())
        .or_else(|| job.history.last().map(|h| h.note.clone()))
        .unwrap_or_default();
    let about = if crate::find::needs_source(&job.url) && job.description.is_empty() {
        "Open the posting and paste the job description here. I'll check it against your CV."
            .to_owned()
    } else {
        format!("{reason} Paste the job description here to check it against your CV.")
    };
    let pasted = !s.posting_text.text.trim().is_empty();
    let check = look::primary("Check this text")
        .disabled(!pasted)
        .build(t)
        .key("check-text");
    let check = if pasted {
        check.on_press(move |s: &mut State| state::use_posting_text(s, &id))
    } else {
        check
    };
    let actions = col()
        .w_full()
        .gap(space::M)
        .child(look::text_area(
            &s.posting_text,
            "The job's text",
            "Paste the job's text here",
            6,
            |s: &mut State| &mut s.posting_text,
            t,
        ))
        .child(
            row().gap(space::S).flex_wrap().child(check).child(
                look::secondary("Try the link again", On::Sheet)
                    .icon(&icons::REFRESH_CW)
                    .build(t)
                    .on_press(move |s: &mut State| state::read_and_score(s, &again)),
            ),
        );
    look::notice(
        &icons::TRIANGLE_ALERT,
        Tone::Caution,
        "Check this posting",
        Some(about.trim().to_owned()),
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

/// The result, most important first: the verdict in a word and why, what to know before
/// applying, the job's asks against the CV, then what the assistant will ask before it writes.
fn verdict(s: &State, job: &Job, score: &Score, t: &Look) -> Vec<El> {
    let tone = band_tone(score);
    let color = if tone == Tone::Quiet {
        t.c.ink_2
    } else {
        tone.tint(t).fg
    };
    let mut out = vec![
        col()
            .key("verdict")
            .w_full()
            .gap(space::XS)
            .child(
                look::words(score.band(), ty::HEADLINE, color)
                    .role("heading")
                    .level(2),
            )
            .child(look::body(score.summary.clone(), t)),
    ];

    if !score.concerns.is_empty() {
        let items = col()
            .w_full()
            .gap(space::S)
            .children(score.concerns.iter().map(|c| {
                row()
                    .w_full()
                    .gap(10.0)
                    .items_start()
                    .child(look::glyph(&icons::TRIANGLE_ALERT, look::ICON, t.c.caution.fg).mt(2.5))
                    .child(look::body(c.clone(), t).shrink())
            }));
        out.push(look::section(
            "things-to-know",
            "Before you apply",
            None,
            items,
            t,
        ));
    }

    if !score.requirements.is_empty() {
        let count = |m: &str| score.requirements.iter().filter(|r| r.matched == m).count();
        let (all, have, partly) = (score.requirements.len(), count("strong"), count("partial"));
        let title = match (have, partly) {
            (n, _) if n == all => format!("You have all {all} things they ask for"),
            (_, 0) => format!("You have {have} of the {all} things they ask for"),
            _ => format!("You have {have} of the {all} things they ask for, and part of {partly}"),
        };
        // Their words line up with the title; the hover fill reaches out either side.
        let rows = col().mx(-space::S).children(
            score
                .requirements
                .iter()
                .enumerate()
                .map(|(i, r)| requirement(i, r, s.open_asks.contains(&i), t)),
        );
        out.push(look::section("asks", &title, None, rows, t).gap(space::XS));
    }

    if !score.gaps.is_empty() && matches!(job.status, Status::Scored | Status::Found) {
        let items = col()
            .w_full()
            .gap(space::M)
            .children(score.gaps.iter().enumerate().map(|(i, g)| {
                row()
                    .w_full()
                    .gap(space::M)
                    .items_start()
                    .child(look::count_dot(i + 1, t))
                    .child(look::body(g.clone(), t).shrink().mt(1.5))
            }));
        out.push(look::section(
            "questions-ahead",
            "What the assistant will ask you",
            Some("Before it writes your CV and letter, so they only say what is true."),
            items,
            t,
        ));
    }
    out
}

/// One thing the job asks for: a line that opens to show what the CV says about it.
fn requirement(i: usize, r: &Requirement, open: bool, t: &Look) -> El {
    let (label, tone, mark): (&str, Tone, &'static Icon) = match r.matched.as_str() {
        "strong" => ("You have this", Tone::Good, &icons::CIRCLE_CHECK),
        "partial" => ("You have part of this", Tone::Caution, &icons::CONTRAST),
        _ => ("Not on your CV", Tone::Quiet, &icons::CIRCLE_MINUS),
    };
    let has = r.matched == "strong";
    let must = matches!(r.importance.as_str(), "critical" | "high");
    let evidence = match r.matched.as_str() {
        _ if r.evidence.is_empty() => label.to_owned(),
        "strong" | "partial" => format!("Your CV says: {}", r.evidence),
        _ => r.evidence.clone(),
    };
    let color = if tone == Tone::Quiet {
        t.c.hint
    } else {
        tone.tint(t).fg
    };
    let head = row()
        .w_full()
        .py(7.0)
        .gap(10.0)
        .items_start()
        .child(look::glyph(mark, look::ICON, color).mt(2.5))
        .child(
            text(r.requirement.clone())
                .font(ty::BODY)
                .color(t.c.ink)
                .wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        // Said only where it matters: something important the CV lacks.
        .children(
            (must && !has).then(|| look::line("Must have", ty::META_STRONG, t.c.ink_2).mt(1.5)),
        )
        .child(
            look::glyph(
                if open {
                    &icons::CHEVRON_UP
                } else {
                    &icons::CHEVRON_DOWN
                },
                look::ICON_SMALL,
                t.c.hint,
            )
            .mt(3.5),
        );
    col()
        .key(format!("req-{i}"))
        .role("button")
        .label(format!("{}. {label}.", r.requirement))
        .expanded(open)
        .focusable(true)
        .focus_ring(2.0, 0.0, t.c.accent)
        .w_full()
        .px(space::S)
        .radius(look::radius::CONTROL)
        .fill(t.c.well.alpha(0.0))
        .hover_fill(t.c.well.alpha(0.6))
        .child(head)
        .children(open.then(|| {
            look::meta(evidence, t)
                .pl(look::ICON + 10.0)
                .pr(space::XL)
                .pb(10.0)
        }))
        .on_press(
            move |s: &mut State| match s.open_asks.iter().position(|x| *x == i) {
                Some(at) => drop(s.open_asks.remove(at)),
                None => s.open_asks.push(i),
            },
        )
}

// ---- Finding jobs, status by hand, delete -------------------------------------------------------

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
            n => format!("Found {n} new jobs."),
        };
        out.push(
            look::status(Tone::Good, false, &icons::CIRCLE_CHECK, &words, t).key("find-found"),
        );
    }
    for (i, note) in s.find_notes.iter().enumerate() {
        // It wraps; its next step, when there is one, is the button beside it.
        let said = row()
            .shrink()
            .min_w(0.0)
            .gap(6.0)
            .items_start()
            .child(look::glyph(&icons::TRIANGLE_ALERT, look::ICON_SMALL, t.c.caution.fg).mt(2.0))
            .child(
                text(note.text.clone())
                    .font(ty::META)
                    .color(t.c.ink_2)
                    .selectable(true)
                    .wrap()
                    .shrink()
                    .min_w(0.0),
            );
        out.push(
            row()
                .key(format!("find-note-{i}"))
                .w_full()
                .gap(space::M)
                .center_y()
                .child(said)
                .children(find_step(i, &note.next, t)),
        );
    }
    if out.is_empty() {
        return out;
    }
    let lines = col().grow(1.0).shrink().min_w(0.0).gap(6.0).children(out);
    let close = (!s.finding).then(|| {
        look::icon_button(&icons::X, "Dismiss", look::IconKind::Plain, t)
            .key("find-dismiss")
            .on_press(|s: &mut State| {
                s.find_found = None;
                s.find_notes.clear();
            })
    });
    vec![
        row()
            .key("find-lines")
            .w_full()
            .gap(space::M)
            .items_start()
            .child(lines)
            .children(close),
    ]
}

/// The button under a line about finding jobs: what the person can do about it.
fn find_step(i: usize, next: &find::Next, t: &Look) -> Option<El> {
    let button = match next {
        find::Next::Read => return None,
        find::Next::Open { site, link } => {
            let link = link.clone();
            look::secondary(format!("Open {site}"), On::Canvas)
                .icon_end(&icons::EXTERNAL_LINK)
                .small()
                .build(t)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    if let Err(e) = open_in_chrome(tx, &link) {
                        s.error = Some(format!("Couldn't open the site: {e}"));
                    }
                })
        }
        find::Next::PasteLink => look::secondary("Paste a job link", On::Canvas)
            .icon(&icons::LINK)
            .small()
            .build(t)
            .on_press(|_: &mut State, tx: &mut Tx| tx.focus("job-url", true)),
    };
    Some(button.key(format!("find-step-{i}")))
}

/// Under the header: the confirm sheet before deleting.
fn job_tools(s: &State, job: &Job, t: &Look) -> Vec<El> {
    let mut out = Vec::new();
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

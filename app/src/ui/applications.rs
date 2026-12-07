//! Applications: every job, grouped by where it stands, from the status and history each job
//! already carries.

use rune::{El, col, row, text};

use super::icons;
use super::jobs::{busy, job_name, score_chip, source, standing, status_words};
use super::look::{self, Look, READ_W, space, ty};
use super::notices;
use crate::state::{Screen, State};
use crate::store::{Job, Score};

/// The groups, in the order a job moves through them. A status no group names lands in a
/// group of its own, titled from the status.
const GROUPS: &[(&str, &[&str])] = &[
    ("Needs your attention", &["unreadable", "failed"]),
    ("Being checked", &[]),
    ("Not checked yet", &["new", ""]),
    ("Checked", &["scored"]),
    ("CV and letter ready", &["documents", "documents_ready", "ready"]),
    ("Waiting for you to review", &["filled"]),
    ("Sent", &["sent", "submitted", "applied"]),
    ("Heard back", &["replied"]),
];

pub fn page(s: &State, t: &Look) -> El {
    let mut content = col()
        .key("applications")
        .w_full()
        .max_w(READ_W)
        .self_center()
        .pl(space::XL)
        .pr(space::XL)
        .pt(space::L + space::S)
        .pb(space::XL)
        .gap(space::XL)
        .child(look::page_header("Applications", "Every job you have added, grouped by where it stands.", None, t))
        .children(notices(s, t));

    if s.jobs.is_empty() {
        content = content.child(look::empty_state(
            &icons::LIST_CHECKS,
            "Nothing here yet",
            "Jobs you check show up here, so you can see at a glance which ones to apply for and where each application stands.",
            Some(look::primary("Go to jobs").icon_end(&icons::ARROW_RIGHT).build(t).on_press(|s: &mut State| s.screen = Screen::Jobs)),
            t,
        ));
    } else {
        for (title, jobs) in groups(s) {
            content = content.child(group(&title, &jobs, s, t));
        }
    }
    col().key("applications-page").w_full().h_full().min_h(0.0).child(look::scroll_area("applications-scroll", content, t))
}

type Entry<'a> = (&'a Job, Option<&'a Score>);

fn groups(s: &State) -> Vec<(String, Vec<Entry<'_>>)> {
    let mut out: Vec<(String, Vec<Entry>)> = GROUPS.iter().map(|(title, _)| (title.to_string(), Vec::new())).collect();
    for (job, score) in &s.jobs {
        let entry = (job, score.as_ref());
        let at = if s.run_for(&job.id).is_some() {
            Some(1)
        } else {
            GROUPS.iter().position(|(_, statuses)| statuses.contains(&job.status.as_str()))
        };
        match at {
            Some(i) => out[i].1.push(entry),
            None => {
                let title = status_words(&job.status);
                match out.iter_mut().find(|(t, _)| *t == title) {
                    Some((_, list)) => list.push(entry),
                    None => out.push((title, vec![entry])),
                }
            }
        }
    }
    // Best fits first among checked jobs.
    if let Some((_, checked)) = out.iter_mut().find(|(t, _)| t == "Checked") {
        checked.sort_by(|a, b| b.1.map_or(0.0, |s| s.score).total_cmp(&a.1.map_or(0.0, |s| s.score)));
    }
    out.retain(|(_, jobs)| !jobs.is_empty());
    out
}

/// A group: its title and count, then plain rows on the paper with hairlines between them.
fn group(title: &str, jobs: &[Entry], s: &State, t: &Look) -> El {
    let mut rows = col().w_full();
    for (i, (job, score)) in jobs.iter().enumerate() {
        if i > 0 {
            rows = rows.child(look::rule(t).mx(space::M));
        }
        rows = rows.child(entry(job, *score, s, t));
    }
    col()
        .key(format!("group-{title}"))
        .w_full()
        .gap(space::S)
        .child(
            row()
                .px(space::M)
                .gap(space::S)
                .center_y()
                .child(look::line(title, ty::SECTION, t.c.ink).role("heading").level(2))
                .child(text(jobs.len().to_string()).font(ty::FIGURE).color(t.c.hint)),
        )
        .child(rows)
}

fn entry(job: &Job, score: Option<&Score>, s: &State, t: &Look) -> El {
    let id = job.id.clone();
    let (tone, i, words) = standing(s, job, score);
    let last = job.history.last().map(|h| look::short_date(&h.date)).or_else(|| (!job.added.is_empty()).then(|| look::short_date(&job.added)));
    let scored = score.filter(|sc| sc.error.is_none() && job.status == "scored" && s.run_for(&job.id).is_none());
    let company = if job.company.is_empty() { None } else { Some(job.company.clone()) };
    let meta = row()
        .w_full()
        .gap(space::M)
        .center_y()
        .children(company.map(|c| look::line(c, ty::META, t.c.ink_2)))
        .children(last.map(|d| look::with_icon(&icons::CALENDAR, format!("Updated {d}"), ty::META, t.c.ink_2, t.c.hint)))
        .child(source(job, t));
    let employer = if job.company.is_empty() { job_name(job) } else { job.company.clone() };
    look::list_row(false, t)
        .key(format!("app-{}", job.id))
        .role("button")
        .label(format!("{}. Open it in Jobs.", job_name(job)))
        .px(space::M)
        .py(space::M)
        .gap(space::M)
        .center_y()
        .child(look::employer_tile(&employer, 32.0, t))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(3.0)
                .child(look::line(job_name(job), ty::BODY_STRONG, t.c.ink).w_full())
                .child(meta),
        )
        .child(look::status(tone, busy(s, job), i, &words, t).max_w(200.0))
        .children(scored.map(|sc| score_chip(sc, t)))
        .on_press(move |s: &mut State| s.open_job(&id))
}

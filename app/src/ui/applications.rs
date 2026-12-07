//! Applications: the jobs the person is applying to (CV and letter ready, or later), grouped by
//! where each stands, and a search through everything the app keeps about every job.

use rune::{El, Tx, col, row, text};

use super::icons;
use super::jobs::{busy, job_name, score_chip, source, standing};
use super::look::{self, Look, On, READ_W, space, ty};
use super::notices;
use crate::state::{self, Screen, State};
use crate::store::{Job, Score, SearchHit};

/// The groups, in the order an application moves through them. Only jobs with one of these
/// statuses are applications; the rest stay in Jobs.
const GROUPS: &[(&str, &[&str])] = &[
    (
        "CV and letter ready",
        &["documents", "documents_ready", "ready"],
    ),
    ("Waiting for you to review", &["filled"]),
    ("Sent", &["sent", "submitted", "applied"]),
    ("Heard back", &["replied"]),
    ("Interview", &["interview"]),
    ("Offer", &["offer"]),
    ("Rejected", &["rejected"]),
    ("Not for me", &["not_for_me"]),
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
        .child(look::page_header(
            "Applications",
            "The jobs you are applying to, grouped by where each stands.",
            None,
            t,
        ))
        .child(search_box(s, t))
        .children(notices(s, t));

    if !s.search_query.text.trim().is_empty() {
        content = content.child(results(s, t));
    }
    let groups = groups(s);
    if groups.is_empty() {
        content = content.child(look::empty_state(
            &icons::LIST_CHECKS,
            "Nothing here yet",
            "A job shows up here once its CV and letter are ready, or when you mark it as applied in Jobs.",
            Some(look::primary("Go to jobs").icon_end(&icons::ARROW_RIGHT).build(t).on_press(|s: &mut State| s.screen = Screen::Jobs)),
            t,
        ));
    } else {
        for (title, jobs) in groups {
            content = content.child(group(&title, &jobs, s, t));
        }
    }
    col()
        .key("applications-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(look::scroll_area("applications-scroll", content, t))
}

type Entry<'a> = (&'a Job, Option<&'a Score>);

fn groups(s: &State) -> Vec<(String, Vec<Entry<'_>>)> {
    let mut out: Vec<(String, Vec<Entry>)> = GROUPS
        .iter()
        .map(|(title, _)| (title.to_string(), Vec::new()))
        .collect();
    for (job, score) in &s.jobs {
        if let Some(i) = GROUPS
            .iter()
            .position(|(_, statuses)| statuses.contains(&job.status.as_str()))
        {
            out[i].1.push((job, score.as_ref()));
        }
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
                .child(
                    look::line(title, ty::SECTION, t.c.ink)
                        .role("heading")
                        .level(2),
                )
                .child(
                    text(jobs.len().to_string())
                        .font(ty::FIGURE)
                        .color(t.c.hint),
                ),
        )
        .child(rows)
}

fn entry(job: &Job, score: Option<&Score>, s: &State, t: &Look) -> El {
    let id = job.id.clone();
    let (tone, i, words) = standing(s, job, score);
    let last = job
        .history
        .last()
        .map(|h| look::short_date(&h.date))
        .or_else(|| (!job.added.is_empty()).then(|| look::short_date(&job.added)));
    let scored = score
        .filter(|sc| sc.error.is_none() && job.status == "scored" && s.run_for(&job.id).is_none());
    let company = if job.company.is_empty() {
        None
    } else {
        Some(job.company.clone())
    };
    let meta = row()
        .w_full()
        .gap(space::M)
        .center_y()
        .children(company.map(|c| look::line(c, ty::META, t.c.ink_2)))
        .children(last.map(|d| {
            look::with_icon(
                &icons::CALENDAR,
                format!("Updated {d}"),
                ty::META,
                t.c.ink_2,
                t.c.hint,
            )
        }))
        .child(source(job, t));
    let employer = if job.company.is_empty() {
        job_name(job)
    } else {
        job.company.clone()
    };
    look::list_row(false, t)
        .key(format!("app-{}", job.id))
        .role("button")
        .label(format!("{}. Open it in Jobs.", job_name(job)))
        .px(space::M)
        .py(space::M)
        .gap(space::M)
        .center_y()
        .child(look::employer_logo(
            &employer,
            s.logos.get(&job.id),
            32.0,
            t,
        ))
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

/// Search through every job's files: what was sent, the letter, the CV, the posting.
fn search_box(s: &State, t: &Look) -> El {
    col().key("search").w_full().child(
        look::input(
            &s.search_query,
            "Search your applications",
            "Search what you sent, your letters and the postings",
            On::Canvas,
        )
        .leading(&icons::SEARCH)
        .build_live(
            |s: &mut State| &mut s.search_query,
            // Searches as the person types, once the text has changed: the files are small and few.
            Box::new(|s: &mut State, _: &mut Tx| state::search(s)),
            Some(Box::new(|s: &mut State, _: &mut Tx| state::search(s))),
            t,
        ),
    )
}

/// The jobs whose files hold every word: the job, which file matched, and the words around it.
fn results(s: &State, t: &Look) -> El {
    // Only hits whose job is still listed, so the count and the rows agree.
    let hits: Vec<(&Job, &SearchHit)> = s
        .search_hits
        .iter()
        .filter_map(|hit| {
            s.jobs
                .iter()
                .find(|(job, _)| job.id == hit.job_id)
                .map(|(job, _)| (job, hit))
        })
        .collect();
    let title = match hits.len() {
        0 => "Nothing matches".to_owned(),
        1 => "1 job matches".to_owned(),
        n => format!("{n} jobs match"),
    };
    let mut rows = col().w_full();
    for (i, (job, hit)) in hits.into_iter().enumerate() {
        if i > 0 {
            rows = rows.child(look::rule(t).mx(space::M));
        }
        rows = rows.child(hit_row(s, job, hit, t));
    }
    col()
        .key("search-results")
        .w_full()
        .gap(space::S)
        .child(
            row().px(space::M).child(
                look::line(title, ty::SECTION, t.c.ink)
                    .role("heading")
                    .level(2),
            ),
        )
        .child(rows)
}

fn hit_row(s: &State, job: &Job, hit: &SearchHit, t: &Look) -> El {
    let id = job.id.clone();
    let employer = if job.company.is_empty() {
        job_name(job)
    } else {
        job.company.clone()
    };
    // The snippet in plain ink with the matched words in cobalt and bold.
    let mut spans = row().w_full().flex_wrap();
    let mut at = 0;
    for range in &hit.matches {
        if range.start < at || range.end > hit.snippet.len() {
            continue;
        }
        spans = spans.children(plain_words(&hit.snippet[at..range.start], t));
        spans = spans.child(
            text(hit.snippet[range.clone()].to_owned())
                .font(ty::META_STRONG)
                .color(t.c.accent),
        );
        at = range.end;
    }
    spans = spans.children(plain_words(&hit.snippet[at..], t));
    look::list_row(false, t)
        .key(format!("hit-{}", job.id))
        .role("button")
        .label(format!(
            "{}, found in {}. Open it in Jobs.",
            job_name(job),
            hit.file
        ))
        .px(space::M)
        .py(space::M)
        .gap(space::M)
        .items_start()
        .child(look::employer_logo(
            &employer,
            s.logos.get(&job.id),
            32.0,
            t,
        ))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(4.0)
                .child(look::line(job_name(job), ty::BODY_STRONG, t.c.ink).w_full())
                .child(look::line(
                    format!("{} · found in {}", employer, hit.file),
                    ty::META,
                    t.c.ink_2,
                ))
                .child(spans),
        )
        .on_press(move |s: &mut State| s.open_job(&id))
}

/// Text between matches, one element per word so the line can wrap.
fn plain_words(part: &str, t: &Look) -> Vec<El> {
    let mut out = Vec::new();
    let mut rest = part;
    while !rest.is_empty() {
        // Keep each word with the space after it, so spacing survives wrapping.
        let end = rest.find(' ').map_or(rest.len(), |i| i + 1);
        out.push(text(rest[..end].to_owned()).font(ty::META).color(t.c.ink_2));
        rest = &rest[end..];
    }
    out
}

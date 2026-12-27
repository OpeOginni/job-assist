//! Applications: the jobs the person is applying to (CV and letter ready, or later), grouped by
//! where each stands, and a search through everything the app keeps about every job.

use chrono::NaiveDate;
use rune::{Align, El, Side, Tx, col, row, text};

use super::icons;
use super::jobs::{busy, job_name, standing};
use super::look::{self, Look, On, READ_W, space, ty};
use super::notices;
use crate::state::{self, Screen, State};
use crate::store::{self, Job, Score, SearchHit, Status};

/// The first group: filled forms to review, and any job with a question waiting.
const NEEDS_YOU: &str = "Needs you";

/// After this many days a sent application with no news says "no reply yet".
const NO_REPLY_DAYS: i64 = 14;

/// The groups, in the order an application moves through them. Only jobs with one of these
/// statuses are applications; the rest stay in Jobs.
const GROUPS: &[(&str, &[Status])] = &[
    (NEEDS_YOU, &[]),
    // A filled form that waits for the person is under the first group; this is one being sent
    // or filled again.
    ("In progress", &[Status::Filled]),
    ("CV and letter ready", &[Status::Ready]),
    ("Sent", &[Status::Sent, Status::Applied]),
    ("Interview", &[Status::Interview]),
    ("Offer", &[Status::Offer]),
    ("Rejected", &[Status::Rejected]),
    ("Not for me", &[Status::NotForMe]),
];

pub fn page(s: &State, t: &Look) -> El {
    let mut content = col()
        .key("applications")
        .w_full()
        .max_w(READ_W)
        .self_center()
        .pl(space::XL)
        .pr(space::XL)
        .pt(space::L)
        .pb(space::XL)
        .gap(space::L)
        .children(notices(s, t));

    if !s.search_query.text.trim().is_empty() {
        content = content.child(results(s, t));
    }
    let groups = groups(s);
    if groups.is_empty() {
        content = content.child(look::empty_state(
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
        .child(
            look::top_bar("applications-top", t).child(look::bar_column().child(search_box(s, t))),
        )
        .child(look::scroll_area("applications-scroll", content, t))
        .children(update_menu(s, t))
}

type Entry<'a> = (&'a Job, Option<&'a Score>);

fn groups(s: &State) -> Vec<(String, Vec<Entry<'_>>)> {
    let mut out: Vec<(String, Vec<Entry>)> = GROUPS
        .iter()
        .map(|(title, _)| (title.to_string(), Vec::new()))
        .collect();
    for (job, score) in &s.jobs {
        let at = if s.needs_person(job) {
            Some(0)
        } else if s.apply_running(&job.id)
            || s.apply_queued(&job.id)
            || (job.status == Status::Ready && s.run_for(&job.id).is_some())
        {
            Some(1)
        } else {
            GROUPS
                .iter()
                .position(|(_, statuses)| statuses.contains(&job.status))
        };
        if let Some(i) = at {
            out[i].1.push((job, score.as_ref()));
        }
    }
    out.retain(|(_, jobs)| !jobs.is_empty());
    out
}

/// Rows whose words line up with the title over them: their hover fill reaches out either side.
fn flush() -> El {
    col().mx(-space::M)
}

/// The hairline between two [`flush`] rows, as wide as their words.
fn between(t: &Look) -> El {
    col().w_full().px(space::M).child(look::rule(t))
}

/// A group: its title and count, then plain rows on the paper with hairlines between them.
fn group(title: &str, jobs: &[Entry], s: &State, t: &Look) -> El {
    let mut rows = flush();
    for (i, (job, score)) in jobs.iter().enumerate() {
        if i > 0 {
            rows = rows.child(between(t));
        }
        rows = rows.child(entry(job, *score, s, t));
    }
    col()
        .key(format!("group-{title}"))
        .w_full()
        .gap(space::S)
        .child(
            row()
                .gap(space::S)
                .center_y()
                .child(
                    look::line(title, ty::SECTION, t.c.ink)
                        .role("heading")
                        .level(2),
                )
                .child(if title == NEEDS_YOU {
                    look::need_count(jobs.len(), t)
                } else {
                    text(jobs.len().to_string())
                        .font(ty::FIGURE)
                        .color(t.c.hint)
                }),
        )
        .child(rows)
}

fn entry(job: &Job, score: Option<&Score>, s: &State, t: &Look) -> El {
    let id = job.id.clone();
    let (tone, i, words) = standing(s, job, score);
    let meta = look::dotted([job.company.clone(), job.location.clone()]);
    let running = s.run_for(&job.id).is_some() || s.apply_queued(&job.id);
    // The group already says where it stands: only what the group doesn't say goes on the right.
    let end = if s.needs_person(job) || running {
        look::status(tone, busy(s, job), i, &words, t)
    } else {
        let today = NaiveDate::parse_from_str(&store::today(), "%Y-%m-%d").ok();
        look::line(when(job, today), ty::META, t.c.hint)
    };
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
        .child(look::employer_logo(&employer, s.logo(&job.id), 32.0, t))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(1.0)
                .child(look::line(job_name(job), ty::BODY_STRONG, t.c.ink).w_full())
                .children((!meta.is_empty()).then(|| look::line(meta, ty::META, t.c.ink_2))),
        )
        .child(end.max_w(220.0))
        // Not while the assistant works on it: what it is doing decides where it stands.
        .children((!running).then(|| update_button(job, s, t)))
        .on_press(move |s: &mut State| s.open_job(&id))
}

/// What a row's date means: "Sent 7 Dec", with "no reply yet" once a sent application has waited
/// about two weeks.
fn when(job: &Job, today: Option<NaiveDate>) -> String {
    // The day it moved to where it stands, else its last change, else the day it was added.
    let date = job
        .history
        .iter()
        .rev()
        .find(|h| h.status == job.status.as_str())
        .or(job.history.last())
        .map_or(job.added.as_str(), |h| h.date.as_str());
    let date = date.get(..10).unwrap_or(date);
    if date.is_empty() {
        return String::new();
    }
    let what = match job.status {
        Status::Ready => "Ready",
        Status::Filled => "Filled",
        Status::Sent | Status::Applied => "Sent",
        Status::Interview | Status::Offer | Status::Rejected => "Heard back",
        Status::NotForMe => "Set aside",
        _ => "Added",
    };
    let waited = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .ok()
        .zip(today)
        .map_or(0, |(day, today)| (today - day).num_days());
    let day = look::short_date(date);
    match job.status {
        Status::Sent | Status::Applied if waited >= NO_REPLY_DAYS => {
            format!("{what} {day} · no reply yet")
        }
        _ => format!("{what} {day}"),
    }
}

/// A quiet "Update" on a row, for a reply that came: it opens [`update_menu`].
fn update_button(job: &Job, s: &State, t: &Look) -> El {
    let id = job.id.clone();
    let open = s.apps_menu.as_deref() == Some(id.as_str());
    look::secondary("Update", On::Canvas)
        .icon_end(&icons::CHEVRON_DOWN)
        .small()
        .build(t)
        .key(format!("update-{}", job.id))
        .self_center()
        .label(format!("Update where {} stands", job_name(job)))
        .expanded(open)
        .on_press(move |s: &mut State| s.apps_menu = (!open).then(|| id.clone()))
}

/// Where an application stands now, set from its row and kept in its history.
fn update_menu(s: &State, t: &Look) -> Option<El> {
    let id = s.apps_menu.as_deref()?;
    let (job, _) = s.jobs.iter().find(|(job, _)| job.id == id)?;
    // A form the app sent counts as applied.
    let now = match job.status {
        Status::Sent => Status::Applied,
        status => status,
    };
    let items = Status::HAND.iter().map(|&(status, words)| {
        let id = job.id.clone();
        look::menu_item(None, words, now == status, t)
            .key(format!("update-to-{}", status.as_str()))
            .on_press(move |s: &mut State| state::set_status(s, &id, status))
    });
    Some(
        look::menu(200.0, t)
            .key("update-menu")
            .role("menu")
            .label(format!("Where {} stands", job_name(job)))
            .anchored(format!("update-{id}"), Side::Bottom, Align::End, 6.0)
            .modal(true, |s: &mut State| s.apps_menu = None)
            .child(look::menu_heading("Where it stands", t))
            .children(items),
    )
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
    let mut rows = flush();
    for (i, (job, hit)) in hits.into_iter().enumerate() {
        if i > 0 {
            rows = rows.child(between(t));
        }
        rows = rows.child(hit_row(s, job, hit, t));
    }
    col()
        .key("search-results")
        .w_full()
        .gap(space::S)
        .child(
            row().child(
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
        .child(look::employer_logo(&employer, s.logo(&job.id), 32.0, t))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::Paths;
    use crate::state::Run;

    /// The first group and the sidebar's number count the same jobs: a form being sent is not
    /// waiting for the person.
    #[test]
    fn needs_you_agrees_with_the_sidebar() {
        let root = std::env::temp_dir().join(format!("jsa-apps-{}", uuid::Uuid::new_v4().simple()));
        let mut s = State::open(Paths::under(root.join("data"), root), None);
        let job = Job {
            id: "j1".into(),
            status: Status::Filled,
            ..Job::default()
        };
        s.jobs = vec![(job, None)];
        let titles = |s: &State| -> Vec<String> { groups(s).into_iter().map(|g| g.0).collect() };
        assert_eq!(titles(&s), [NEEDS_YOU]);
        s.per_job_mut("j1").run = Some(Run::new("Sending"));
        assert_eq!(titles(&s), ["In progress"]);
        s.jobs[0].0.status = Status::Ready;
        s.per_job_mut("j1").run = None;
        s.per_job_mut("j1").pending_form = Some("https://example.org/apply".into());
        assert_eq!(titles(&s), [NEEDS_YOU]);
    }

    /// Each row's date says what happened on it, and a sent one that waited two weeks says so.
    #[test]
    fn dates_say_what_they_mean() {
        let day = |d: &str| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok();
        let job = |status: Status, date: &str| Job {
            status,
            added: "2026-12-01".into(),
            history: vec![crate::store::HistoryEntry {
                date: date.into(),
                status: status.as_str().into(),
                note: String::new(),
            }],
            ..Job::default()
        };
        let today = day("2026-12-24");
        assert_eq!(
            when(&job(Status::Ready, "2026-12-07"), today),
            "Ready 7 Dec"
        );
        assert_eq!(
            when(&job(Status::Applied, "2026-12-11"), today),
            "Sent 11 Dec"
        );
        assert_eq!(
            when(&job(Status::Sent, "2026-12-10"), today),
            "Sent 10 Dec · no reply yet"
        );
        assert_eq!(
            when(&job(Status::Interview, "2026-12-01"), today),
            "Heard back 1 Dec"
        );
        // With no history, the day it was added.
        let added = Job {
            status: Status::Ready,
            added: "2026-12-01".into(),
            ..Job::default()
        };
        assert_eq!(when(&added, today), "Ready 1 Dec");
    }

    /// "Update" on a row opens its menu without opening the job, and a pick is kept.
    #[test]
    fn a_reply_is_recorded_from_the_row() {
        let root = std::env::temp_dir().join(format!("jsa-apps-{}", uuid::Uuid::new_v4().simple()));
        let paths = Paths::under(root.join("data"), root.clone());
        paths.ensure().unwrap();
        let mut s = State::open(paths, None);
        let found = super::super::scenes::SCENES
            .iter()
            .find(|(name, _)| *name == "applications");
        found.unwrap().1(&mut s);
        let sent = s.jobs.iter().find(|(j, _)| j.id == "s1").unwrap().0.clone();
        s.paths.save_job(&sent).unwrap();
        let mut rt = rune::Runtime::new(
            s,
            super::super::view,
            (1040.0, 690.0),
            rune::Env::new(false, 2.0),
        );
        rt.frame(1.0);
        let click = |rt: &mut rune::Runtime<State>, key: &str| {
            let found = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key));
            let r = found
                .unwrap_or_else(|| panic!("{key} is not on screen"))
                .rect;
            let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            for _ in 0..3 {
                rt.frame(0.016);
            }
        };
        click(&mut rt, "update-s1");
        assert_eq!(rt.state.apps_menu.as_deref(), Some("s1"));
        assert!(rt.state.selected.is_none(), "the job stays closed");
        click(&mut rt, "update-to-interview");
        assert!(rt.state.apps_menu.is_none());
        assert_eq!(
            rt.state.paths.load_job("s1").unwrap().status,
            Status::Interview
        );
        assert_eq!(rt.state.screen, Screen::Applications);
        let _ = std::fs::remove_dir_all(root);
    }
}

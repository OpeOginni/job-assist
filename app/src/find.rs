//! Finding jobs: the boards of the employers the person follows, then the job sites in their own
//! browser (DECISIONS.md, section 1a). Everything here blocks; `state.rs` runs it on a thread.

use std::collections::HashSet;
use std::sync::{Condvar, Mutex};

use rune::AppHandle;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::browse::{self, BrowseStatus};
use crate::opencode::{Client, ModelRef};
use crate::paths::Paths;
use crate::state::{self, State};
use crate::store::{self, HistoryEntry, Job, Profile, Status, read_json, write_json};

/// How many new jobs are scored after a run; the rest wait for the person's "Check this job".
const SCORE_AT_ONCE: usize = 5;
/// Postings whose text is read one by one per run (Greenhouse and SmartRecruiters list them
/// without it), with a pause between: the rest wait for the next run.
const FULL_TEXTS_PER_RUN: usize = 25;
#[cfg(not(test))]
const FULL_TEXT_PAUSE: std::time::Duration = std::time::Duration::from_millis(500);
#[cfg(test)]
const FULL_TEXT_PAUSE: std::time::Duration = std::time::Duration::ZERO;
/// How many boards are fetched at once.
const FETCH_TOGETHER: usize = 4;

/// One browser search at a time: searches and single reads wait for each other. Inside a search,
/// up to [`MISSIONS_AT_ONCE`] missions run together.
static BROWSER: Mutex<()> = Mutex::new(());
/// How many missions of one search look in the browser at the same time.
const MISSIONS_AT_ONCE: usize = 3;
/// How many missions one search may have.
pub const MAX_MISSIONS: usize = 5;

/// Job sites the app knows by name: (id, name, host). Any other site is named by its host. The
/// profile's `sites` are the links of results pages the person saved.
pub const SITES: &[(&str, &str, &str)] = &[
    ("linkedin", "LinkedIn", "linkedin.com"),
    ("indeed", "Indeed", "indeed.com"),
    ("google", "Google", "google.com"),
];

/// Preserve filters on custom search pages, including case-sensitive query values.
pub fn site_named(site: &str) -> Option<String> {
    if site.contains("://") {
        return match known_site(site) {
            Some(id) => Some(id.to_owned()),
            None => watchable(site).then(|| site.trim().to_owned()),
        };
    }
    let site = site.trim().to_ascii_lowercase();
    if site.is_empty() {
        return None;
    }
    let link = if site.contains('.') {
        format!("https://{site}")
    } else {
        format!("https://{}.com", site.replace(' ', ""))
    };
    match site_of(&link) {
        Some((id, _, _)) => Some((*id).to_owned()),
        None => page_host(&link).filter(|_| watchable(&link)),
    }
}

/// The site of a saved results page: the link's host without `www.`, when it is an https link.
pub fn page_host(link: &str) -> Option<String> {
    let url = url::Url::parse(link.trim())
        .ok()
        .filter(|u| u.scheme() == "https")?;
    let host = url.host_str()?.to_ascii_lowercase();
    Some(host.strip_prefix("www.").unwrap_or(&host).to_owned())
}

/// A site's name for the person, by its id in [`SITES`] or its host; any other host as it is.
fn site_name(id: &str) -> &str {
    SITES
        .iter()
        .find(|(s, _, host)| *s == id || *host == id)
        .map_or(id, |(_, name, _)| name)
}

/// The site a link is on, when it is one of [`SITES`].
pub fn site_of(url: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    let host = url::Url::parse(url)
        .ok()?
        .host_str()?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let linkedin = ["linkedin.com", "lnkd.in", "licdn.com"]
        .iter()
        .any(|h| host == *h || host.ends_with(&format!(".{h}")));
    // Indeed on any country's host (uk.indeed.com, indeed.co.uk, indeed.de) and Google on any
    // google.<tld>, as the browser gate leaves them closed.
    let site = crate::logo::registrable_domain(&host);
    let id = match site.split('.').next() {
        _ if linkedin => "linkedin",
        Some("indeed") => "indeed",
        Some("google") if host == site || host == format!("www.{site}") => "google",
        _ => return None,
    };
    SITES.iter().find(|(s, _, _)| *s == id)
}

/// The id in [`SITES`] of a site given by id, host or link.
fn known_site(site: &str) -> Option<&'static str> {
    let site = site.trim().to_ascii_lowercase();
    if let Some((id, _, _)) = SITES.iter().find(|(id, _, _)| *id == site) {
        return Some(id);
    }
    let link = match site.contains("://") {
        true => site,
        false => format!("https://{site}"),
    };
    site_of(&link).map(|(id, _, _)| *id)
}

/// The name of a site the app never opens (LinkedIn, Indeed, Google's results), by id, host or link.
pub fn never_opened(site: &str) -> Option<&'static str> {
    let id = known_site(site)?;
    SITES
        .iter()
        .find(|(s, _, _)| *s == id)
        .map(|(_, name, _)| *name)
}

fn public_page(link: &str) -> bool {
    url::Url::parse(link).is_ok_and(|u| {
        u.scheme() == "https"
            && u.username().is_empty()
            && u.password().is_none()
            && u.domain()
                .and_then(|d| d.rsplit_once('.'))
                .is_some_and(|(host, suffix)| {
                    !host.is_empty()
                        && !matches!(
                            suffix,
                            "" | "local" | "internal" | "localhost" | "lan" | "home" | "arpa"
                        )
                })
    })
}

pub fn watchable(link: &str) -> bool {
    public_page(link) && never_opened(link).is_none()
}

pub fn needs_source(site: &str) -> bool {
    matches!(known_site(site), Some("linkedin" | "indeed"))
}

fn ats_name(ats: &str) -> &str {
    match ats {
        "greenhouse" => "Greenhouse",
        "lever" => "Lever",
        "ashby" => "Ashby",
        "workable" => "Workable",
        "smartrecruiters" => "SmartRecruiters",
        "recruitee" => "Recruitee",
        other => other,
    }
}

/// The whole run behind "Find jobs" and the daily run: feeds, then job sites, then scoring the
/// newest few. `extra` is added to the job-site prompt (tests use it to keep searches small).
pub fn run(handle: AppHandle<State>, client: Client, model: ModelRef, paths: Paths, extra: String) {
    let mut profile = paths.load_profile();
    let missions = usual_missions(&profile, &profile.all_titles(), &profile.locations);
    let progress = |words: String| handle.update(move |s, _| s.find_progress = words);
    let mut known = Known::load(&paths);

    let returning = new_employers(std::mem::take(&mut known.pinned), &profile.companies, &[]);
    profile
        .companies
        .extend(returning.into_iter().take(EMPLOYER_JOBS));
    let (mut added, mut notes, mut ran) = query_boards(
        &paths,
        &profile_query(&profile),
        &mut known,
        &|c| jsa_feeds::find_boards(c),
        &jsa_feeds::fetch_board,
        &full_posting,
        &progress,
    );
    let feed_notes = notes.clone();
    handle.update(move |s, _| {
        s.find_notes = feed_notes;
        s.reload_found();
    });

    let (more, site_notes, sites_ran) = from_sites(
        &client, &model, &paths, &profile, &missions, &mut known, &extra, None, &progress,
    );
    added.extend(more);
    notes.extend(site_notes);
    ran |= sites_ran;
    record_run(&paths, ran);
    let count = added.len();
    handle.update(move |s, _| {
        s.find_notes = notes;
        s.find_found = Some(count);
        s.find_progress = String::new();
        s.reload_found();
    });
    let ids: Vec<String> = added
        .iter()
        .filter(|job| job.status != Status::Unreadable)
        .take(SCORE_AT_ONCE)
        .map(|job| job.id.clone())
        .collect();
    state::score_jobs(&handle, &client, &paths, &model, &ids, &|_| {});
    handle.update(|s, _| s.finding = false);
}

/// The results pages the person saved, on sites that may be searched every day.
fn saved_pages(profile: &Profile) -> Vec<String> {
    profile
        .sites
        .iter()
        .filter(|s| watchable(s))
        .cloned()
        .collect()
}

/// Give research the first slots even when the person has saved several results pages.
pub fn usual_missions(profile: &Profile, roles: &[String], places: &[String]) -> Vec<Mission> {
    let mut missions = research_missions(roles, places);
    missions.extend(site_missions(&saved_pages(profile)));
    missions
}

/// One mission per site: a search on a job site the app knows by name or by host, or a read of a
/// results page the person saved.
pub fn site_missions(sites: &[String]) -> Vec<Mission> {
    sites
        .iter()
        .map(|site| Mission {
            brief: match page_host(site) {
                Some(host) => format!("Read the saved search page {site} (site \"{host}\")."),
                None => format!("Look for jobs on {}.", site_name(site)),
            },
            sites: vec![site.clone()],
        })
        .collect()
}

/// Looking the thorough way, through web search and employers' own sites: who hires for this work
/// around here, and which jobs are open now, each read where the employer posted it.
fn research_missions(roles: &[String], places: &[String]) -> Vec<Mission> {
    if roles.is_empty() {
        return Vec::new();
    }
    let roles = and_list(roles);
    let places = match places.is_empty() {
        true => String::new(),
        false => format!(" in {}", and_list(places)),
    };
    [
        format!(
            "Find who hires for {roles}{places}. Identify organisations and teams doing this work \
             beyond the employers already followed. Check their own vacancies and careers pages."
        ),
        format!(
            "Find open vacancies for {roles}{places}. Search by duties, specialist terms and local \
             job titles on hiring sites and in field-specific sources. Follow leads to the original posting."
        ),
    ]
    .into_iter()
    .map(|brief| Mission {
        brief,
        sites: Vec::new(),
    })
    .collect()
}

/// "Find jobs" as a search: every posting at the followed employers that fits the roles, places,
/// level and things to avoid.
fn profile_query(profile: &Profile) -> SearchQuery {
    SearchQuery {
        limit: usize::MAX,
        roles: profile.all_titles(),
        keywords: Vec::new(),
        locations: profile.locations.clone(),
        companies: profile.companies.clone(),
        seniority: profile.seniority.clone(),
        avoid: profile.avoid.clone(),
        instructions: String::new(),
        use_sites: false,
        sites: Vec::new(),
        missions: Vec::new(),
    }
}

/// Notes the day in `found.json` once some source was read, so a run with no connection is
/// tried again on the next start.
fn record_run(paths: &Paths, ran: bool) {
    if ran {
        let _ = write_json(
            &paths.app_file("found.json"),
            &json!({ "last": store::today() }),
        );
    }
}

/// Whether the daily run is due: not yet run today, and the profile says what to look for.
pub fn due(paths: &Paths) -> bool {
    let profile = paths.load_profile();
    let last = read_json::<Value>(&paths.app_file("found.json"))
        .ok()
        .and_then(|v| v["last"].as_str().map(str::to_owned))
        .unwrap_or_default();
    last < store::today() && !profile.target_roles.is_empty()
}

/// Saved jobs and links already seen, updated as each search finds more.
pub struct Known {
    keys: HashSet<String>,
    leads: Vec<Job>,
    pinned: Vec<String>,
    have: Vec<(String, String, String)>,
    /// Links of the jobs there are and of postings added before, for the job-site search to skip.
    urls: Vec<String>,
}

impl Known {
    pub fn load(paths: &Paths) -> Known {
        let jobs = paths.load_jobs();
        let seen = paths.load_seen();
        let mut urls: Vec<String> = jobs.iter().map(|(job, _)| job.url.clone()).collect();
        for key in seen.iter().filter(|k| k.starts_with("http")) {
            if !urls.contains(key) {
                urls.push(key.clone());
            }
        }
        Known {
            leads: jobs
                .iter()
                .filter(|(j, _)| {
                    j.status == Status::Unreadable
                        && j.description.trim().is_empty()
                        && needs_source(&j.url)
                })
                .map(|(j, _)| j.clone())
                .collect(),
            pinned: jobs
                .iter()
                .filter(|(job, _)| job.pinned && job.status != Status::NotForMe)
                .map(|(job, _)| job.company.clone())
                .collect(),
            keys: jobs
                .iter()
                .map(|(job, _)| jsa_feeds::dedupe_key(&job.url))
                .chain(seen)
                .collect(),
            have: jobs
                .into_iter()
                .filter(|(job, _)| job.status != Status::Unreadable)
                .map(|(job, _)| (job.title, job.company, job.location))
                .collect(),
            urls,
        }
    }

    /// A posting not added before. It counts as added for the rest of the run.
    fn new_posting(&mut self, url: &str) -> bool {
        self.keys.insert(jsa_feeds::dedupe_key(url))
    }

    fn new_job(&mut self, title: &str, company: &str, location: &str) -> bool {
        if self
            .have
            .iter()
            .any(|(t, c, l)| same_job(t, c, title, company) && compatible_place(l, location))
        {
            return false;
        }
        self.have
            .push((title.to_owned(), company.to_owned(), location.to_owned()));
        true
    }
}

/// The posting with its text. Some employers' Greenhouse links point at their own careers page
/// (`?gh_jid=`), which the feed crate does not read: the board's own address is tried then.
fn full_posting(posting: &jsa_feeds::Posting) -> Option<jsa_feeds::Posting> {
    if let Ok(Some(full)) = jsa_feeds::posting_from_url(&posting.url) {
        return Some(full);
    }
    if posting.ats != "greenhouse" {
        return None;
    }
    jsa_feeds::posting_from_url(&format!(
        "https://job-boards.greenhouse.io/{}/jobs/{}",
        posting.board, posting.id
    ))
    .ok()
    .flatten()
}

/// Saves new postings as `found` jobs and marks them seen, so a deleted one is not found again.
fn save_found(paths: &Paths, known: &mut Known, jobs: Vec<Job>) -> (Vec<Job>, Vec<String>) {
    let (mut saved, mut notes) = (Vec::new(), Vec::new());
    let mut resolved = Vec::new();
    for mut job in jobs {
        let matches = |lead: &&Job| {
            !lower_tokens(&lead.title).is_empty()
                && same_employer(&lead.company, &job.company)
                && lower_tokens(&lead.title) == lower_tokens(&job.title)
                && (lead.location.trim().is_empty()
                    || (!job.location.trim().is_empty()
                        && compatible_place(&lead.location, &job.location)))
        };
        let mut leads = known.leads.iter().filter(matches);
        if let Some(lead) = leads.next()
            && leads.next().is_none()
        {
            if needs_source(&job.url) || job.description.trim().is_empty() {
                continue;
            }
            let mut updated = false;
            let result = paths.update_job(&lead.id, |current| {
                if current.status != Status::Unreadable
                    || !current.description.trim().is_empty()
                    || current.url != lead.url
                {
                    return;
                }
                current.description = job.description;
                current.apply_url = if job.apply_url.is_empty() {
                    job.url.clone()
                } else {
                    job.apply_url
                };
                current.location = job.location;
                current.status = Status::Found;
                current.history.push(HistoryEntry {
                    date: store::today(),
                    status: Status::Found.as_str().into(),
                    note: format!("Found the full posting at {}", job.url),
                });
                updated = true;
            });
            match result {
                Ok(current) if updated => {
                    known.leads.retain(|l| l.id != current.id);
                    if let Err(e) = paths.write_posting(&current) {
                        notes.push(e);
                    }
                    resolved.push(job.url);
                    saved.push(current);
                }
                Err(e) => notes.push(e),
                _ => {}
            }
            continue;
        }
        job.id = paths.new_job_id(&job.company, &job.title);
        job.status = if job.description.is_empty() && needs_source(&job.url) {
            Status::Unreadable
        } else {
            Status::Found
        };
        job.added = store::today();
        job.history.push(HistoryEntry {
            date: store::today(),
            status: job.status.as_str().into(),
            note: format!("Found on {}", job.source),
        });
        match paths.save_job(&job).and_then(|_| paths.write_posting(&job)) {
            Ok(()) => saved.push(job),
            Err(e) => notes.push(format!("A job could not be saved: {e}")),
        }
    }
    if let Err(e) = paths.mark_seen(
        saved
            .iter()
            .map(|job| job.url.as_str())
            .chain(resolved.iter().map(String::as_str)),
    ) {
        eprintln!("Could not note the jobs as seen: {e}");
    }
    (saved, notes)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct BrowseFound {
    postings: Vec<SitePosting>,
    original: Option<SitePosting>,
    blocked: Vec<Blocked>,
    /// Employers it came across that hire for this kind of work: the app checks their boards.
    employers: Vec<String>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct SitePosting {
    site: String,
    url: String,
    company: String,
    title: String,
    location: String,
    description: String,
    logo_url: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Blocked {
    site: String,
}

/// Why the job sites cannot be searched now, in words for the person.
fn browser_missing(status: &BrowseStatus) -> Option<&'static str> {
    match status {
        BrowseStatus::Connected => None,
        BrowseStatus::Missing => {
            Some("We skipped the job sites: the browser helper is missing from this install.")
        }
        BrowseStatus::NotConnected { paired: true } => Some(
            "We skipped the job sites: Chrome is closed, or its extension is turned off. Open Chrome, then try again.",
        ),
        BrowseStatus::NotConnected { paired: false } => Some(
            "We skipped the job sites: the browser extension is not connected. Press Connect Chrome above, then try again.",
        ),
    }
}

/// Runs the missions in the person's browser with the `finder` agent, up to [`MISSIONS_AT_ONCE`]
/// together and never two on the same site, and saves what they found as `found` jobs. Returns
/// the jobs, one line per site that stopped the search, and whether the search ran. With `query`,
/// this is the Assistant's search; without, the daily run.
#[allow(clippy::too_many_arguments)]
pub fn from_sites(
    client: &Client,
    model: &ModelRef,
    paths: &Paths,
    profile: &Profile,
    missions: &[Mission],
    known: &mut Known,
    extra: &str,
    query: Option<&SearchQuery>,
    progress: &dyn Fn(String),
) -> (Vec<Job>, Vec<Note>, bool) {
    if missions.is_empty() {
        return (Vec::new(), Vec::new(), false);
    }
    if let Some(why) = browser_missing(&browse::status()) {
        return (Vec::new(), vec![why.into()], false);
    }
    let hosts: Vec<Vec<String>> = missions.iter().map(Mission::hosts).collect();
    let mut names: Vec<String> = Vec::new();
    for host in hosts.iter().flatten() {
        let name = site_name(host).to_owned();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if hosts.iter().any(Vec::is_empty) {
        names.push("employers' own sites".to_owned());
    }
    let names = and_list(&names);
    progress(format!("Looking on {names} in your browser."));
    let _one_at_a_time = BROWSER.lock().unwrap_or_else(|e| e.into_inner());
    let _ = write_json(&paths.app_file("known-jobs.json"), &known.urls);
    let results = run_together(&hosts, MISSIONS_AT_ONCE, &|i| {
        let file = format!("browse-found-{}.json", i + 1);
        let mut prompt = vec![
            missions[i].brief.trim().to_owned(),
            match hosts[i].is_empty() {
                true => "Start from web search.".to_owned(),
                false => format!("Start from {}.", and_list(&hosts[i])),
            },
        ];
        for site in &missions[i].sites {
            if needs_source(site) {
                prompt.push(format!(
                    "Use web search for leads on {site} and check the employer's site."
                ));
            } else if watchable(site) {
                prompt.push(format!("Use this exact search page: {site}"));
            }
        }
        if !extra.trim().is_empty() {
            prompt.push(extra.trim().to_owned());
        }
        prompt.push(format!("Write what you find to `App files/{file}`."));
        browse_session(client, model, paths, &prompt.join(" "), &hosts[i], &file)
    });

    let mut postings = Vec::new();
    let mut notes: Vec<Note> = Vec::new();
    let mut employers: Vec<String> = Vec::new();
    let mut ran = false;
    for (result, hosts) in results.into_iter().zip(&hosts) {
        match result {
            Ok(found) => {
                ran = true;
                notes.extend(found.blocked.iter().map(blocked_note));
                postings.extend(found.postings);
                employers.extend(found.employers);
            }
            Err(e) => {
                let names: Vec<String> = hosts.iter().map(|h| site_name(h).to_owned()).collect();
                notes.push(
                    match names.is_empty() {
                        true => format!("One search of employers' own sites did not finish: {e}"),
                        false => format!("The search on {} did not finish: {e}", and_list(&names)),
                    }
                    .into(),
                );
            }
        }
    }
    notes.dedup();
    if !ran {
        return (Vec::new(), notes, false);
    }
    let read = postings.len();
    let (leads, postings) = postings.into_iter().partition(|p| needs_source(&p.url));
    let (mut added, more) = save_site_postings(paths, profile, known, postings, query);
    notes.extend(more.into_iter().map(Note::from));
    let q = query.cloned().unwrap_or_else(|| profile_query(profile));
    let companies = new_employers(employers, &profile.companies, &q.companies);
    if !companies.is_empty() && !client.stopped() {
        let mut q = SearchQuery {
            companies,
            limit: q.limit.min(EMPLOYER_JOBS),
            ..q
        };
        let _ = cap_companies(&mut q);
        let (more, _, _) = query_boards(
            paths,
            &q,
            known,
            &|c| jsa_feeds::find_boards(c),
            &|board| match client.stopped() {
                true => Err("stopped".into()),
                false => jsa_feeds::fetch_board(board),
            },
            &full_posting,
            progress,
        );
        added.extend(more);
    }
    // Let full postings win over links that still need the person's help.
    let (saved, problems) = save_site_postings(paths, profile, known, leads, query);
    notes.extend(problems.into_iter().map(Note::from));
    added.extend(saved);
    if added.is_empty() && notes.is_empty() {
        notes.push(Note::from(match read {
            0 => format!(
                "We looked on {names} in your browser and saw no jobs like that from the last month."
            ),
            1 => format!("We read 1 job on {names}, and you have it already."),
            n => {
                format!("We read {n} jobs on {names}, and you have them already.")
            }
        }));
    }
    (added, notes, true)
}

/// A site that would not show jobs without the person, and the page to open to sort it out.
fn blocked_note(b: &Blocked) -> Note {
    let site = b.site.trim();
    let link = match site.contains("://") {
        true => site.to_owned(),
        false => format!("https://{site}"),
    };
    if let Some(name) = never_opened(&link) {
        return format!(
            "The app doesn't open {name}. It looks for the same jobs on employers' own sites."
        )
        .into();
    }
    let name = site_name(&page_host(&link).unwrap_or_else(|| site.to_owned())).to_owned();
    let note = Note {
        text: format!(
            "{name} needs you to sign in or check something in Chrome before it shows jobs."
        ),
        next: Next::Open {
            site: name,
            link: link.clone(),
        },
    };
    // Only a public https page is offered: the site's name comes from what a page said.
    match public_page(&link) {
        true => note,
        false => note.said().into(),
    }
}

/// How many jobs one search adds from the boards of employers it came across.
const EMPLOYER_JOBS: usize = 10;

/// The employers a search came across whose boards the app can read, without the ones it has
/// looked at already.
fn new_employers(found: Vec<String>, followed: &[String], asked: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in found {
        let name = name.trim();
        let mut seen = followed.iter().chain(asked).chain(&out);
        if !seen.any(|c| c.eq_ignore_ascii_case(name)) && !jsa_feeds::find_boards(name).is_empty() {
            out.push(name.to_owned());
        }
    }
    out
}

/// Runs `run` for each of the jobs whose sites are `hosts`, `at_once` at a time, never two with
/// a site in common at the same time. Returns each result in the jobs' order.
fn run_together<T: Send>(
    hosts: &[Vec<String>],
    at_once: usize,
    run: &(dyn Fn(usize) -> T + Sync),
) -> Vec<T> {
    // Which jobs have started, and the sites in use now.
    let board = Mutex::new((vec![false; hosts.len()], Vec::<String>::new()));
    let turn = Condvar::new();
    let results: Mutex<Vec<Option<T>>> = Mutex::new((0..hosts.len()).map(|_| None).collect());
    std::thread::scope(|scope| {
        for _ in 0..at_once.min(hosts.len()) {
            scope.spawn(|| {
                loop {
                    let i = {
                        let mut b = board.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            let (started, busy) = &mut *b;
                            if started.iter().all(|s| *s) {
                                return;
                            }
                            let free = (0..hosts.len()).find(|&i| {
                                !started[i] && !hosts[i].iter().any(|h| busy.contains(h))
                            });
                            if let Some(i) = free {
                                started[i] = true;
                                busy.extend(hosts[i].iter().cloned());
                                break i;
                            }
                            b = turn.wait(b).unwrap_or_else(|e| e.into_inner());
                        }
                    };
                    let out = run(i);
                    results.lock().unwrap_or_else(|e| e.into_inner())[i] = Some(out);
                    let mut b = board.lock().unwrap_or_else(|e| e.into_inner());
                    b.1.retain(|h| !hosts[i].contains(h));
                    drop(b);
                    turn.notify_all();
                }
            });
        }
    });
    results
        .into_inner()
        .unwrap_or_else(|e| e.into_inner())
        .into_iter()
        .map(|r| r.expect("every job ran"))
        .collect()
}

/// The finder already checked the role. Never score a search snippet as a full posting.
fn save_site_postings(
    paths: &Paths,
    profile: &Profile,
    known: &mut Known,
    postings: Vec<SitePosting>,
    query: Option<&SearchQuery>,
) -> (Vec<Job>, Vec<String>) {
    let mut jobs = Vec::new();
    for p in postings {
        if !public_page(&p.url) || p.title.trim().is_empty() || p.company.trim().is_empty() {
            continue;
        }
        let lead = needs_source(&p.url);
        if !lead && p.description.trim().is_empty() {
            continue;
        }
        let fits = query.is_some() || jsa_feeds::seniority_fits(&p.title, &profile.seniority);
        if !fits || !known.new_posting(&p.url) || !known.new_job(&p.title, &p.company, &p.location)
        {
            continue;
        }
        jobs.push(Job {
            company: p.company,
            title: p.title,
            location: p.location,
            description: if lead { String::new() } else { p.description },
            url: p.url,
            source: site_name(&p.site).to_owned(),
            logo_url: p
                .logo_url
                .as_deref()
                .and_then(crate::logo::safe_logo_url)
                .unwrap_or_default(),
            ..Job::default()
        });
    }
    save_found(paths, known, jobs)
}

/// The same job seen elsewhere: the same title, and one company name holding the other as whole
/// words ("Monzo" and "Monzo Bank", not "X" and "Dropbox").
fn same_job(title_a: &str, company_a: &str, title_b: &str, company_b: &str) -> bool {
    title_a.trim().eq_ignore_ascii_case(title_b.trim()) && same_company(company_a, company_b)
}

/// One company name holds the other as whole words, ignoring case.
fn same_company(a: &str, b: &str) -> bool {
    let (a, b) = (lower_tokens(a), lower_tokens(b));
    let (short, long) = if a.len() <= b.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    !short.is_empty() && long.windows(short.len()).any(|w| w == short.as_slice())
}

/// Runs the `finder` agent once with `ja-browse-jobs`, starting from `hosts`, and reads what it
/// wrote to `file` in the app's files. The session is deleted at the end.
fn browse_session(
    client: &Client,
    model: &ModelRef,
    paths: &Paths,
    prompt: &str,
    hosts: &[String],
    file: &str,
) -> Result<BrowseFound, String> {
    let out = paths.app_file(file);
    let _ = std::fs::remove_file(&out);
    let session = client.create_session_as(
        "finder",
        "Look for jobs",
        model,
        json!({ "kind": "find", "hosts": hosts }),
    )?;
    let result = (|| {
        client.prompt(&session, prompt, "ja-browse-jobs")?;
        client.wait(&session)?;
        client.finished(&session)?;
        read_json::<BrowseFound>(&out)
            .map_err(|_| "the assistant did not write down what it found".to_owned())
    })();
    let _ = client.delete_session(&session);
    result
}

/// Keep the original link even when we find the employer's copy.
pub fn read_pasted(
    client: &Client,
    model: &ModelRef,
    paths: &Paths,
    job_id: &str,
) -> Result<(), String> {
    let original = paths.load_job(job_id)?;
    let url = &original.url;
    if !original.description.trim().is_empty() {
        return Ok(());
    }
    let (p, apply_url) = match jsa_feeds::posting_from_url(url) {
        Ok(Some(p)) => (
            SitePosting {
                company: p.company,
                title: p.title,
                location: p.location,
                description: p.description,
                ..SitePosting::default()
            },
            Some(p.apply_url),
        ),
        _ => {
            if !public_page(url) || browse::status() != BrowseStatus::Connected {
                return Ok(());
            }
            if needs_source(url) {
                let what = format!("the job listed at {url}. Use web search to identify it.");
                let known = (!original.title.is_empty() && !original.company.is_empty())
                    .then_some(&original);
                let Some(p) = at_source(client, model, paths, &what, known)? else {
                    return Ok(());
                };
                let from = p.url.clone();
                (p, Some(from))
            } else if never_opened(url).is_none() {
                let Some(host) = page_host(url) else {
                    return Ok(());
                };
                let _one_at_a_time = BROWSER.lock().unwrap_or_else(|e| e.into_inner());
                let found = browse_session(
                    client,
                    model,
                    paths,
                    &format!(
                        "Read the posting at {url}. Write it to `App files/browse-found.json`."
                    ),
                    &[host],
                    "browse-found.json",
                )?;
                let Some(p) = found
                    .postings
                    .into_iter()
                    .find(|p| jsa_feeds::dedupe_key(&p.url) == jsa_feeds::dedupe_key(url))
                else {
                    return Ok(());
                };
                (p, None)
            } else {
                return Ok(());
            }
        }
    };
    let job = paths
        .update_job(job_id, |job| {
            job.company = p.company;
            job.title = p.title;
            job.location = p.location;
            job.description = p.description;
            if job.logo_url.is_empty()
                && let Some(logo_url) = p.logo_url.as_deref().and_then(crate::logo::safe_logo_url)
            {
                job.logo_url = logo_url;
            }
            if let Some(apply_url) = apply_url {
                job.apply_url = apply_url;
            }
        })
        .map_err(|_| "The job was deleted while its posting was read.".to_owned())?;
    paths.write_posting(&job)
}

/// The same job on the employer's own site, or where the employer takes applications. `None` when
/// the finder was not sure.
fn at_source(
    client: &Client,
    model: &ModelRef,
    paths: &Paths,
    what: &str,
    job: Option<&Job>,
) -> Result<Option<SitePosting>, String> {
    let _one_at_a_time = BROWSER.lock().unwrap_or_else(|e| e.into_inner());
    let found = browse_session(
        client,
        model,
        paths,
        &format!(
            "Find at the source: {what} Start from web search. Write it to `App files/browse-found.json`."
        ),
        &[],
        "browse-found.json",
    )?;
    Ok(source_match(found, job))
}

fn compatible_place(a: &str, b: &str) -> bool {
    if a.trim().is_empty() || b.trim().is_empty() {
        return true;
    }
    let (a, b) = (a.trim().to_lowercase(), b.trim().to_lowercase());
    let extends =
        |long: &str, short: &str| long.strip_prefix(short).is_some_and(|s| s.starts_with(','));
    a == b || extends(&a, &b) || extends(&b, &a)
}

fn source_match(found: BrowseFound, job: Option<&Job>) -> Option<SitePosting> {
    let (title, company, location) = if let Some(job) = job {
        (&job.title, &job.company, &job.location)
    } else {
        let original = found.original.as_ref()?;
        (&original.title, &original.company, &original.location)
    };
    let mut postings = found.postings.into_iter();
    let p = postings.next()?;
    let title = lower_tokens(title);
    if postings.next().is_some()
        || !watchable(&p.url)
        || p.description.trim().is_empty()
        || title.is_empty()
        || title != lower_tokens(&p.title)
        || !same_employer(&p.company, company)
    {
        return None;
    }
    if !location.trim().is_empty()
        && (p.location.trim().is_empty() || !compatible_place(location, &p.location))
    {
        return None;
    }
    Some(p)
}

// A shared word is enough for discovery, but too weak for sending a CV.
fn same_employer(a: &str, b: &str) -> bool {
    let name = |s: &str| {
        let mut words = lower_tokens(s);
        if matches!(
            words.last().map(String::as_str),
            Some("inc" | "limited" | "ltd" | "plc" | "llc")
        ) {
            words.pop();
        }
        words
    };
    let a = name(a);
    !a.is_empty() && a == name(b)
}

pub fn application_address(
    client: &Client,
    model: &ModelRef,
    paths: &Paths,
    job: &Job,
) -> Result<String, String> {
    let address = match job.apply_url.trim().is_empty() {
        true => &job.url,
        false => &job.apply_url,
    };
    if !needs_source(address) {
        return crate::state::job_url(address)
            .ok_or_else(|| "This job has no link to an application form.".to_owned());
    }
    let place = match job.location.trim() {
        "" => String::new(),
        at => format!(", {at}"),
    };
    let what = format!(
        "\"{}\" at {}{place}. Compare the posting in `jobs/{}/Job posting.txt`.",
        job.title, job.company, job.id
    );
    let Some(p) = at_source(client, model, paths, &what, Some(job))? else {
        return Err("I couldn't confirm the same job on the employer's site. You can apply on the original posting with your CV and cover letter.".into());
    };
    let url = p.url;
    paths.update_job(&job.id, |job| job.apply_url = url.clone())?;
    Ok(url)
}

/// Employers worth following, from `ja-sources`: only the ones the app can follow and the person
/// does not follow yet, each with its reason.
pub fn suggest(
    client: &Client,
    model: &ModelRef,
    paths: &Paths,
) -> Result<Vec<(String, String)>, String> {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Sources {
        employers: Vec<Employer>,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Employer {
        name: String,
        reason: String,
    }
    let out = paths.app_file("sources.json");
    let _ = std::fs::remove_file(&out);
    let session =
        client.create_session("Suggest employers", model, json!({ "kind": "sources" }))?;
    let result = (|| {
        client.prompt(&session, "Suggest employers to watch.", "ja-sources")?;
        client.wait(&session)?;
        client.finished(&session)?;
        read_json::<Sources>(&out)
            .map_err(|_| "The assistant did not finish its list. Please try again.".to_owned())
    })();
    let _ = client.delete_session(&session);
    let following: Vec<String> = paths
        .load_profile()
        .companies
        .iter()
        .map(|c| c.to_lowercase())
        .collect();
    Ok(result?
        .employers
        .into_iter()
        .filter(|e| {
            !following.contains(&e.name.to_lowercase())
                && !jsa_feeds::find_boards(&e.name).is_empty()
        })
        .map(|e| (e.name, e.reason))
        .collect())
}

// ---- Assistant searches (chat.rs) ------------------------------------------------------------

/// What the person asked the Assistant to look for, in the words of `ja-chat`'s search action.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchQuery {
    /// How many jobs to return, 1 to 20.
    pub limit: usize,
    pub roles: Vec<String>,
    pub keywords: Vec<String>,
    pub locations: Vec<String>,
    pub companies: Vec<String>,
    pub seniority: String,
    pub avoid: Vec<String>,
    pub use_sites: bool,
    /// The [`SITES`] the person named in the message: searched instead of the usual ones.
    pub sites: Vec<String>,
    /// Anything else the person asked of the search, in words: sites to leave out, pay, hours.
    pub instructions: String,
    /// How to look in the browser, as `ja-chat` planned it. Empty: one search per site.
    pub missions: Vec<Mission>,
}

/// One search in the person's browser: what to find, in words, and the sites it starts from
/// (ids in [`SITES`], hosts, or links of saved results pages). From there it follows links and
/// its web search results.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mission {
    pub brief: String,
    pub sites: Vec<String>,
}

impl Mission {
    /// The hosts the mission may open by address. None means web search, and what it finds.
    fn hosts(&self) -> Vec<String> {
        let mut hosts: Vec<String> = Vec::new();
        for site in self.sites.iter().filter(|s| never_opened(s).is_none()) {
            let host = page_host(site).unwrap_or_else(|| site.clone());
            if !hosts.contains(&host) {
                hosts.push(host);
            }
        }
        hosts
    }
}

/// A line for the person after a search, and the step it offers them.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub text: String,
    pub next: Next,
}

/// What the person can do about a [`Note`].
#[derive(Debug, Clone, PartialEq)]
pub enum Next {
    /// Nothing; the line says it all.
    Read,
    /// The site stopped the search until the person sorts it out there, such as a sign-in.
    Open { site: String, link: String },
    /// The employers have no board the app can read: their jobs can still be pasted.
    PasteLink,
}

impl Note {
    /// The line with its step in words, for where there is no button (the Assistant's reply).
    pub fn said(&self) -> String {
        match &self.next {
            Next::Read => self.text.clone(),
            Next::Open { .. } => format!("{} Open it there, then ask again.", self.text),
            Next::PasteLink => format!("{} You can still paste links to their jobs.", self.text),
        }
    }
}

impl From<String> for Note {
    fn from(text: String) -> Self {
        Note {
            text,
            next: Next::Read,
        }
    }
}

impl From<&str> for Note {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

/// What a search came back with: the best scored jobs, best first, and lines for the person.
#[derive(Debug, Default)]
pub struct QueryOutcome {
    pub job_ids: Vec<String>,
    pub leads: Vec<String>,
    pub notes: Vec<String>,
    /// Includes leads waiting for a description.
    pub found: usize,
    /// Whether any board or job site could be read.
    pub looked: bool,
}

/// How many postings without text are read in full to look for a keyword, per search, shared
/// fairly between the companies.
const KEYWORD_READS: usize = 60;
/// How many companies one Assistant search looks at.
pub const MAX_COMPANIES: usize = 15;

fn lower_tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Every word of `needle` is a whole word of `hay`, ignoring case. A plural counts.
fn has_all_words(hay: &[String], needle: &str) -> bool {
    let wanted = lower_tokens(needle);
    !wanted.is_empty()
        && wanted.iter().all(|w| {
            hay.iter()
                .any(|h| h == w || (w.len() > 2 && h.strip_suffix('s') == Some(w.as_str())))
        })
}

fn any_keyword(text: &str, keywords: &[String]) -> bool {
    let hay = lower_tokens(text);
    keywords.iter().any(|k| has_all_words(&hay, k))
}

/// The companies to look at: each once, ignoring case.
fn search_companies(companies: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in companies.iter().map(|c| c.trim()).filter(|c| !c.is_empty()) {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(c)) {
            out.push(c.to_owned());
        }
    }
    out
}

/// An Assistant search looks at [`MAX_COMPANIES`] at most; says so when it leaves some out.
fn cap_companies(q: &mut SearchQuery) -> Option<String> {
    q.companies = search_companies(&q.companies);
    (q.companies.len() > MAX_COMPANIES).then(|| {
        q.companies.truncate(MAX_COMPANIES);
        format!("I looked at the first {MAX_COMPANIES} companies only.")
    })
}

/// "A", "A and B", "A, B and C".
pub(crate) fn and_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Place, things to avoid and level: everything about a posting but what it is about.
fn query_frame_fits(posting: &jsa_feeds::Posting, q: &SearchQuery) -> bool {
    jsa_feeds::matches(posting, &[], &q.locations, &q.avoid)
        && jsa_feeds::seniority_fits(&posting.title, &q.seniority)
}

/// Whether the posting is about what the person asked for: a wanted role in its title with a
/// keyword anywhere in it, or a keyword in the title itself.
fn query_subject_fits(posting: &jsa_feeds::Posting, q: &SearchQuery) -> bool {
    let role = q.roles.is_empty() || jsa_feeds::matches(posting, &q.roles, &[], &[]);
    if q.keywords.is_empty() {
        return role;
    }
    any_keyword(&posting.title, &q.keywords)
        || (role
            && any_keyword(
                &format!("{}\n{}", posting.title, posting.description),
                &q.keywords,
            ))
}

/// Whether a posting fits the query, title, text, place, level and all.
pub fn query_fits(posting: &jsa_feeds::Posting, q: &SearchQuery) -> bool {
    query_frame_fits(posting, q) && query_subject_fits(posting, q)
}

fn job_as_posting(job: &Job) -> jsa_feeds::Posting {
    jsa_feeds::Posting {
        ats: String::new(),
        board: String::new(),
        id: String::new(),
        url: job.url.clone(),
        apply_url: job.apply_url.clone(),
        company: job.company.clone(),
        title: job.title.clone(),
        location: job.location.clone(),
        remote: None,
        description: job.description.clone(),
        posted: None,
    }
}

/// A saved job that fits the query. A search of named companies only (no job sites) keeps to
/// those companies, matched as whole words; a broad one takes saved jobs from anywhere.
fn saved_fits(job: &Job, q: &SearchQuery) -> bool {
    if job.title.trim().is_empty() {
        return false;
    }
    let at_company = q.use_sites
        || q.companies.is_empty()
        || q.companies.iter().any(|c| same_company(c, &job.company));
    at_company && query_fits(&job_as_posting(job), q)
}

/// The posting with its text read in full, when it had none.
fn fill_text(
    posting: &mut jsa_feeds::Posting,
    read_full: &dyn Fn(&jsa_feeds::Posting) -> Option<jsa_feeds::Posting>,
) {
    if let Some(full) = read_full(posting) {
        posting.description = full.description;
        if posting.apply_url.is_empty() {
            posting.apply_url = full.apply_url;
        }
    }
}

/// New postings that fit the query from the named companies' boards, saved as `found` jobs, the
/// best `limit` only: the most keywords first, then the newest. Postings whose text is still
/// missing past [`FULL_TEXTS_PER_RUN`] reads wait for the next run. Also returns lines for the
/// person, and whether any board could be read. `boards_for`, `fetch` and `read_full` are
/// `jsa_feeds::find_boards`, `jsa_feeds::fetch_board` and [`full_posting`] outside tests.
pub fn query_boards(
    paths: &Paths,
    q: &SearchQuery,
    known: &mut Known,
    boards_for: &dyn Fn(&str) -> Vec<jsa_feeds::Board>,
    fetch: &(dyn Fn(&jsa_feeds::Board) -> Result<Vec<jsa_feeds::Posting>, String> + Sync),
    read_full: &dyn Fn(&jsa_feeds::Posting) -> Option<jsa_feeds::Posting>,
    progress: &dyn Fn(String),
) -> (Vec<Job>, Vec<Note>, bool) {
    let mut notes: Vec<Note> = Vec::new();
    let companies = search_companies(&q.companies);
    // Each company's best matching board, and its other boards (some employers have one per region).
    let (mut boards, mut unknown) = (Vec::new(), Vec::new());
    for (c, company) in companies.iter().enumerate() {
        let found = boards_for(company);
        match found.first().map(|b| b.name.clone()) {
            Some(name) => {
                boards.extend(found.into_iter().filter(|b| b.name == name).map(|b| (c, b)))
            }
            None => unknown.push(company.clone()),
        }
    }
    if !unknown.is_empty() {
        notes.push(Note {
            text: format!(
                "{} {} no job board the app can read.",
                and_list(&unknown),
                if unknown.len() == 1 { "has" } else { "have" }
            ),
            next: Next::PasteLink,
        });
    }
    // A few boards at a time.
    let mut fetched = Vec::new();
    for chunk in boards.chunks(FETCH_TOGETHER) {
        let mut names: Vec<String> = chunk.iter().map(|(c, _)| companies[*c].clone()).collect();
        names.dedup();
        progress(format!("Looking at jobs at {}", and_list(&names)));
        std::thread::scope(|scope| {
            let running: Vec<_> = chunk
                .iter()
                .map(|(_, board)| scope.spawn(move || fetch(board)))
                .collect();
            fetched.extend(running.into_iter().map(|t| {
                t.join()
                    .unwrap_or_else(|_| Err("the board could not be read".into()))
            }));
        });
    }

    // Each company's postings that fit the place, level and things to avoid, newest first.
    let (mut reached, mut unreachable) = (false, Vec::new());
    let mut per_company: Vec<Vec<(jsa_feeds::Posting, String)>> =
        companies.iter().map(|_| Vec::new()).collect();
    for ((c, board), postings) in boards.iter().zip(fetched) {
        let postings = match postings {
            Ok(p) => p,
            Err(e) => {
                eprintln!("{}: {e}", companies[*c]);
                if !unreachable.contains(&companies[*c]) {
                    unreachable.push(companies[*c].clone());
                }
                continue;
            }
        };
        reached = true;
        for posting in postings {
            if !query_frame_fits(&posting, q) || !known.new_posting(&posting.url) {
                continue;
            }
            let name = if posting.company.is_empty() {
                board.name.clone()
            } else {
                posting.company.clone()
            };
            per_company[*c].push((posting, name));
        }
    }
    if !unreachable.is_empty() {
        notes.push(
            format!(
                "We couldn't reach the jobs of {} just now. We'll try again next time.",
                and_list(&unreachable)
            )
            .into(),
        );
    }
    for list in &mut per_company {
        list.sort_by(|a, b| b.0.posted.cmp(&a.0.posted));
    }

    // A keyword may be only in the text, which some boards leave out of the list. The reads are
    // shared in turn between the companies, newest postings first, so one big board cannot use
    // them all.
    let needs_read = |p: &jsa_feeds::Posting| {
        p.description.trim().is_empty()
            && !q.keywords.is_empty()
            && (q.roles.is_empty() || jsa_feeds::matches(p, &q.roles, &[], &[]))
            && !any_keyword(&p.title, &q.keywords)
    };
    let mut queues: Vec<Vec<usize>> = per_company
        .iter()
        .map(|list| {
            (0..list.len())
                .filter(|&i| needs_read(&list[i].0))
                .collect()
        })
        .collect();
    let wanted_reads: usize = queues.iter().map(Vec::len).sum();
    let mut reads = 0;
    'reads: for round in 0.. {
        let mut any = false;
        for (c, queue) in queues.iter_mut().enumerate() {
            let Some(&i) = queue.get(round) else { continue };
            any = true;
            if reads == KEYWORD_READS {
                break 'reads;
            }
            if reads > 0 {
                std::thread::sleep(FULL_TEXT_PAUSE);
            }
            reads += 1;
            progress(format!(
                "Reading postings for your keywords ({reads} of {})",
                wanted_reads.min(KEYWORD_READS)
            ));
            fill_text(&mut per_company[c][i].0, read_full);
        }
        if !any {
            break;
        }
    }
    if wanted_reads > reads {
        notes.push(format!("I read {reads} of {wanted_reads} postings in full to look for your keywords. Ask again later to look further.").into());
    }

    let mut fits: Vec<(usize, jsa_feeds::Posting, String)> = per_company
        .into_iter()
        .flatten()
        .filter(|(p, _)| query_subject_fits(p, q))
        .map(|(p, company)| {
            let hits = q
                .keywords
                .iter()
                .filter(|k| {
                    any_keyword(
                        &format!("{}\n{}", p.title, p.description),
                        std::slice::from_ref(k),
                    )
                })
                .count();
            (hits, p, company)
        })
        .collect();
    fits.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.posted.cmp(&a.1.posted)));

    let mut jobs = Vec::new();
    let mut full_reads = 0;
    for (_, mut posting, company) in fits {
        if jobs.len() == q.limit {
            break;
        }
        // The same job on two of the company's boards, or already saved.
        if !known.new_job(&posting.title, &company, &posting.location) {
            continue;
        }
        // Greenhouse and SmartRecruiters list postings without their text.
        if posting.description.trim().is_empty() {
            if full_reads == FULL_TEXTS_PER_RUN {
                // Not saved or marked seen: the next run reads it.
                continue;
            }
            if full_reads > 0 || reads > 0 {
                std::thread::sleep(FULL_TEXT_PAUSE);
            }
            full_reads += 1;
            progress(format!("Reading {company}'s {} posting", posting.title));
            fill_text(&mut posting, read_full);
        }
        jobs.push(Job {
            company,
            title: posting.title,
            location: posting.location,
            description: posting.description,
            url: posting.url,
            apply_url: posting.apply_url,
            source: ats_name(&posting.ats).to_owned(),
            ..Job::default()
        });
    }
    let (found, more) = save_found(paths, known, jobs);
    notes.extend(more.into_iter().map(Note::from));
    (found, notes, reached)
}

/// Board results and site results taken in turn, so neither crowds the other out of the jobs
/// that get checked.
fn interleave<T>(a: Vec<T>, b: Vec<T>) -> Vec<T> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    let (mut a, mut b) = (a.into_iter(), b.into_iter());
    loop {
        match (a.next(), b.next()) {
            (None, None) => return out,
            (x, y) => out.extend(x.into_iter().chain(y)),
        }
    }
}

/// The jobs to check against the CV: the new ones, then saved ones that fit and have no usable
/// score yet, each once, at most `limit`.
fn jobs_to_check(new: &[Job], saved: &[(Job, Option<store::Score>)], limit: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    let unscored = saved
        .iter()
        .filter(|(job, score)| {
            matches!(job.status, Status::Found | Status::New)
                && score.as_ref().is_none_or(|s| s.check().is_err())
        })
        .map(|(job, _)| &job.id);
    new.iter()
        .filter(|j| j.status != Status::Unreadable)
        .map(|j| &j.id)
        .chain(unscored)
        .filter(|id| seen.insert(id.as_str()))
        .take(limit)
        .cloned()
        .collect()
}

/// The best scored of the wanted jobs (by dedupe key), best first. A score that does not check out
/// is removed, so it is checked again next time instead of ranking.
fn rank(
    paths: &Paths,
    jobs: &[(Job, Option<store::Score>)],
    wanted: &HashSet<String>,
    limit: usize,
) -> Vec<String> {
    let mut ranked: Vec<(&Job, &store::Score)> = Vec::new();
    for (job, score) in jobs.iter().filter(|(job, _)| {
        wanted.contains(&jsa_feeds::dedupe_key(&job.url)) && job.status != Status::NotForMe
    }) {
        let Some(score) = score else { continue };
        if score.check().is_err() {
            let _ = std::fs::remove_file(paths.job_dir(&job.id).join("score.json"));
            continue;
        }
        if score.error.is_none() && score.score > 0.0 {
            ranked.push((job, score));
        }
    }
    ranked.sort_by(|a, b| {
        b.1.score
            .partial_cmp(&a.1.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    ranked
        .into_iter()
        .take(limit)
        .map(|(job, _)| job.id.clone())
        .collect()
}

/// How an Assistant search looks in the browser: the missions `ja-chat` planned, else one search
/// on each site the person named, else the usual ones for what they asked.
fn missions_for(q: &SearchQuery, profile: &Profile) -> Vec<Mission> {
    if !q.use_sites {
        Vec::new()
    } else if !q.missions.is_empty() {
        q.missions.clone()
    } else if !q.sites.is_empty() {
        site_missions(&q.sites)
    } else {
        let roles = match q.roles.is_empty() {
            true => &q.keywords,
            false => &q.roles,
        };
        usual_missions(profile, roles, &q.locations)
    }
}

/// The Assistant's search: the named companies' boards, the browser searches of [`missions_for`], and the
/// saved jobs that already fit. New ones are checked against the CV, up to `limit`, then the best
/// scored jobs come back, highest first. Blocks; shows progress in `chat_progress`.
pub fn run_query(
    handle: &AppHandle<State>,
    client: &Client,
    model: &ModelRef,
    paths: &Paths,
    q: &SearchQuery,
) -> QueryOutcome {
    let progress = |words: String| {
        let client = client.clone();
        handle.update(move |s, _| {
            if !client.stopped() {
                crate::chat::step(s, words);
            }
        })
    };
    let mut q = q.clone();
    let mut notes: Vec<String> = cap_companies(&mut q).into_iter().collect();
    let q = &q;
    let mut known = Known::load(paths);
    let (from_boards, board_notes, mut looked) = query_boards(
        paths,
        q,
        &mut known,
        &|c| match client.stopped() {
            true => Vec::new(),
            false => jsa_feeds::find_boards(c),
        },
        &|board| match client.stopped() {
            true => Err("stopped".into()),
            false => jsa_feeds::fetch_board(board),
        },
        &full_posting,
        &progress,
    );
    // With job sites in the search, the employers are the assistant's own guesses, and one whose
    // board is gone says nothing to the person.
    if !q.use_sites {
        notes.extend(board_notes.iter().map(Note::said));
    }

    // The browser searches for this query's level and missions, not the profile's.
    let profile = paths.load_profile();
    let missions = missions_for(q, &profile);
    let profile = Profile {
        seniority: q.seniority.clone(),
        ..profile
    };
    let mut from_web = Vec::new();
    if !missions.is_empty() && !client.stopped() {
        let mut ask = Vec::new();
        if !q.roles.is_empty() {
            ask.push(format!("roles: {}", q.roles.join(", ")));
        }
        if !q.keywords.is_empty() {
            ask.push(format!("keywords: {}", q.keywords.join(", ")));
        }
        if !q.locations.is_empty() {
            ask.push(format!("locations: {}", q.locations.join(", ")));
        }
        if !q.seniority.trim().is_empty() {
            ask.push(format!("level: {}", q.seniority.trim()));
        }
        if !q.avoid.is_empty() {
            ask.push(format!("leave out: {}", q.avoid.join(", ")));
        }
        let extra = format!(
            "This time search for {}. {} postings are wanted.",
            if ask.is_empty() {
                "what the profile asks for".to_owned()
            } else {
                ask.join("; ")
            },
            q.limit
        );
        let extra = match q.instructions.trim() {
            "" => extra,
            said => format!("{extra} The person also asked: {said}"),
        };
        let (more, site_notes, sites_ran) = from_sites(
            client,
            model,
            paths,
            &profile,
            &missions,
            &mut known,
            &extra,
            Some(q),
            &progress,
        );
        from_web = more;
        looked |= sites_ran;
        notes.extend(site_notes.iter().map(Note::said));
    }
    let new = interleave(from_boards, from_web);
    handle.update(|s, _| s.reload_found());

    // Saved jobs that fit and are not scored yet are checked too, after the new ones.
    let saved: Vec<(Job, Option<store::Score>)> = paths
        .load_jobs()
        .into_iter()
        .filter(|(job, _)| saved_fits(job, q))
        .collect();
    let to_check = jobs_to_check(&new, &saved, q.limit);
    state::score_jobs(handle, client, paths, model, &to_check, &progress);

    // Jobs are found again by link: a scored job's folder is renamed once its check is finished.
    // The ranking runs on the UI thread, after every finished check queued before it, so the ids
    // are the folders' names now; without a UI (tests), from the folder.
    let wanted: HashSet<String> = new
        .iter()
        .map(|j| jsa_feeds::dedupe_key(&j.url))
        .chain(saved.iter().map(|(j, _)| jsa_feeds::dedupe_key(&j.url)))
        .collect();
    let limit = q.limit;
    let job_ids = state::ask(handle, {
        let wanted = wanted.clone();
        move |s| {
            s.reload_jobs();
            rank(&s.paths, &s.jobs, &wanted, limit)
        }
    })
    .unwrap_or_else(|| rank(paths, &paths.load_jobs(), &wanted, limit));
    QueryOutcome {
        job_ids,
        leads: new
            .iter()
            .filter(|j| j.status == Status::Unreadable)
            .take(limit)
            .map(|j| j.id.clone())
            .collect(),
        notes,
        found: new.len(),
        looked,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A site that needs the person offers its page; anything that is not one says so in words.
    #[test]
    fn blocked_site_offers_its_page() {
        let note = |site: &str| blocked_note(&Blocked { site: site.into() });
        let linkedin = note("www.linkedin.com");
        assert_eq!(linkedin.next, Next::Read);
        assert!(
            linkedin.text.starts_with("The app doesn't open LinkedIn."),
            "{}",
            linkedin.text
        );
        for local in [
            "http://jobs.example.org",
            "https://127.0.0.1:8080/x",
            "https://router.local",
        ] {
            assert_eq!(note(local).next, Next::Read, "{local}");
        }
        assert_eq!(
            note("https://jobs.example.org/search?q=nurse").next,
            Next::Open {
                site: "jobs.example.org".into(),
                link: "https://jobs.example.org/search?q=nurse".into(),
            }
        );
        let odd = note("not a site");
        assert_eq!(odd.next, Next::Read);
        assert!(odd.text.ends_with("then ask again."), "{}", odd.text);
    }

    #[test]
    fn same_job_on_two_sites() {
        assert!(same_job(
            "Data Analyst",
            "Monzo",
            "data analyst",
            "Monzo Bank"
        ));
        assert!(!same_job(
            "Data Analyst",
            "Monzo",
            "Senior Data Analyst",
            "Monzo"
        ));
        assert!(!same_job("Data Analyst", "", "Data Analyst", "Monzo"));
        assert!(
            !same_job("Data Analyst", "X", "Data Analyst", "Dropbox"),
            "whole words only"
        );
        assert!(same_job(
            "Data Analyst",
            "Bank of Ireland",
            "Data Analyst",
            "Bank of Ireland Group"
        ));
        assert!(!same_job(
            "Data Analyst",
            "Bank of Ireland",
            "Data Analyst",
            "Ireland Bank"
        ));
    }

    #[test]
    fn switching_to_an_employer_requires_one_matching_vacancy() {
        let job = Job {
            company: "Acme".into(),
            title: "Data Analyst".into(),
            location: "Leeds".into(),
            ..Job::default()
        };
        let posting = SitePosting {
            company: "Acme Ltd".into(),
            title: "Data analyst".into(),
            location: "Leeds, UK".into(),
            description: "Analyse sales".into(),
            url: "https://careers.acme.example/jobs/42".into(),
            ..SitePosting::default()
        };
        let found = |p| BrowseFound {
            postings: vec![p],
            ..BrowseFound::default()
        };
        assert!(source_match(found(posting.clone()), Some(&job)).is_some());
        assert!(source_match(found(posting.clone()), None).is_none());
        let mut pasted = found(posting.clone());
        pasted.original = Some(posting.clone());
        assert!(source_match(pasted, None).is_some());
        let mut ambiguous = found(posting.clone());
        ambiguous.postings.push(posting.clone());
        assert!(source_match(ambiguous, Some(&job)).is_none());
        for other in [
            SitePosting {
                title: "Senior Data Analyst".into(),
                ..posting.clone()
            },
            SitePosting {
                company: "Other".into(),
                ..posting.clone()
            },
            SitePosting {
                company: "Acme Consulting".into(),
                ..posting.clone()
            },
            SitePosting {
                location: "London".into(),
                ..posting.clone()
            },
            SitePosting {
                url: "https://uk.indeed.com/viewjob?jk=1".into(),
                ..posting.clone()
            },
            SitePosting {
                url: "https://127.0.0.1/jobs".into(),
                ..posting
            },
        ] {
            assert!(source_match(found(other), Some(&job)).is_none());
        }
    }

    fn temp_paths() -> Paths {
        let root = std::env::temp_dir().join(format!("jsa-find-{}", uuid::Uuid::new_v4().simple()));
        let paths = Paths {
            data: root.join("data"),
            oc_config: root.join("c"),
            oc_home: root.join("h"),
            logins: root.join("deadbolt"),
            logs: root.join("l"),
        };
        paths.ensure().unwrap();
        paths
    }

    #[test]
    fn profile_finds_by_every_title() {
        let profile = Profile {
            target_roles: vec!["Staff Nurse".into()],
            other_titles: vec!["Registered Nurse".into()],
            ..Profile::default()
        };
        let q = profile_query(&profile);
        assert!(query_fits(
            &posting("nhs", "1", "Registered Nurse - Ward 4", "Leeds", ""),
            &q
        ));
        assert!(query_fits(
            &posting("nhs", "2", "Staff Nurse", "Leeds", ""),
            &q
        ));
        assert!(!query_fits(
            &posting("nhs", "3", "Healthcare Assistant", "Leeds", ""),
            &q
        ));
    }

    #[test]
    fn daily_run_needs_only_a_role() {
        let paths = temp_paths();
        assert!(!due(&paths), "nothing to look for");
        let profile = Profile {
            target_roles: vec!["Data Analyst".into()],
            ..Profile::default()
        };
        paths.save_profile(&profile).unwrap();
        assert!(due(&paths));
        record_run(&paths, false);
        assert!(due(&paths), "a run that reached nothing is tried again");
        assert!(!paths.app_file("found.json").exists());
        record_run(&paths, true);
        assert!(!due(&paths));
    }

    #[test]
    fn offline_run_is_not_recorded() {
        let paths = temp_paths();
        // An employer the app cannot follow: no board is read.
        let profile = Profile {
            target_roles: vec!["Data Analyst".into()],
            companies: vec!["No Such Employer Zzqx".into(), "Nor This One Qqzx".into()],
            ..Profile::default()
        };
        let (jobs, notes, reached) = query_boards(
            &paths,
            &profile_query(&profile),
            &mut Known::load(&paths),
            &|c| jsa_feeds::find_boards(c),
            &jsa_feeds::fetch_board,
            &full_posting,
            &|_| {},
        );
        assert!(jobs.is_empty() && !reached);
        assert_eq!(
            notes,
            [Note {
                text: "No Such Employer Zzqx and Nor This One Qqzx have no job board the app can read."
                    .into(),
                next: Next::PasteLink,
            }]
        );
    }

    #[test]
    fn known_jobs_include_deleted_ones() {
        let paths = temp_paths();
        let job = Job {
            id: "Acme-Analyst-0001".into(),
            url: "https://www.linkedin.com/jobs/view/1/".into(),
            ..Job::default()
        };
        paths.save_job(&job).unwrap();
        paths
            .mark_seen([
                "https://uk.indeed.com/viewjob?jk=abc",
                "https://boards.greenhouse.io/acme/jobs/12345",
            ])
            .unwrap();
        let urls = Known::load(&paths).urls;
        assert_eq!(
            urls,
            [
                "https://www.linkedin.com/jobs/view/1/",
                "https://uk.indeed.com/viewjob?jk=abc"
            ]
        );
    }

    #[test]
    #[ignore = "reads a live job board"]
    fn real_greenhouse_text() {
        let board = jsa_feeds::find_boards("Stripe")
            .into_iter()
            .find(|b| b.ats == "greenhouse")
            .unwrap();
        let posting = jsa_feeds::fetch_board(&board)
            .unwrap()
            .into_iter()
            .find(|p| p.description.trim().is_empty())
            .unwrap();
        println!("{} {}", posting.title, posting.url);
        assert!(full_posting(&posting).is_some_and(|p| p.description.len() > 200));
    }

    fn posting(
        board: &str,
        id: &str,
        title: &str,
        location: &str,
        text: &str,
    ) -> jsa_feeds::Posting {
        jsa_feeds::Posting {
            ats: "greenhouse".into(),
            board: board.into(),
            id: id.into(),
            url: format!("https://job-boards.greenhouse.io/{board}/jobs/{id}"),
            apply_url: String::new(),
            company: String::new(),
            title: title.into(),
            location: location.into(),
            remote: None,
            description: text.into(),
            posted: None,
        }
    }

    fn board(name: &str) -> jsa_feeds::Board {
        jsa_feeds::Board {
            ats: "greenhouse".into(),
            board: name.to_lowercase(),
            name: name.into(),
            region: None,
        }
    }

    /// Two employers with a board each, and one the directory does not know.
    fn search(q: &SearchQuery) -> (Vec<Job>, Vec<Note>, bool) {
        let paths = temp_paths();
        let boards_for = |c: &str| match c {
            "Monzo" | "Stripe" => vec![board(c)],
            _ => Vec::new(),
        };
        let fetch = |b: &jsa_feeds::Board| -> Result<Vec<jsa_feeds::Posting>, String> {
            Ok(match b.name.as_str() {
                "Monzo" => vec![
                    posting(
                        "monzo",
                        "1",
                        "Data Analyst",
                        "London",
                        "You will write SQL every day.",
                    ),
                    posting(
                        "monzo",
                        "2",
                        "Senior Data Analyst",
                        "London",
                        "SQL and dbt.",
                    ),
                    posting("monzo", "3", "Backend Engineer", "London", "Go and SQL."),
                    posting("monzo", "4", "Data Analyst", "Cardiff", "SQL."),
                    posting("monzo", "5", "Sales Data Analyst", "London", "SQL."),
                ],
                _ => vec![
                    posting(
                        "stripe",
                        "6",
                        "Data Analyst",
                        "Remote",
                        "Spreadsheets and Looker.",
                    ),
                    posting("stripe", "7", "SQL Developer", "London", ""),
                    posting("stripe", "8", "Data Analyst, Payments", "London", ""),
                ],
            })
        };
        // Stripe lists no text; reading one in full finds the keyword.
        let read_full = |p: &jsa_feeds::Posting| {
            (p.id == "8").then(|| {
                posting(
                    "stripe",
                    "8",
                    &p.title,
                    &p.location,
                    "Fintech payments analytics in SQL.",
                )
            })
        };
        query_boards(
            &paths,
            q,
            &mut Known::load(&paths),
            &boards_for,
            &fetch,
            &read_full,
            &|_| {},
        )
    }

    fn titles(jobs: &[Job]) -> Vec<String> {
        let mut t: Vec<String> = jobs
            .iter()
            .map(|j| format!("{} {}", j.company, j.title))
            .collect();
        t.sort();
        t
    }

    #[test]
    fn query_filters_by_keyword_role_place_and_company() {
        let q = SearchQuery {
            limit: 10,
            roles: vec!["Data Analyst".into()],
            keywords: vec!["SQL".into()],
            locations: vec!["London".into()],
            companies: vec!["Monzo".into(), "Stripe".into(), "Nowhere Ltd".into()],
            seniority: "junior".into(),
            avoid: vec!["sales".into()],
            ..SearchQuery::default()
        };
        let (jobs, notes, _) = search(&q);
        // Not the senior one, the engineer, the one in Cardiff, the sales one, or the one without SQL;
        // the SQL Developer has the keyword in its title; Stripe's Payments role has it in its text.
        assert_eq!(
            titles(&jobs),
            vec![
                "Monzo Data Analyst",
                "Stripe Data Analyst, Payments",
                "Stripe SQL Developer"
            ]
        );
        assert!(jobs.iter().all(|j| j.status == Status::Found));
        assert_eq!(notes.len(), 1);
        assert!(notes[0].text.contains("Nowhere Ltd"));
        assert_eq!(notes[0].next, Next::PasteLink);
    }

    #[test]
    fn query_by_keyword_alone_and_limit() {
        let q = SearchQuery {
            limit: 10,
            keywords: vec!["fintech".into()],
            companies: vec!["Stripe".into()],
            ..SearchQuery::default()
        };
        assert_eq!(titles(&search(&q).0), vec!["Stripe Data Analyst, Payments"]);
        let q = SearchQuery {
            limit: 2,
            roles: vec!["Data Analyst".into()],
            companies: vec!["Monzo".into()],
            ..SearchQuery::default()
        };
        assert_eq!(search(&q).0.len(), 2);
        let q = SearchQuery {
            limit: 10,
            roles: vec!["Data Analyst".into()],
            locations: vec!["Remote".into()],
            companies: vec!["Monzo".into(), "Stripe".into()],
            ..SearchQuery::default()
        };
        assert_eq!(titles(&search(&q).0), vec!["Stripe Data Analyst"]);
    }

    #[test]
    fn saved_jobs_fit_by_company_and_keyword() {
        let job = Job {
            company: "Monzo Bank".into(),
            title: "Data Analyst".into(),
            location: "London".into(),
            description: "SQL".into(),
            ..Job::default()
        };
        let q = SearchQuery {
            limit: 5,
            keywords: vec!["sql".into()],
            roles: vec!["Data Analyst".into()],
            companies: vec!["Monzo".into()],
            ..SearchQuery::default()
        };
        assert!(saved_fits(&job, &q));
        assert!(!saved_fits(
            &job,
            &SearchQuery {
                companies: vec!["Wise".into()],
                ..q.clone()
            }
        ));
        assert!(!saved_fits(
            &job,
            &SearchQuery {
                keywords: vec!["Python".into()],
                ..q.clone()
            }
        ));
    }

    #[test]
    fn saved_jobs_match_whole_company_words() {
        let job = |company: &str| Job {
            company: company.into(),
            title: "Data Analyst".into(),
            ..Job::default()
        };
        let q = SearchQuery {
            limit: 5,
            roles: vec!["Data Analyst".into()],
            companies: vec!["X".into(), "Meta".into()],
            ..SearchQuery::default()
        };
        assert!(!saved_fits(&job("Dropbox"), &q));
        assert!(!saved_fits(&job("Metabase"), &q));
        assert!(saved_fits(&job("Meta Platforms"), &q));
        assert!(saved_fits(&job("X"), &q));
        // A broad search that also looks on job sites takes saved jobs from any company.
        assert!(saved_fits(
            &job("Dropbox"),
            &SearchQuery {
                use_sites: true,
                ..q.clone()
            }
        ));
    }

    #[test]
    fn each_job_is_checked_once() {
        let job = |id: &str, status: Status| Job {
            id: id.into(),
            status,
            ..Job::default()
        };
        let new = vec![job("A", Status::Found), job("B", Status::Found)];
        // New jobs are saved before the folder is read again, so they are among the saved ones too.
        let saved = vec![
            (job("A", Status::Found), None),
            (job("C", Status::New), None),
            (job("B", Status::Found), None),
            (job("D", Status::Scored), None),
        ];
        assert_eq!(jobs_to_check(&new, &saved, 10), vec!["A", "B", "C"]);
        assert_eq!(jobs_to_check(&new, &saved, 2), vec!["A", "B"]);
        let bad = store::Score {
            score: 9.0,
            ..store::Score::default()
        };
        assert_eq!(
            jobs_to_check(&[], &[(job("E", Status::Found), Some(bad))], 10),
            vec!["E"],
            "a score that does not check out is checked again"
        );
    }

    #[test]
    fn ranking_skips_scores_that_do_not_check_out() {
        let paths = temp_paths();
        let mut jobs = Vec::new();
        for (id, score) in [("A", 3.0), ("B", 4.5), ("C", 9.0)] {
            let job = Job {
                id: id.into(),
                url: format!("https://jobs.example/{id}"),
                ..Job::default()
            };
            paths.save_job(&job).unwrap();
            let score = store::Score {
                title: "T".into(),
                summary: "S".into(),
                score,
                ..store::Score::default()
            };
            write_json(&paths.job_dir(id).join("score.json"), &score).unwrap();
            jobs.push((job, Some(score)));
        }
        let wanted: HashSet<String> = jobs
            .iter()
            .map(|(j, _)| jsa_feeds::dedupe_key(&j.url))
            .collect();
        assert_eq!(rank(&paths, &jobs, &wanted, 10), vec!["B", "A"]);
        assert!(!paths.job_dir("C").join("score.json").exists());
    }

    #[test]
    fn board_and_site_results_take_turns() {
        assert_eq!(
            interleave(vec![1, 2, 3, 4], vec![10, 20]),
            vec![1, 10, 2, 20, 3, 4]
        );
        assert_eq!(interleave(Vec::<i32>::new(), vec![10]), vec![10]);
    }

    /// Without a site named, a search researches employers and reads the pages they saved, on sites
    /// that may be searched. The ones that forbid it wait to be asked for by name.
    #[test]
    fn a_search_goes_to_employers_unless_a_site_is_named() {
        let page = "https://www.reed.co.uk/jobs/nurse-jobs";
        let profile = Profile {
            sites: vec![
                // A tick from before the tick-boxes went.
                "linkedin".into(),
                "https://uk.linkedin.com/jobs/nurse-jobs".into(),
                "https://uk.indeed.com/jobs?q=nurse".into(),
                "https://www.google.com/search?q=nurse+jobs".into(),
                page.into(),
            ],
            ..Profile::default()
        };
        assert_eq!(saved_pages(&profile), [page]);

        let ask = |named: &[&str]| {
            let q = SearchQuery {
                use_sites: true,
                roles: vec!["Nurse".into()],
                sites: named.iter().map(|s| (*s).to_owned()).collect(),
                ..SearchQuery::default()
            };
            let missions = missions_for(&q, &profile);
            missions.iter().map(Mission::hosts).collect::<Vec<_>>()
        };
        assert_eq!(ask(&[]), [vec![], vec![], vec!["reed.co.uk"]]);
        assert_eq!(ask(&["indeed"]), [[""; 0]]);
        assert_eq!(ask(&["linkedin"]), [[""; 0]], "never opened");
        assert!(missions_for(&SearchQuery::default(), &profile).is_empty());
    }

    #[test]
    fn web_search_sources_stay_out_of_browser_navigation() {
        for site in [
            "linkedin",
            "LinkedIn.com",
            "http://linkedin.com/jobs",
            "lnkd.in",
            "indeed",
            "uk.indeed.com",
            "https://de.indeed.com/jobs?q=pflege",
            "https://www.indeed.co.uk/jobs",
            "indeed.de",
            "https://www.indeed.com.au/jobs",
        ] {
            assert!(never_opened(site).is_some() && needs_source(site), "{site}");
            let link = match site.contains("://") {
                true => site.to_owned(),
                false => format!("https://{site}"),
            };
            assert!(!watchable(&link), "{site}");
        }
        for site in [
            "https://www.google.co.uk/search?q=nurse+jobs",
            "https://google.de/search?q=x",
            "https://www.google.com.ng/search?q=y",
        ] {
            assert!(
                never_opened(site).is_some() && !needs_source(site) && !watchable(site),
                "{site}"
            );
        }
        for site in [
            "notlinkedin.com",
            "https://x.test/linkedin.com",
            "https://careers.google.com/jobs/123",
            "reed.co.uk",
            "notindeed.com",
            "https://indeedjobs.example/x",
        ] {
            assert!(never_opened(site).is_none(), "{site}");
        }
        assert!(
            never_opened("https://www.google.com/search?q=x").is_some()
                && !needs_source("google.com")
        );
        for site in [
            "https://127.0.0.1/jobs",
            "https://user:pass@jobs.example/search",
            "http://example.org",
        ] {
            assert!(!watchable(site));
        }
    }

    #[test]
    fn employers_come_from_a_search_once() {
        let found = ["Stripe", " stripe ", "Monzo", "Nobody Hires Here Ltd", ""];
        let found = found.map(str::to_owned).to_vec();
        assert_eq!(new_employers(found, &["monzo".into()], &[]), ["Stripe"]);
    }

    #[test]
    fn missions_from_sites_and_plans() {
        let page = "https://www.reed.co.uk/jobs/nurse-jobs";
        let sites = site_missions(&["indeed".into(), "glassdoor.com".into(), page.into()]);
        let briefs: Vec<&str> = sites.iter().map(|m| m.brief.as_str()).collect();
        assert_eq!(
            briefs,
            [
                "Look for jobs on Indeed.",
                "Look for jobs on glassdoor.com.",
                "Read the saved search page https://www.reed.co.uk/jobs/nurse-jobs (site \"reed.co.uk\").",
            ]
        );
        let hosts: Vec<Vec<String>> = sites.iter().map(Mission::hosts).collect();
        assert_eq!(hosts, [vec![], vec!["glassdoor.com"], vec!["reed.co.uk"]]);
        assert!(Mission::default().hosts().is_empty(), "web search");

        // A planned search is run as planned; without a plan, one search per site.
        let plan = vec![Mission {
            brief: "Find US companies that hire engineers from abroad.".into(),
            sites: vec!["google".into(), "linkedin".into()],
        }];
        let q = SearchQuery {
            use_sites: true,
            missions: plan.clone(),
            ..SearchQuery::default()
        };
        assert_eq!(missions_for(&q, &Profile::default()), plan);
        assert!(plan[0].hosts().is_empty());
        let q = SearchQuery {
            missions: Vec::new(),
            ..q
        };
        assert_eq!(
            missions_for(&q, &Profile::default()),
            [],
            "no work to look for"
        );

        let profile = Profile {
            target_roles: vec!["Backend Engineer".into()],
            locations: vec!["Remote".into()],
            ..Profile::default()
        };
        for m in research_missions(&profile.all_titles(), &profile.locations) {
            let brief = &m.brief;
            assert!(
                brief.contains("Backend Engineer") && brief.contains("in Remote"),
                "{brief}"
            );
            assert!(m.hosts().is_empty());
        }
    }

    #[test]
    fn missions_run_together_but_never_two_on_one_site() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let hosts: Vec<Vec<String>> = [
            &["indeed.com"][..],
            &["google.com"],
            &["google.com", "linkedin.com"],
            &["reed.co.uk"],
            &["linkedin.com"],
        ]
        .iter()
        .map(|h| h.iter().map(|s| (*s).to_owned()).collect())
        .collect();
        let running = Mutex::new(Vec::<usize>::new());
        let most = AtomicUsize::new(0);
        let out = run_together(&hosts, 3, &|i| {
            {
                let mut now = running.lock().unwrap();
                for &j in now.iter() {
                    assert!(
                        !hosts[i].iter().any(|h| hosts[j].contains(h)),
                        "{i} and {j} share a site"
                    );
                }
                now.push(i);
                most.fetch_max(now.len(), Ordering::SeqCst);
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
            running.lock().unwrap().retain(|&j| j != i);
            i * 10
        });
        assert_eq!(out, [0, 10, 20, 30, 40], "each result in its place");
        assert_eq!(most.load(Ordering::SeqCst), 3, "three at once");
        assert!(run_together(&[], 3, &|i| i).is_empty());
    }

    #[test]
    fn board_leads_are_kept_once_without_scoring_snippets() {
        let paths = temp_paths();
        let p = |key: &str, title: &str, location: &str| SitePosting {
            site: "indeed".into(),
            url: format!("https://www.indeed.com/viewjob?jk={key}"),
            company: "Acme".into(),
            title: title.into(),
            location: location.into(),
            description: "Campaigns.".into(),
            logo_url: None,
        };
        let q = SearchQuery {
            limit: 5,
            roles: vec!["Marketing Manager".into()],
            locations: vec!["Remote".into()],
            ..SearchQuery::default()
        };
        let found = || {
            vec![
                p("1", "Social Media Manager, Global Brand", "United States"),
                p("2", "Head of Communications", "Remote"),
                p("2", "Head of Communications", "Remote"),
            ]
        };
        let save = |query| {
            let profile = Profile::default();
            let known = &mut Known::load(&paths);
            save_site_postings(&paths, &profile, known, found(), query).0
        };
        let leads = save(Some(&q));
        assert!(
            leads
                .iter()
                .all(|j| j.status == Status::Unreadable && j.description.is_empty())
        );
        assert!(jobs_to_check(&leads, &paths.load_jobs(), 5).is_empty());
        assert_eq!(
            titles(&leads),
            [
                "Acme Head of Communications",
                "Acme Social Media Manager, Global Brand"
            ]
        );
        assert!(save(Some(&q)).is_empty(), "already there");
        let lead = leads
            .iter()
            .find(|j| j.title == "Head of Communications")
            .unwrap();
        paths.update_job(&lead.id, |j| j.pinned = true).unwrap();
        let full = SitePosting {
            url: "https://careers.acme.example/2".into(),
            ..p("2", "Head of Communications", "Remote")
        };
        let (jobs, _) = save_site_postings(
            &paths,
            &Profile::default(),
            &mut Known::load(&paths),
            vec![full],
            Some(&q),
        );
        assert_eq!(jobs[0].status, Status::Found);
        assert_eq!(paths.load_jobs().len(), leads.len());
        assert_eq!(jobs[0].id, lead.id);
        assert!(jobs[0].pinned);
        assert_eq!(jobs[0].history.len(), lead.history.len() + 1);
        assert_eq!(jobs[0].url, lead.url);
        assert_eq!(jobs[0].apply_url, "https://careers.acme.example/2");
    }

    #[test]
    fn any_site_can_be_named() {
        for (said, site) in [
            ("Indeed", "indeed"),
            ("https://uk.indeed.com/jobs", "indeed"),
            ("google.com", "google"),
            ("Glassdoor", "glassdoor.com"),
            ("www.reed.co.uk", "reed.co.uk"),
            ("We Work Remotely", "weworkremotely.com"),
        ] {
            assert_eq!(site_named(said).as_deref(), Some(site), "{said}");
        }
        assert_eq!(site_named(""), None);
    }

    #[test]
    fn board_search_skips_the_same_job_twice() {
        let paths = temp_paths();
        paths
            .save_job(&Job {
                id: "Monzo-Data-Analyst-1a2b".into(),
                company: "Monzo Bank".into(),
                title: "Data Analyst".into(),
                url: "https://elsewhere.example/1".into(),
                ..Job::default()
            })
            .unwrap();
        let q = SearchQuery {
            limit: 10,
            roles: vec!["Analyst".into()],
            companies: vec!["Monzo".into(), "monzo ".into()],
            ..SearchQuery::default()
        };
        let fetched = std::sync::atomic::AtomicUsize::new(0);
        let fetch = |_: &jsa_feeds::Board| {
            fetched.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(vec![
                posting("monzo", "1", "Data Analyst", "London", "SQL"),
                posting("monzo", "2", "Product Analyst", "London", "SQL"),
                posting("monzo-eu", "3", "Product Analyst", "Dublin", "SQL"),
            ])
        };
        let (jobs, _, _) = query_boards(
            &paths,
            &q,
            &mut Known::load(&paths),
            &|c| vec![board(c)],
            &fetch,
            &|_| None,
            &|_| {},
        );
        assert_eq!(
            fetched.into_inner(),
            1,
            "the same company named twice is looked at once"
        );
        assert_eq!(
            titles(&jobs),
            vec!["Monzo Product Analyst", "Monzo Product Analyst"]
        );
    }

    #[test]
    fn keyword_reads_are_shared_between_companies() {
        let paths = temp_paths();
        let companies: Vec<String> = (0..20).map(|i| format!("Co{i}")).collect();
        let mut q = SearchQuery {
            limit: 20,
            roles: vec!["Analyst".into()],
            keywords: vec!["fintech".into()],
            companies,
            ..SearchQuery::default()
        };
        let capped = cap_companies(&mut q);
        // The first board is huge; every posting lists no text; only the newest one at each
        // company mentions the keyword once read.
        let fetch = |b: &jsa_feeds::Board| -> Result<Vec<jsa_feeds::Posting>, String> {
            let co: usize = b.name[2..].parse().unwrap();
            let n = if co == 0 { 200 } else { 3 };
            // Ids unique across boards; the first is the newest.
            Ok((0..n)
                .map(|i| jsa_feeds::Posting {
                    posted: Some(format!("2026-01-{:03}", 900 - i)),
                    ..posting(
                        &b.board,
                        &((co + 1) * 1000 + i).to_string(),
                        "Analyst",
                        "London",
                        "",
                    )
                })
                .collect())
        };
        let reads = std::cell::RefCell::new(Vec::new());
        let read_full = |p: &jsa_feeds::Posting| {
            reads.borrow_mut().push(p.board.clone());
            let newest = p.id.ends_with("000");
            Some(jsa_feeds::Posting {
                description: if newest {
                    "fintech".into()
                } else {
                    "other".into()
                },
                ..p.clone()
            })
        };
        let (jobs, notes, _) = query_boards(
            &paths,
            &q,
            &mut Known::load(&paths),
            &|c| vec![board(c)],
            &fetch,
            &read_full,
            &|_| {},
        );
        let reads = reads.into_inner();
        assert_eq!(reads.len(), KEYWORD_READS);
        // Every company had its newest postings read before the big board took the rest.
        for i in 0..MAX_COMPANIES {
            assert!(reads.contains(&format!("co{i}")), "co{i} was starved");
        }
        assert_eq!(
            reads[..MAX_COMPANIES].iter().collect::<HashSet<_>>().len(),
            MAX_COMPANIES,
            "one read each in turn"
        );
        // Capped at MAX_COMPANIES; each one's newest posting was read and fits.
        assert_eq!(jobs.len(), MAX_COMPANIES);
        assert!(capped.is_some_and(|n| n.contains("first 15 companies")));
        assert!(
            notes.iter().any(|n| n.text.contains("in full")),
            "{notes:?}"
        );
    }

    #[test]
    fn sites_from_links() {
        assert_eq!(
            site_of("https://uk.indeed.com/viewjob?jk=1").map(|s| s.0),
            Some("indeed")
        );
        assert_eq!(
            site_of("https://www.linkedin.com/jobs/view/1/").map(|s| s.0),
            Some("linkedin")
        );
        assert!(site_of("https://notlinkedin.com/x").is_none());
        assert_eq!(
            page_host(" https://www.jobs.nhs.uk/candidate/search/results?keyword=nurse ")
                .as_deref(),
            Some("jobs.nhs.uk")
        );
        assert_eq!(
            page_host("https://www.myjobmag.com/jobs-by-field/nursing").as_deref(),
            Some("myjobmag.com")
        );
        assert!(
            page_host("http://www.reed.co.uk/jobs").is_none(),
            "https only, as the browser gate"
        );
        assert!(page_host("reed.co.uk/jobs").is_none());
    }
}

//! Finding jobs: the boards of the employers the person follows, then the job sites in their own
//! browser (DECISIONS.md, section 1a). Everything here blocks; `state.rs` runs it on a thread.

use std::collections::HashSet;
use std::sync::Mutex;

use rune::AppHandle;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::browse::{self, BrowseStatus};
use crate::opencode::{Client, ModelRef};
use crate::paths::Paths;
use crate::state::{self, State};
use crate::store::{self, HistoryEntry, Job, Profile, read_json, write_json};

/// How many new jobs are scored after a run; the rest wait for the person's "Check this job".
const SCORE_AT_ONCE: usize = 5;
/// Postings whose text is read one by one per run (Greenhouse and SmartRecruiters list them
/// without it), with a pause between: the rest wait for the next run.
const FULL_TEXTS_PER_RUN: usize = 25;
#[cfg(not(test))]
const FULL_TEXT_PAUSE: std::time::Duration = std::time::Duration::from_millis(500);
#[cfg(test)]
const FULL_TEXT_PAUSE: std::time::Duration = std::time::Duration::ZERO;

/// One browser session at a time: searches and single reads wait for each other.
static BROWSER: Mutex<()> = Mutex::new(());

/// The job sites the app can search, as the profile names them: (id, name, host).
pub const SITES: &[(&str, &str, &str)] = &[
    ("linkedin", "LinkedIn", "linkedin.com"),
    ("indeed", "Indeed", "indeed.com"),
];

fn site_name(id: &str) -> &str {
    SITES
        .iter()
        .find(|(s, _, _)| *s == id)
        .map_or(id, |(_, name, _)| name)
}

/// The site a link is on, when it is one of [`SITES`].
pub fn site_of(url: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    let host = url::Url::parse(url).ok()?.host_str()?.to_ascii_lowercase();
    SITES
        .iter()
        .find(|(_, _, h)| host == *h || host.ends_with(&format!(".{h}")))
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
    let profile = paths.load_profile();
    let progress = |words: String| handle.update(move |s, _| s.find_progress = words);

    let (mut added, mut notes, mut ran) = from_feeds(&paths, &profile, &progress);
    let feed_notes = notes.clone();
    handle.update(move |s, _| {
        s.find_notes = feed_notes;
        s.reload_found();
    });

    if !profile.sites.is_empty() {
        let (more, site_notes, sites_ran) =
            from_sites(&client, &model, &paths, &profile, &extra, None, &progress);
        added.extend(more);
        notes.extend(site_notes);
        ran |= sites_ran;
    }
    record_run(&paths, ran);
    let count = added.len();
    handle.update(move |s, _| {
        s.find_notes = notes;
        s.find_found = Some(count);
        s.find_progress = String::new();
        s.reload_found();
    });
    for job in added.iter().take(SCORE_AT_ONCE) {
        // A job the person started checking meanwhile is left to that check.
        if state::claim_score(&handle, &job.id) {
            state::score_now(&handle, &client, &paths, &model, &job.id);
        }
    }
    handle.update(|s, _| s.finding = false);
}

/// Notes the day in `found.json` once some source was read, so a run with no connection is
/// tried again on the next start.
fn record_run(paths: &Paths, ran: bool) {
    if ran {
        let _ = write_json(
            &paths.data.join("found.json"),
            &json!({ "last": store::today() }),
        );
    }
}

/// Whether the daily run is due: not yet run today, and the profile says what to look for.
pub fn due(paths: &Paths) -> bool {
    let profile = paths.load_profile();
    let last = read_json::<Value>(&paths.data.join("found.json"))
        .ok()
        .and_then(|v| v["last"].as_str().map(str::to_owned))
        .unwrap_or_default();
    last < store::today()
        && !profile.target_roles.is_empty()
        && (!profile.companies.is_empty() || !profile.sites.is_empty())
}

/// Dedupe keys of every job in the folder.
fn known(paths: &Paths) -> HashSet<String> {
    paths
        .load_jobs()
        .iter()
        .map(|(job, _)| jsa_feeds::dedupe_key(&job.url))
        .collect()
}

/// Postings from the boards of the employers in the profile that fit the roles, places, level and
/// things to avoid, saved as `found` jobs, newest first. Also returns one line per employer the
/// app could not follow or reach, and whether any board could be read.
pub fn from_feeds(
    paths: &Paths,
    profile: &Profile,
    progress: &dyn Fn(String),
) -> (Vec<Job>, Vec<String>, bool) {
    let mut keys = known(paths);
    let mut have: Vec<(String, String)> = paths
        .load_jobs()
        .into_iter()
        .map(|(job, _)| (job.title, job.company))
        .collect();
    let mut notes = Vec::new();
    let mut reached = false;
    let mut wanted: Vec<(jsa_feeds::Posting, String)> = Vec::new();
    for company in &profile.companies {
        let boards = jsa_feeds::find_boards(company);
        let Some(first) = boards.first() else {
            notes.push(format!(
                "We can't follow {company} yet. You can still paste links to its jobs."
            ));
            continue;
        };
        progress(format!("Looking at {company}'s jobs"));
        // The best match, and its other boards (some employers have one per region).
        for board in boards.iter().filter(|b| b.name == first.name) {
            let postings = match jsa_feeds::fetch_board(board) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("{company}: {e}");
                    notes.push(format!(
                        "We couldn't reach {company}'s jobs just now. We'll try again next time."
                    ));
                    continue;
                }
            };
            reached = true;
            for posting in postings {
                let key = jsa_feeds::dedupe_key(&posting.url);
                let company = if posting.company.is_empty() {
                    board.name.clone()
                } else {
                    posting.company.clone()
                };
                if keys.contains(&key)
                    || paths.seen(&posting.url)
                    || !jsa_feeds::matches(
                        &posting,
                        &profile.target_roles,
                        &profile.locations,
                        &profile.avoid,
                    )
                    || !jsa_feeds::seniority_fits(&posting.title, &profile.seniority)
                    || have
                        .iter()
                        .any(|(t, c)| same_job(t, c, &posting.title, &company))
                {
                    continue;
                }
                keys.insert(key);
                have.push((posting.title.clone(), company.clone()));
                wanted.push((posting, company));
            }
        }
    }
    // Newest posting first; postings without a date last.
    wanted.sort_by(|a, b| b.0.posted.cmp(&a.0.posted));
    let mut found = Vec::new();
    let mut read = 0;
    for (mut posting, company) in wanted {
        // Greenhouse and SmartRecruiters list postings without their text.
        if posting.description.trim().is_empty() {
            if read == FULL_TEXTS_PER_RUN {
                // Not saved or marked seen: the next run reads it.
                continue;
            }
            if read > 0 {
                std::thread::sleep(FULL_TEXT_PAUSE);
            }
            read += 1;
            if let Some(full) = full_posting(&posting) {
                posting.description = full.description;
                if posting.apply_url.is_empty() {
                    posting.apply_url = full.apply_url;
                }
            }
        }
        let job = Job {
            company,
            title: posting.title,
            location: posting.location,
            description: posting.description,
            url: posting.url,
            apply_url: posting.apply_url,
            source: ats_name(&posting.ats).to_owned(),
            ..Job::default()
        };
        match save_found(paths, job) {
            Ok(job) => found.push(job),
            Err(e) => eprintln!("Could not save a found job: {e}"),
        }
    }
    (found, notes, reached)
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

fn save_found(paths: &Paths, mut job: Job) -> Result<Job, String> {
    job.id = paths.new_job_id(&job.company, &job.title);
    job.status = "found".into();
    job.added = store::today();
    job.history.push(HistoryEntry {
        date: store::today(),
        status: "found".into(),
        note: format!("Found on {}", job.source),
    });
    paths.save_job(&job)?;
    paths.mark_seen(&job.url)?;
    paths.write_posting(&job)?;
    Ok(job)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct BrowseFound {
    postings: Vec<SitePosting>,
    blocked: Vec<Blocked>,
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
    reason: String,
}

/// Why the job sites cannot be searched now, in words for the person.
fn browser_missing(status: &BrowseStatus) -> Option<&'static str> {
    match status {
        BrowseStatus::Connected => None,
        BrowseStatus::Missing => {
            Some("We skipped LinkedIn and Indeed: the browser helper is missing from this install.")
        }
        BrowseStatus::NotConnected { .. } => Some(
            "We skipped LinkedIn and Indeed: the browser extension is not connected. Add it from the first-run steps, then try again.",
        ),
    }
}

/// Searches the ticked job sites through the person's browser with the `finder` agent, and saves
/// what it found as `found` jobs. Returns the jobs, one line per site that stopped the search, and
/// whether the search ran. With `query`, only postings that fit it are saved; without, the
/// profile's level decides.
pub fn from_sites(
    client: &Client,
    model: &ModelRef,
    paths: &Paths,
    profile: &Profile,
    extra: &str,
    query: Option<&SearchQuery>,
    progress: &dyn Fn(String),
) -> (Vec<Job>, Vec<String>, bool) {
    let sites: Vec<&(&str, &str, &str)> = SITES
        .iter()
        .filter(|(id, _, _)| profile.sites.iter().any(|s| s == id))
        .collect();
    if sites.is_empty() {
        return (Vec::new(), Vec::new(), false);
    }
    if let Some(why) = browser_missing(&browse::status()) {
        return (Vec::new(), vec![why.to_owned()], false);
    }
    let names: Vec<&str> = sites.iter().map(|(_, name, _)| *name).collect();
    progress(format!(
        "Looking on {} in your browser. This is slow on purpose.",
        names.join(" and ")
    ));
    let _one_at_a_time = BROWSER.lock().unwrap_or_else(|e| e.into_inner());
    let _ = write_json(&paths.data.join("known-jobs.json"), &known_urls(paths));
    let mut prompt = format!("Look for jobs on {}.", names.join(" and "));
    if !extra.trim().is_empty() {
        prompt = format!("{prompt} {}", extra.trim());
    }
    let hosts: Vec<&str> = sites.iter().map(|(_, _, host)| *host).collect();
    let result = browse_session(client, model, paths, &prompt, &hosts, None);
    let found = match result {
        Ok(found) => found,
        Err(e) => {
            return (
                Vec::new(),
                vec![format!(
                    "Looking on {} did not finish: {e}",
                    names.join(" and ")
                )],
                false,
            );
        }
    };

    let mut notes: Vec<String> = found
        .blocked
        .iter()
        .map(|b| {
            let name = site_name(&b.site);
            format!("{name} asked for a check we can't do for you: {}. Open {name} in your browser, then try again.", b.reason.trim().trim_end_matches('.'))
        })
        .collect();
    let (added, more) = save_site_postings(paths, profile, found.postings, query);
    notes.extend(more);
    (added, notes, true)
}

/// Saves what a job-site search brought back, leaving out the jobs the person has, postings seen
/// before, and those that do not fit the query (or, without one, the profile's level).
fn save_site_postings(
    paths: &Paths,
    profile: &Profile,
    postings: Vec<SitePosting>,
    query: Option<&SearchQuery>,
) -> (Vec<Job>, Vec<String>) {
    let mut keys = known(paths);
    let mut have: Vec<(String, String)> = paths
        .load_jobs()
        .into_iter()
        .map(|(job, _)| (job.title, job.company))
        .collect();
    let mut added = Vec::new();
    let mut notes = Vec::new();
    for p in postings {
        if p.url.trim().is_empty() || p.title.trim().is_empty() {
            continue;
        }
        let fits = match query {
            Some(q) => query_fits(&site_as_posting(&p), q),
            None => jsa_feeds::seniority_fits(&p.title, &profile.seniority),
        };
        let key = jsa_feeds::dedupe_key(&p.url);
        if !fits
            || keys.contains(&key)
            || paths.seen(&p.url)
            || have
                .iter()
                .any(|(t, c)| same_job(t, c, &p.title, &p.company))
        {
            continue;
        }
        keys.insert(key);
        have.push((p.title.clone(), p.company.clone()));
        let job = Job {
            company: p.company,
            title: p.title,
            location: p.location,
            description: p.description,
            url: p.url,
            source: site_name(&p.site).to_owned(),
            logo_url: p
                .logo_url
                .as_deref()
                .and_then(crate::logo::safe_logo_url)
                .unwrap_or_default(),
            ..Job::default()
        };
        match save_found(paths, job) {
            Ok(job) => added.push(job),
            Err(e) => notes.push(format!("A job could not be saved: {e}")),
        }
    }
    (added, notes)
}

fn site_as_posting(p: &SitePosting) -> jsa_feeds::Posting {
    jsa_feeds::Posting {
        ats: String::new(),
        board: String::new(),
        id: String::new(),
        url: p.url.clone(),
        apply_url: String::new(),
        company: p.company.clone(),
        title: p.title.clone(),
        location: p.location.clone(),
        remote: None,
        description: p.description.clone(),
        posted: None,
    }
}

/// Addresses of every job the person has, and of every posting added before (deleted ones too),
/// for the search to skip.
fn known_urls(paths: &Paths) -> Vec<String> {
    let mut urls: Vec<String> = paths
        .load_jobs()
        .into_iter()
        .map(|(job, _)| job.url)
        .collect();
    for key in paths.load_seen() {
        if key.starts_with("http") && !urls.contains(&key) {
            urls.push(key);
        }
    }
    urls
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

/// Runs the `finder` agent once with `ja-browse-jobs` and reads `browse-found.json`. A session for
/// a job (`job_id`) is recorded in it; any other is deleted at the end.
fn browse_session(
    client: &Client,
    model: &ModelRef,
    paths: &Paths,
    prompt: &str,
    hosts: &[&str],
    job_id: Option<&str>,
) -> Result<BrowseFound, String> {
    let out = paths.data.join("browse-found.json");
    let _ = std::fs::remove_file(&out);
    let session = client.create_session_as(
        "finder",
        "Look for jobs",
        model,
        json!({ "kind": "find", "hosts": hosts }),
    )?;
    if let Some(id) = job_id
        && let Err(e) = paths.add_session(id, &session)
    {
        let _ = client.delete_session(&session);
        return Err(format!("The job is gone: {e}"));
    }
    let result = (|| {
        client.prompt(&session, prompt, "ja-browse-jobs")?;
        client.wait(&session)?;
        read_json::<BrowseFound>(&out)
            .map_err(|_| "the assistant did not write down what it found".to_owned())
    })();
    if job_id.is_none() {
        let _ = client.delete_session(&session);
    }
    result
}

/// A pasted link: fills the job's company, title, location, posting and application address from
/// the applicant system's feed, or from the job site through the browser. Leaves the job as it
/// is when neither can read it; the scoring skill then reads the page itself.
pub fn read_pasted(
    client: &Client,
    model: &ModelRef,
    paths: &Paths,
    job_id: &str,
) -> Result<(), String> {
    let url = paths.load_job(job_id)?.url;
    let (p, apply_url) = match jsa_feeds::posting_from_url(&url) {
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
            let Some((_, _, host)) = site_of(&url) else {
                return Ok(());
            };
            if browse::status() != BrowseStatus::Connected {
                return Ok(());
            }
            let _one_at_a_time = BROWSER.lock().unwrap_or_else(|e| e.into_inner());
            let found = browse_session(
                client,
                model,
                paths,
                &format!("Read the posting at {url}."),
                &[host],
                Some(job_id),
            )?;
            let Some(p) = found.postings.into_iter().next() else {
                return Ok(());
            };
            (p, None)
        }
    };
    // From the folder again: it holds the sessions recorded meanwhile, and a job deleted while
    // its posting was read stays deleted.
    let mut job = paths
        .load_job(job_id)
        .map_err(|_| "The job was deleted while its posting was read.".to_owned())?;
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
    paths.save_job(&job)?;
    paths.write_posting(&job)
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
    let out = paths.data.join("sources.json");
    let _ = std::fs::remove_file(&out);
    let session =
        client.create_session("Suggest employers", model, json!({ "kind": "sources" }))?;
    let result = (|| {
        client.prompt(&session, "Suggest employers to watch.", "ja-sources")?;
        client.wait(&session)?;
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
}

/// What a search came back with: the best scored jobs, best first, and lines for the person.
#[derive(Debug, Default)]
pub struct QueryOutcome {
    pub job_ids: Vec<String>,
    pub notes: Vec<String>,
    /// New postings found and checked in this search.
    pub found: usize,
}

/// How many postings without text are read in full to look for a keyword, per search, shared
/// fairly between the companies.
const KEYWORD_READS: usize = 60;
/// How many companies one search looks at.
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

/// The companies to look at: each once, ignoring case, and no more than [`MAX_COMPANIES`].
pub fn search_companies(companies: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in companies.iter().map(|c| c.trim()).filter(|c| !c.is_empty()) {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(c)) {
            out.push(c.to_owned());
        }
    }
    out.truncate(MAX_COMPANIES);
    out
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
/// best `limit` only: the most keywords first, then the newest. `boards_for` and `fetch` are
/// `jsa_feeds::find_boards` and `jsa_feeds::fetch_board` outside tests.
pub fn query_boards(
    paths: &Paths,
    q: &SearchQuery,
    boards_for: &dyn Fn(&str) -> Vec<jsa_feeds::Board>,
    fetch: &dyn Fn(&jsa_feeds::Board) -> Result<Vec<jsa_feeds::Posting>, String>,
    read_full: &dyn Fn(&jsa_feeds::Posting) -> Option<jsa_feeds::Posting>,
    progress: &dyn Fn(String),
) -> (Vec<Job>, Vec<String>) {
    let mut keys = known(paths);
    let mut have: Vec<(String, String)> = paths
        .load_jobs()
        .into_iter()
        .map(|(job, _)| (job.title, job.company))
        .collect();
    let mut notes = Vec::new();
    let companies = search_companies(&q.companies);
    if companies.len() < q.companies.iter().filter(|c| !c.trim().is_empty()).count() {
        notes.push(format!(
            "I looked at the first {} companies only.",
            companies.len()
        ));
    }
    // Each company's postings that fit the place, level and things to avoid, newest first.
    let mut per_company: Vec<Vec<(jsa_feeds::Posting, String)>> = Vec::new();
    for company in &companies {
        let boards = boards_for(company);
        let Some(first) = boards.first() else {
            notes.push(format!(
                "We can't search {company}'s jobs yet. You can still paste links to them."
            ));
            continue;
        };
        progress(format!("Looking at {company}'s jobs"));
        let mut list = Vec::new();
        for board in boards.iter().filter(|b| b.name == first.name) {
            let postings = match fetch(board) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("{company}: {e}");
                    notes.push(format!("We couldn't reach {company}'s jobs just now."));
                    continue;
                }
            };
            for posting in postings {
                let key = jsa_feeds::dedupe_key(&posting.url);
                if keys.contains(&key) || paths.seen(&posting.url) || !query_frame_fits(&posting, q)
                {
                    continue;
                }
                keys.insert(key);
                let name = if posting.company.is_empty() {
                    board.name.clone()
                } else {
                    posting.company.clone()
                };
                list.push((posting, name));
            }
        }
        list.sort_by(|a, b| b.0.posted.cmp(&a.0.posted));
        per_company.push(list);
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
        notes.push(format!("I read {reads} of {wanted_reads} postings in full to look for your keywords. Ask again later to look further."));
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
    let mut chosen = Vec::new();
    for (_, posting, company) in fits {
        if chosen.len() == q.limit {
            break;
        }
        // The same job on two of the company's boards, or already saved.
        if have
            .iter()
            .any(|(t, c)| same_job(t, c, &posting.title, &company))
        {
            continue;
        }
        have.push((posting.title.clone(), company.clone()));
        chosen.push((posting, company));
    }

    let mut found = Vec::new();
    let mut full_reads = 0;
    for (mut posting, company) in chosen {
        if posting.description.trim().is_empty() {
            if full_reads > 0 || reads > 0 {
                std::thread::sleep(FULL_TEXT_PAUSE);
            }
            full_reads += 1;
            progress(format!("Reading {company}'s {} posting", posting.title));
            fill_text(&mut posting, read_full);
        }
        let job = Job {
            company,
            title: posting.title,
            location: posting.location,
            description: posting.description,
            url: posting.url,
            apply_url: posting.apply_url,
            source: ats_name(&posting.ats).to_owned(),
            ..Job::default()
        };
        match save_found(paths, job) {
            Ok(job) => found.push(job),
            Err(e) => eprintln!("Could not save a found job: {e}"),
        }
    }
    (found, notes)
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
            matches!(job.status.as_str(), "found" | "new")
                && score.as_ref().is_none_or(|s| s.check().is_err())
        })
        .map(|(job, _)| &job.id);
    new.iter()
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
        wanted.contains(&jsa_feeds::dedupe_key(&job.url)) && job.status != "not_for_me"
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

/// The Assistant's search: the named companies' boards, the ticked job sites when asked, and the
/// saved jobs that already fit. New ones are checked against the CV, up to `limit`, then the best
/// scored jobs come back, highest first. Blocks; shows progress in `chat_progress`.
pub fn run_query(
    handle: &AppHandle<State>,
    client: &Client,
    model: &ModelRef,
    paths: &Paths,
    q: &SearchQuery,
) -> QueryOutcome {
    let progress = |words: String| handle.update(move |s, _| s.chat_progress = words);
    let (from_boards, mut notes) = query_boards(
        paths,
        q,
        &|c| jsa_feeds::find_boards(c),
        &jsa_feeds::fetch_board,
        &full_posting,
        &progress,
    );

    // The job sites search for this query's level, not the profile's.
    let profile = Profile {
        seniority: q.seniority.clone(),
        ..paths.load_profile()
    };
    let mut from_web = Vec::new();
    if q.use_sites && !profile.sites.is_empty() {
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
            "This time search for {}. Keep at most {} postings.",
            if ask.is_empty() {
                "what the profile asks for".to_owned()
            } else {
                ask.join("; ")
            },
            q.limit
        );
        let (more, site_notes, _) =
            from_sites(client, model, paths, &profile, &extra, Some(q), &progress);
        from_web = more;
        notes.extend(site_notes);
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
    let total = to_check.len();
    for (i, id) in to_check.iter().enumerate() {
        progress(format!(
            "Checking {} of {total} jobs against your CV",
            i + 1
        ));
        // A job already being checked, such as one the person started, is left to that check.
        if state::claim_score(handle, id) {
            state::score_now(handle, client, paths, model, id);
        }
    }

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
        notes,
        found: new.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn temp_paths() -> Paths {
        let root = std::env::temp_dir().join(format!("jsa-find-{}", uuid::Uuid::new_v4().simple()));
        let paths = Paths {
            data: root.join("data"),
            oc_config: root.join("c"),
            oc_home: root.join("h"),
            logs: root.join("l"),
        };
        paths.ensure().unwrap();
        paths
    }

    #[test]
    fn job_sites_are_opt_in() {
        assert!(Profile::default().sites.is_empty());
        let paths = temp_paths();
        assert!(paths.load_profile().sites.is_empty());
    }

    #[test]
    fn daily_run_for_sites_only() {
        let paths = temp_paths();
        let mut profile = Profile {
            target_roles: vec!["Data Analyst".into()],
            ..Profile::default()
        };
        paths.save_profile(&profile).unwrap();
        assert!(!due(&paths), "nothing to look at");
        profile.sites = vec!["indeed".into()];
        paths.save_profile(&profile).unwrap();
        assert!(due(&paths), "a job site alone is enough");
        record_run(&paths, false);
        assert!(due(&paths), "a run that reached nothing is tried again");
        assert!(!paths.data.join("found.json").exists());
        record_run(&paths, true);
        assert!(!due(&paths));
    }

    #[test]
    fn offline_run_is_not_recorded() {
        let paths = temp_paths();
        // An employer the app cannot follow: no board is read.
        let profile = Profile {
            target_roles: vec!["Data Analyst".into()],
            companies: vec!["No Such Employer Zzqx".into()],
            ..Profile::default()
        };
        let (jobs, notes, reached) = from_feeds(&paths, &profile, &|_| {});
        assert!(jobs.is_empty() && !reached && notes.len() == 1);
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
            .mark_seen("https://uk.indeed.com/viewjob?jk=abc")
            .unwrap();
        paths
            .mark_seen("https://boards.greenhouse.io/acme/jobs/12345")
            .unwrap();
        let urls = known_urls(&paths);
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
    fn search(q: &SearchQuery) -> (Vec<Job>, Vec<String>) {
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
        query_boards(&paths, q, &boards_for, &fetch, &read_full, &|_| {})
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
            use_sites: false,
        };
        let (jobs, notes) = search(&q);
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
        assert!(jobs.iter().all(|j| j.status == "found"));
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("Nowhere Ltd"));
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
        assert!(
            jsa_feeds::seniority_fits("Data Analyst", "junior")
                && !jsa_feeds::seniority_fits("Lead Data Analyst", "junior")
                && !jsa_feeds::seniority_fits("Junior Analyst", "senior")
        );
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
    fn intermediate_is_not_junior() {
        assert!(jsa_feeds::seniority_fits(
            "Senior Data Analyst",
            "intermediate"
        ));
        assert!(jsa_feeds::seniority_fits("Data Analyst", "intermediate"));
        assert!(!jsa_feeds::seniority_fits("Head of Data", "intermediate"));
        assert!(!jsa_feeds::seniority_fits("Analytics Manager", "junior"));
        assert!(!jsa_feeds::seniority_fits("Snr Data Analyst", "junior"));
    }

    #[test]
    fn each_job_is_checked_once() {
        let job = |id: &str, status: &str| Job {
            id: id.into(),
            status: status.into(),
            ..Job::default()
        };
        let new = vec![job("A", "found"), job("B", "found")];
        // New jobs are saved before the folder is read again, so they are among the saved ones too.
        let saved = vec![
            (job("A", "found"), None),
            (job("C", "new"), None),
            (job("B", "found"), None),
            (job("D", "scored"), None),
        ];
        assert_eq!(jobs_to_check(&new, &saved, 10), vec!["A", "B", "C"]);
        assert_eq!(jobs_to_check(&new, &saved, 2), vec!["A", "B"]);
        let bad = store::Score {
            score: 9.0,
            ..store::Score::default()
        };
        assert_eq!(
            jobs_to_check(&[], &[(job("E", "found"), Some(bad))], 10),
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

    #[test]
    fn site_results_fit_the_query_before_they_are_saved() {
        let paths = temp_paths();
        let p = |url: &str, title: &str, company: &str, location: &str| SitePosting {
            site: "indeed".into(),
            url: url.into(),
            company: company.into(),
            title: title.into(),
            location: location.into(),
            description: "SQL every day.".into(),
            logo_url: None,
        };
        let q = SearchQuery {
            limit: 5,
            roles: vec!["Data Analyst".into()],
            seniority: "junior".into(),
            avoid: vec!["sales".into()],
            locations: vec!["London".into()],
            ..SearchQuery::default()
        };
        let postings = vec![
            p(
                "https://uk.indeed.com/viewjob?jk=1",
                "Data Analyst",
                "Monzo",
                "London",
            ),
            p(
                "https://uk.indeed.com/viewjob?jk=2",
                "Senior Data Analyst",
                "Wise",
                "London",
            ),
            p(
                "https://uk.indeed.com/viewjob?jk=3",
                "Sales Data Analyst",
                "Wise",
                "London",
            ),
            p(
                "https://uk.indeed.com/viewjob?jk=4",
                "Data Analyst",
                "Wise",
                "Paris",
            ),
        ];
        // The profile's level would let the senior one in; the query's does not.
        let profile = Profile {
            seniority: "senior".into(),
            ..Profile::default()
        };
        let (jobs, _) = save_site_postings(&paths, &profile, postings, Some(&q));
        assert_eq!(titles(&jobs), vec!["Monzo Data Analyst"]);
        assert!(
            !paths.seen("https://uk.indeed.com/viewjob?jk=2")
                && !paths.seen("https://uk.indeed.com/viewjob?jk=3")
        );
        assert_eq!(paths.load_jobs().len(), 1);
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
        let fetched = std::cell::Cell::new(0);
        let fetch = |_: &jsa_feeds::Board| {
            fetched.set(fetched.get() + 1);
            Ok(vec![
                posting("monzo", "1", "Data Analyst", "London", "SQL"),
                posting("monzo", "2", "Product Analyst", "London", "SQL"),
                posting("monzo-eu", "3", "Product Analyst", "Dublin", "SQL"),
            ])
        };
        let (jobs, _) = query_boards(&paths, &q, &|c| vec![board(c)], &fetch, &|_| None, &|_| {});
        assert_eq!(
            fetched.get(),
            1,
            "the same company named twice is looked at once"
        );
        assert_eq!(titles(&jobs), vec!["Monzo Product Analyst"]);
    }

    #[test]
    fn keyword_reads_are_shared_between_companies() {
        let paths = temp_paths();
        let companies: Vec<String> = (0..20).map(|i| format!("Co{i}")).collect();
        let q = SearchQuery {
            limit: 20,
            roles: vec!["Analyst".into()],
            keywords: vec!["fintech".into()],
            companies,
            ..SearchQuery::default()
        };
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
        let (jobs, notes) =
            query_boards(&paths, &q, &|c| vec![board(c)], &fetch, &read_full, &|_| {});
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
        assert!(
            notes.iter().any(|n| n.contains("first 15 companies")),
            "{notes:?}"
        );
        assert!(notes.iter().any(|n| n.contains("in full")), "{notes:?}");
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
    }
}

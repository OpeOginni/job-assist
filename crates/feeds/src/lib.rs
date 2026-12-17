//! Job postings from the public feeds of applicant-tracking systems.
//!
//! Reads employers' own public boards (Greenhouse, Lever, Ashby, Workable, SmartRecruiters,
//! Recruitee), with no keys and no scraping. Endpoints and parsing rules
//! follow career-ops (MIT, https://github.com/career-ops-hq/career-ops), `providers/*.mjs`.

mod ashby;
mod directory;
mod greenhouse;
mod http;
mod lever;
mod matching;
mod recruitee;
mod smartrecruiters;
mod text;
mod workable;

use serde_json::Value;
use url::Url;

pub use directory::find_boards;
pub use matching::{dedupe_key, matches, seniority_fits};
pub use text::html_to_text;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Board {
    pub ats: String,
    pub board: String,
    pub name: String,
    pub region: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Posting {
    pub ats: String,
    pub board: String,
    pub id: String,
    pub url: String,
    pub apply_url: String,
    pub company: String,
    pub title: String,
    pub location: String,
    pub remote: Option<bool>,
    /// Plain text, paragraphs and list items kept as lines.
    pub description: String,
    /// YYYY-MM-DD when the feed gives a date.
    pub posted: Option<String>,
}

/// All open postings on one board. Paged feeds: follow pages with a short pause between requests.
///
/// SmartRecruiters lists postings without their text: call [`posting_from_url`] on the ones worth
/// reading to get the description.
pub fn fetch_board(board: &Board) -> Result<Vec<Posting>, String> {
    match board.ats.as_str() {
        "greenhouse" => greenhouse::board(board),
        "lever" => lever::board(board),
        "ashby" => ashby::board(board),
        "workable" => workable::board(board),
        "smartrecruiters" => smartrecruiters::board(board),
        "recruitee" => recruitee::board(board),
        _ => Err("The app cannot read this kind of job board yet.".into()),
    }
}

/// A pasted link: `Ok(None)` when it is not a link this crate understands.
pub fn posting_from_url(url: &str) -> Result<Option<Posting>, String> {
    let Some(job) = job_ref(url) else {
        return Ok(None);
    };
    let mut board = Board {
        name: directory::name_for(job.ats, &job.board).unwrap_or_default(),
        ats: job.ats.into(),
        board: job.board,
        region: job.region,
    };
    let posting = match job.ats {
        "greenhouse" => greenhouse::one(&board, &job.id),
        "lever" => lever::one(&board, &job.id),
        "ashby" => ashby::one(&board, &job.id),
        "workable" => {
            if board.board.is_empty() {
                board.board = workable::account_for(&job.id)?;
                board.name = directory::name_for("workable", &board.board).unwrap_or_default();
            }
            workable::one(&board, &job.id)
        }
        "smartrecruiters" => smartrecruiters::one(&board, &job.id),
        "recruitee" => recruitee::one(&board, &job.id),
        _ => unreachable!(),
    };
    posting.map(Some)
}

/// A posting link taken apart: which system, which board, which posting.
pub(crate) struct JobRef {
    pub ats: &'static str,
    /// Empty for a Workable `apply.workable.com/j/{code}` link, which names no account.
    pub board: String,
    pub region: Option<String>,
    pub id: String,
}

const PATH_WORDS: &[&str] = &[
    "jobs",
    "embed",
    "job_app",
    "apply",
    "application",
    "j",
    "o",
    "c",
    "new",
];

pub(crate) fn job_ref(url: &str) -> Option<JobRef> {
    let url = Url::parse(url.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    // Fixed words in posting paths ("jobs", "apply", "j", ...) match in any case: "/acme/JOBS/123".
    let path: Vec<String> = url
        .path_segments()?
        .filter(|s| !s.is_empty())
        .map(|s| {
            if PATH_WORDS.contains(&s.to_ascii_lowercase().as_str()) {
                s.to_ascii_lowercase()
            } else {
                s.to_string()
            }
        })
        .collect();
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    greenhouse::job_ref(host, &path, &url)
        .or_else(|| lever::job_ref(host, &path))
        .or_else(|| ashby::job_ref(host, &path))
        .or_else(|| workable::job_ref(host, &path))
        .or_else(|| smartrecruiters::job_ref(host, &path))
        .or_else(|| recruitee::job_ref(host, &path))
}

// Small readers over feed JSON. Feeds leave fields out, send null, or change a number to a string.

pub(crate) fn s(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(t)) => t.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// A posting needs an id and a title: a feed entry without them is skipped, a single one is an error.
pub(crate) fn complete(p: Posting) -> Option<Posting> {
    (!p.id.is_empty() && !p.title.is_empty()).then_some(p)
}

pub(crate) fn date(text: &str) -> Option<String> {
    let d = text.trim().get(..10)?;
    let b = d.as_bytes();
    let ok = b.iter().enumerate().all(|(i, c)| {
        if i == 4 || i == 7 {
            *c == b'-'
        } else {
            c.is_ascii_digit()
        }
    });
    ok.then(|| d.to_string())
}

/// A board or posting name taken from a link: letters, digits and the marks in `marks`, so it
/// cannot change the API path it goes into.
pub(crate) fn slug_ok(slug: &str, marks: &str) -> bool {
    !slug.is_empty()
        && !slug.starts_with('.')
        && slug
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || marks.contains(c))
}

pub(crate) fn non_empty(parts: impl IntoIterator<Item = String>, sep: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for p in parts {
        let p = p.trim().to_string();
        if !p.is_empty() && !out.contains(&p) {
            out.push(p);
        }
    }
    out.join(sep)
}

pub(crate) fn remote_from_location(location: &str) -> Option<bool> {
    matching::says_remote(location).then_some(true)
}

#[cfg(test)]
mod fixture_tests;

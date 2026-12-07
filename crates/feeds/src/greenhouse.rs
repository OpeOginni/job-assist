//! Greenhouse: `boards-api.greenhouse.io/v1/boards/{board}/jobs`, one call, no paging.
//! The board is read without descriptions (with them a large board is 10 MB and takes minutes);
//! `one` reads a posting's text.
//! EU boards (`job-boards.eu.greenhouse.io`) are served by the same API host.
//! Follows career-ops `providers/greenhouse.mjs` (MIT).

use serde_json::Value;
use url::Url;

use crate::{
    Board, JobRef, Posting, complete, date, http, remote_from_location, s, text::html_to_text,
};

const HOSTS: &[&str] = &[
    "boards.greenhouse.io",
    "boards.eu.greenhouse.io",
    "job-boards.greenhouse.io",
    "job-boards.eu.greenhouse.io",
];

pub fn board(board: &Board) -> Result<Vec<Posting>, String> {
    let json = http::get_json(
        &format!(
            "https://boards-api.greenhouse.io/v1/boards/{}/jobs",
            board.board
        ),
        http::BOARD_GONE,
    )?;
    Ok(parse_board(&json, board))
}

pub fn one(board: &Board, id: &str) -> Result<Posting, String> {
    let json = http::get_json(
        &format!(
            "https://boards-api.greenhouse.io/v1/boards/{}/jobs/{id}",
            board.board
        ),
        http::POSTING_GONE,
    )?;
    parse_one(&json, board)
}

pub fn parse_one(json: &Value, board: &Board) -> Result<Posting, String> {
    complete(posting(json, board)).ok_or_else(|| http::UNREADABLE.into())
}

pub fn parse_board(json: &Value, board: &Board) -> Vec<Posting> {
    let jobs = json
        .get("jobs")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    jobs.iter()
        .filter_map(|j| complete(posting(j, board)))
        .collect()
}

fn posting(j: &Value, board: &Board) -> Posting {
    let location = j
        .pointer("/location/name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    let url = s(j, "absolute_url");
    let company = s(j, "company_name");
    Posting {
        ats: "greenhouse".into(),
        board: board.board.clone(),
        id: s(j, "id"),
        apply_url: url.clone(),
        url,
        company: if company.is_empty() {
            board.name.clone()
        } else {
            company
        },
        title: s(j, "title"),
        remote: remote_from_location(&location),
        location,
        description: html_to_text(&s(j, "content")),
        posted: date(&s(j, "first_published")).or_else(|| date(&s(j, "updated_at"))),
    }
}

/// `{boards,job-boards}[.eu].greenhouse.io/{board}/jobs/{id}` and `/embed/job_app?for={board}&token={id}`.
pub fn job_ref(host: &str, path: &[&str], url: &Url) -> Option<JobRef> {
    if !HOSTS.contains(&host) {
        return None;
    }
    let region = Some(if host.contains(".eu.") { "eu" } else { "us" }.to_string());
    let (board, id) = match path {
        [board, "jobs", id] => (board.to_string(), id.to_string()),
        ["embed", "job_app"] => {
            let get = |k: &str| {
                url.query_pairs()
                    .find(|(q, _)| q == k)
                    .map(|(_, v)| v.into_owned())
            };
            (get("for")?, get("token")?)
        }
        _ => return None,
    };
    // The board goes into an API path: a `for=a/b` query must not reach it.
    let board_ok = !board.is_empty()
        && board
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    (board_ok && !id.is_empty() && id.chars().all(|c| c.is_ascii_digit())).then_some(JobRef {
        ats: "greenhouse",
        board,
        region,
        id,
    })
}

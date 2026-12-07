//! Ashby: `api.ashbyhq.com/posting-api/job-board/{board}`, one call, no paging. The public API has
//! no single-posting call, so a link is read from its board. Follows career-ops `providers/ashby.mjs` (MIT).

use serde_json::Value;

use crate::{
    Board, JobRef, Posting, complete, date, http, lever::is_uuid, non_empty, s, slug_ok,
    text::html_to_text,
};

fn fetch(board: &Board, gone: &str) -> Result<Value, String> {
    http::get_json(
        &format!(
            "https://api.ashbyhq.com/posting-api/job-board/{}?includeCompensation=true",
            board.board
        ),
        gone,
    )
}

pub fn board(board: &Board) -> Result<Vec<Posting>, String> {
    Ok(parse_board(&fetch(board, http::BOARD_GONE)?, board))
}

pub fn one(board: &Board, id: &str) -> Result<Posting, String> {
    let json = fetch(board, http::POSTING_GONE)?;
    parse_board(&json, board)
        .into_iter()
        .find(|p| p.id.eq_ignore_ascii_case(id))
        .ok_or_else(|| http::POSTING_GONE.into())
}

pub fn parse_board(json: &Value, board: &Board) -> Vec<Posting> {
    let jobs = json
        .get("jobs")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    jobs.iter()
        .filter(|j| j.get("isListed").and_then(Value::as_bool) != Some(false))
        .filter_map(|j| complete(posting(j, board)))
        .collect()
}

fn posting(j: &Value, board: &Board) -> Posting {
    let secondary = j
        .get("secondaryLocations")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let location = non_empty(
        std::iter::once(s(j, "location")).chain(secondary.iter().map(|l| s(l, "location"))),
        " / ",
    );
    let remote =
        j.get("isRemote")
            .and_then(Value::as_bool)
            .or(match s(j, "workplaceType").as_str() {
                "Remote" => Some(true),
                "OnSite" | "Hybrid" => Some(false),
                _ => None,
            });
    let html = s(j, "descriptionHtml");
    let pay = j
        .pointer("/compensation/compensationTierSummary")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut description = if html.is_empty() {
        s(j, "descriptionPlain")
    } else {
        html_to_text(&html)
    };
    if !pay.is_empty() {
        description.push_str(&format!("\nPay: {pay}"));
    }
    Posting {
        ats: "ashby".into(),
        board: board.board.clone(),
        id: s(j, "id"),
        url: s(j, "jobUrl"),
        apply_url: s(j, "applyUrl"),
        company: if board.name.is_empty() {
            board.board.clone()
        } else {
            board.name.clone()
        },
        title: s(j, "title"),
        location,
        remote,
        description,
        posted: date(&s(j, "publishedAt")),
    }
}

/// `jobs.ashbyhq.com/{company}/{id}` and `/application`.
pub fn job_ref(host: &str, path: &[&str]) -> Option<JobRef> {
    if host != "jobs.ashbyhq.com" {
        return None;
    }
    match path {
        [board, id] | [board, id, "application"] if slug_ok(board, "-_.") && is_uuid(id) => {
            Some(JobRef {
                ats: "ashby",
                board: board.to_string(),
                region: None,
                id: id.to_lowercase(),
            })
        }
        _ => None,
    }
}

//! SmartRecruiters: `api.smartrecruiters.com/v1/companies/{company}/postings`, 100 per page. The list
//! has no posting text; `/postings/{id}` has it. Follows career-ops `providers/smartrecruiters.mjs` (MIT).

use serde_json::Value;

use crate::{
    Board, JobRef, Posting, complete, date, http, non_empty, s, slug_ok, text::html_to_text,
};

const PAGE: usize = 100;
/// Twenty pages is 2,000 postings: more than a person reads, and twenty requests at a human pace.
const MAX_PAGES: usize = 20;

pub fn board(board: &Board) -> Result<Vec<Posting>, String> {
    let mut all = Vec::new();
    for page in 0..MAX_PAGES {
        if page > 0 {
            std::thread::sleep(http::PAUSE);
        }
        let url = format!(
            "https://api.smartrecruiters.com/v1/companies/{}/postings?limit={PAGE}&offset={}",
            board.board,
            page * PAGE
        );
        let json = http::get_json(&url, http::BOARD_GONE)?;
        all.extend(parse_board(&json, board));
        if last_page(&json, page) {
            break;
        }
    }
    Ok(all)
}

/// Whether page `page` (from 0) is the board's last: it held less than a full page, or the
/// postings so far reach `totalFound` when the feed gives it.
fn last_page(json: &Value, page: usize) -> bool {
    // Count what the page held, not what was kept: a skipped entry does not end the board.
    let held = json
        .get("content")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let total = json.get("totalFound").and_then(Value::as_u64);
    held < PAGE || total.is_some_and(|t| ((page + 1) * PAGE) as u64 >= t)
}

pub fn one(board: &Board, id: &str) -> Result<Posting, String> {
    let url = format!(
        "https://api.smartrecruiters.com/v1/companies/{}/postings/{id}",
        board.board
    );
    parse_one(&http::get_json(&url, http::POSTING_GONE)?, board)
}

pub fn parse_one(json: &Value, board: &Board) -> Result<Posting, String> {
    complete(posting(json, board)).ok_or_else(|| http::UNREADABLE.into())
}

pub fn parse_board(json: &Value, board: &Board) -> Vec<Posting> {
    let jobs = json
        .get("content")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    jobs.iter()
        .filter_map(|j| complete(posting(j, board)))
        .collect()
}

/// A list item or a single posting: the single posting adds `jobAd`, `postingUrl` and `applyUrl`.
fn posting(j: &Value, board: &Board) -> Posting {
    let id = s(j, "id");
    let page = match s(j, "postingUrl") {
        u if u.is_empty() => format!("https://jobs.smartrecruiters.com/{}/{id}", board.board),
        u => u,
    };
    let loc = j.get("location").cloned().unwrap_or_default();
    let full = s(&loc, "fullLocation");
    let location = if full.is_empty() {
        non_empty(
            [
                s(&loc, "city"),
                s(&loc, "region"),
                s(&loc, "country").to_uppercase(),
            ],
            ", ",
        )
    } else {
        non_empty(full.split(',').map(str::to_string), ", ")
    };
    let sections = [
        "companyDescription",
        "jobDescription",
        "qualifications",
        "additionalInformation",
    ];
    let html: String = sections
        .iter()
        .filter_map(|k| j.pointer(&format!("/jobAd/sections/{k}")))
        .map(|sec| format!("<h3>{}</h3>{}", s(sec, "title"), s(sec, "text")))
        .collect();
    let company = j
        .pointer("/company/name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Posting {
        ats: "smartrecruiters".into(),
        board: board.board.clone(),
        apply_url: match s(j, "applyUrl") {
            u if u.is_empty() => page.clone(),
            u => u,
        },
        url: page,
        id,
        company: if !company.is_empty() {
            company.into()
        } else if board.name.is_empty() {
            board.board.clone()
        } else {
            board.name.clone()
        },
        title: s(j, "name"),
        location,
        remote: loc.get("remote").and_then(Value::as_bool),
        description: html_to_text(&html),
        posted: date(&s(j, "releasedDate")),
    }
}

/// `jobs.smartrecruiters.com/{company}/{id}` with or without the `-title-slug` after the id.
pub fn job_ref(host: &str, path: &[&str]) -> Option<JobRef> {
    if host != "jobs.smartrecruiters.com" && host != "careers.smartrecruiters.com" {
        return None;
    }
    let [company, posting, ..] = path else {
        return None;
    };
    let digits: String = posting.chars().take_while(char::is_ascii_digit).collect();
    let rest = &posting[digits.len()..];
    (slug_ok(company, "-_") && digits.len() >= 6 && (rest.is_empty() || rest.starts_with('-')))
        .then(|| JobRef {
            ats: "smartrecruiters",
            board: company.to_string(),
            region: None,
            id: digits,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(held: usize, total: Option<u64>) -> Value {
        let mut json = serde_json::json!({ "content": vec![serde_json::json!({}); held] });
        if let Some(t) = total {
            json["totalFound"] = t.into();
        }
        json
    }

    #[test]
    fn paging_stops_at_the_total_or_a_short_page() {
        // No total: a full page means there may be more.
        assert!(!last_page(&page(PAGE, None), 0));
        assert!(!last_page(&page(PAGE, None), 3));
        assert!(last_page(&page(PAGE - 1, None), 3));
        assert!(last_page(&page(0, None), 0));
        // A total ends the board when the pages so far reach it.
        assert!(!last_page(&page(PAGE, Some(250)), 0));
        assert!(!last_page(&page(PAGE, Some(250)), 1));
        assert!(last_page(&page(PAGE, Some(200)), 1));
        assert!(last_page(&page(PAGE, Some(0)), 0));
        assert!(last_page(&page(PAGE - 1, Some(1000)), 0));
    }
}

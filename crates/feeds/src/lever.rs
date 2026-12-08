//! Lever: `api.lever.co/v0/postings/{company}?mode=json` (EU: `api.eu.lever.co`), all postings in
//! one call. Follows career-ops `providers/lever.mjs` (MIT).

use serde_json::Value;

use crate::{Board, JobRef, Posting, complete, http, non_empty, s, slug_ok, text::html_to_text};

fn api(board: &Board) -> &'static str {
    if board.region.as_deref() == Some("eu") {
        "https://api.eu.lever.co"
    } else {
        "https://api.lever.co"
    }
}

pub fn board(board: &Board) -> Result<Vec<Posting>, String> {
    let json = http::get_json(
        &format!("{}/v0/postings/{}?mode=json", api(board), board.board),
        http::BOARD_GONE,
    )?;
    Ok(parse_board(&json, board))
}

pub fn one(board: &Board, id: &str) -> Result<Posting, String> {
    let json = http::get_json(
        &format!("{}/v0/postings/{}/{id}?mode=json", api(board), board.board),
        http::POSTING_GONE,
    )?;
    parse_one(&json, board)
}

pub fn parse_one(json: &Value, board: &Board) -> Result<Posting, String> {
    complete(posting(json, board)).ok_or_else(|| http::UNREADABLE.into())
}

pub fn parse_board(json: &Value, board: &Board) -> Vec<Posting> {
    json.as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|j| complete(posting(j, board)))
        .collect()
}

fn posting(j: &Value, board: &Board) -> Posting {
    let all = j
        .pointer("/categories/allLocations")
        .and_then(Value::as_array);
    let location = match all {
        Some(places) if !places.is_empty() => non_empty(
            places.iter().filter_map(Value::as_str).map(str::to_string),
            " / ",
        ),
        _ => j
            .pointer("/categories/location")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string(),
    };
    // The body is the description, then titled lists ("What you'll do"), then closing notes.
    let mut html = s(j, "description");
    for list in j
        .get("lists")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        html.push_str(&format!(
            "<h3>{}</h3><ul>{}</ul>",
            s(list, "text"),
            s(list, "content")
        ));
    }
    html.push_str(&s(j, "additional"));
    let remote = match s(j, "workplaceType").as_str() {
        "remote" => Some(true),
        "onsite" | "on-site" | "hybrid" => Some(false),
        _ => crate::remote_from_location(&location),
    };
    Posting {
        ats: "lever".into(),
        board: board.board.clone(),
        id: s(j, "id"),
        url: s(j, "hostedUrl"),
        apply_url: s(j, "applyUrl"),
        company: if board.name.is_empty() {
            board.board.clone()
        } else {
            board.name.clone()
        },
        title: s(j, "text"),
        location,
        remote,
        description: html_to_text(&html),
        posted: j
            .get("createdAt")
            .and_then(Value::as_i64)
            .map(date_from_millis),
    }
}

/// Unix milliseconds to YYYY-MM-DD (UTC). Howard Hinnant's civil-from-days.
fn date_from_millis(ms: i64) -> String {
    let z = ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// `jobs[.eu].lever.co/{company}/{id}` and `/apply`.
pub fn job_ref(host: &str, path: &[&str]) -> Option<JobRef> {
    let region = match host {
        "jobs.lever.co" => "us",
        "jobs.eu.lever.co" => "eu",
        _ => return None,
    };
    match path {
        [board, id] | [board, id, "apply"] if slug_ok(board, "-_.") && is_uuid(id) => {
            Some(JobRef {
                ats: "lever",
                board: board.to_string(),
                region: Some(region.into()),
                id: id.to_lowercase(),
            })
        }
        _ => None,
    }
}

pub fn is_uuid(id: &str) -> bool {
    id.len() == 36
        && id.char_indices().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == '-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates_from_millis() {
        assert_eq!(super::date_from_millis(0), "1970-01-01");
        assert_eq!(super::date_from_millis(1_796_072_328_947), "2026-11-30");
        assert_eq!(super::date_from_millis(951_782_400_000), "2000-02-29");
    }
}

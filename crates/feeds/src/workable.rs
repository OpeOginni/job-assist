//! Workable: `apply.workable.com/api/v1/widget/accounts/{account}?details=true` lists a board in one
//! call; `/api/v2/accounts/{account}/jobs/{shortcode}` reads one posting with its requirements and
//! benefits. Follows career-ops `providers/workable.mjs` (MIT).

use serde_json::Value;

use crate::{
    Board, JobRef, Posting, complete, date, http, non_empty, s, slug_ok, text::html_to_text,
};

pub fn board(board: &Board) -> Result<Vec<Posting>, String> {
    let url = format!(
        "https://apply.workable.com/api/v1/widget/accounts/{}?details=true",
        board.board
    );
    Ok(parse_board(&http::get_json(&url, http::BOARD_GONE)?, board))
}

pub fn one(board: &Board, shortcode: &str) -> Result<Posting, String> {
    let url = format!(
        "https://apply.workable.com/api/v2/accounts/{}/jobs/{shortcode}",
        board.board
    );
    parse_job(&http::get_json(&url, http::POSTING_GONE)?, board)
}

/// `apply.workable.com/j/{shortcode}` names no account; the page redirects to the one that does.
pub fn account_for(shortcode: &str) -> Result<String, String> {
    let target = http::redirect_target(&format!("https://apply.workable.com/j/{shortcode}"))?
        .ok_or(http::POSTING_GONE)?;
    let target = url::Url::parse("https://apply.workable.com/")
        .and_then(|base| base.join(&target))
        .map_err(|_| http::POSTING_GONE)?;
    let path: Vec<&str> = target
        .path_segments()
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .collect();
    std::thread::sleep(http::PAUSE);
    match path.as_slice() {
        [account, "j", _, ..]
            if target.host_str() == Some("apply.workable.com") && slug_ok(account, "-_") =>
        {
            Ok(account.to_string())
        }
        _ => Err(http::POSTING_GONE.into()),
    }
}

pub fn parse_board(json: &Value, board: &Board) -> Vec<Posting> {
    let company = match s(json, "name") {
        name if name.is_empty() => company(board),
        name => name,
    };
    let jobs = json
        .get("jobs")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    jobs.iter()
        .filter_map(|j| {
            let code = s(j, "shortcode");
            complete(Posting {
                ats: "workable".into(),
                board: board.board.clone(),
                url: page(board, &code),
                apply_url: match s(j, "application_url") {
                    u if u.is_empty() => format!("{}/apply", page(board, &code)),
                    u => u,
                },
                id: code,
                company: company.clone(),
                title: s(j, "title"),
                location: locations(j),
                remote: j.get("telecommuting").and_then(Value::as_bool),
                description: html_to_text(&s(j, "description")),
                posted: date(&s(j, "published_on")).or_else(|| date(&s(j, "created_at"))),
            })
        })
        .collect()
}

pub fn parse_job(j: &Value, board: &Board) -> Result<Posting, String> {
    let code = s(j, "shortcode");
    let mut html = s(j, "description");
    for (key, heading) in [("requirements", "Requirements"), ("benefits", "Benefits")] {
        let part = s(j, key);
        if !part.is_empty() {
            html.push_str(&format!("<h3>{heading}</h3>{part}"));
        }
    }
    complete(Posting {
        ats: "workable".into(),
        board: board.board.clone(),
        url: page(board, &code),
        apply_url: format!("{}/apply", page(board, &code)),
        id: code,
        company: company(board),
        title: s(j, "title"),
        location: locations(j),
        remote: j.get("remote").and_then(Value::as_bool),
        description: html_to_text(&html),
        posted: date(&s(j, "published")),
    })
    .ok_or_else(|| http::UNREADABLE.into())
}

fn company(board: &Board) -> String {
    if board.name.is_empty() {
        board.board.clone()
    } else {
        board.name.clone()
    }
}

fn page(board: &Board, code: &str) -> String {
    format!("https://apply.workable.com/{}/j/{code}", board.board)
}

fn locations(j: &Value) -> String {
    let places = j
        .get("locations")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let place = |l: &Value| non_empty([s(l, "city"), s(l, "region"), s(l, "country")], ", ");
    let listed = non_empty(
        places
            .iter()
            .filter(|l| l.get("hidden").and_then(Value::as_bool) != Some(true))
            .map(place),
        " / ",
    );
    if !listed.is_empty() {
        return listed;
    }
    match j.get("location") {
        Some(l @ Value::Object(_)) => place(l),
        _ => non_empty([s(j, "city"), s(j, "state"), s(j, "country")], ", "),
    }
}

/// `apply.workable.com/{account}/j/{shortcode}`, `/apply`, and `apply.workable.com/j/{shortcode}`.
pub fn job_ref(host: &str, path: &[&str]) -> Option<JobRef> {
    if host != "apply.workable.com" {
        return None;
    }
    let (board, code) = match path {
        ["j", code] | ["j", code, "apply"] => (String::new(), code),
        [account, "j", code] | [account, "j", code, "apply"] => (account.to_string(), code),
        _ => return None,
    };
    let valid = slug_ok(code, "") && (board.is_empty() || slug_ok(&board, "-_"));
    valid.then(|| JobRef {
        ats: "workable",
        board,
        region: None,
        id: code.to_uppercase(),
    })
}

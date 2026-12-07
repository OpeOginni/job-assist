//! Recruitee: `{company}.recruitee.com/api/offers/`, one call; `/api/offers/{slug}` for one posting.
//! Follows career-ops `providers/recruitee.mjs` (MIT).

use serde_json::Value;

use crate::{Board, JobRef, Posting, complete, date, http, s, slug_ok, text::html_to_text};

pub fn board(board: &Board) -> Result<Vec<Posting>, String> {
    let json = http::get_json(
        &format!("https://{}.recruitee.com/api/offers/", board.board),
        http::BOARD_GONE,
    )?;
    Ok(parse_board(&json, board))
}

pub fn one(board: &Board, slug: &str) -> Result<Posting, String> {
    let json = http::get_json(
        &format!("https://{}.recruitee.com/api/offers/{slug}", board.board),
        http::POSTING_GONE,
    )?;
    parse_one(&json, board)
}

pub fn parse_one(json: &Value, board: &Board) -> Result<Posting, String> {
    match json.get("offer") {
        Some(o) if !o.is_null() => {
            complete(posting(o, board)).ok_or_else(|| http::UNREADABLE.into())
        }
        _ => Err(http::POSTING_GONE.into()),
    }
}

pub fn parse_board(json: &Value, board: &Board) -> Vec<Posting> {
    let offers = json
        .get("offers")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    offers
        .iter()
        .filter(|o| matches!(s(o, "status").as_str(), "" | "published"))
        .filter_map(|o| complete(posting(o, board)))
        .collect()
}

fn posting(o: &Value, board: &Board) -> Posting {
    let slug = s(o, "slug");
    // The recruitee.com address, not `careers_url`: that is often the company's own domain, which
    // `posting_from_url` cannot read back. This one redirects there.
    let page = format!("https://{}.recruitee.com/o/{slug}", board.board);
    let company = s(o, "company_name");
    let flag = |k: &str| o.get(k).and_then(Value::as_bool);
    let remote = match (flag("remote"), flag("hybrid"), flag("on_site")) {
        (Some(true), _, _) => Some(true),
        (Some(false), _, _) | (_, Some(true), _) | (_, _, Some(true)) => Some(false),
        _ => None,
    };
    Posting {
        ats: "recruitee".into(),
        board: board.board.clone(),
        id: slug,
        apply_url: match s(o, "careers_apply_url") {
            u if u.is_empty() => format!("{page}/c/new"),
            u => u,
        },
        url: page,
        company: if !company.is_empty() {
            company
        } else if board.name.is_empty() {
            board.board.clone()
        } else {
            board.name.clone()
        },
        title: s(o, "title"),
        location: s(o, "location"),
        remote,
        description: html_to_text(&format!(
            "{}\n{}",
            s(o, "description"),
            s(o, "requirements")
        )),
        posted: date(&s(o, "published_at")).or_else(|| date(&s(o, "created_at"))),
    }
}

/// `{company}.recruitee.com/o/{slug}`, with an optional language prefix and `/c/new`.
pub fn job_ref(host: &str, path: &[&str]) -> Option<JobRef> {
    let company = host.strip_suffix(".recruitee.com")?;
    if company.is_empty() || company.contains('.') {
        return None;
    }
    let path = match path {
        [lang, rest @ ..]
            if lang.len() <= 5
                && *lang != "o"
                && lang.chars().all(|c| c.is_ascii_alphabetic() || c == '-') =>
        {
            rest
        }
        _ => path,
    };
    match path {
        ["o", slug] | ["o", slug, "c", "new"] if slug_ok(slug, "-_") => Some(JobRef {
            ats: "recruitee",
            board: company.to_string(),
            region: None,
            id: slug.to_string(),
        }),
        _ => None,
    }
}

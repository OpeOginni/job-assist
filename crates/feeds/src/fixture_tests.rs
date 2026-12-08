//! Parsing tests against real responses saved on 2026-12-07 (trimmed to two postings each).

use serde_json::Value;

use crate::{
    Board, Posting, ashby, greenhouse, job_ref, lever, recruitee, smartrecruiters, workable,
};

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn board(ats: &str, id: &str, name: &str) -> Board {
    Board {
        ats: ats.into(),
        board: id.into(),
        name: name.into(),
        region: None,
    }
}

fn clean(p: &Posting) {
    assert!(
        !p.id.is_empty() && !p.title.is_empty() && !p.company.is_empty(),
        "{p:?}"
    );
    assert!(
        p.url.starts_with("https://") && p.apply_url.starts_with("https://"),
        "{p:?}"
    );
    assert!(p.description.len() > 200, "{p:?}");
    for bad in ["<p", "<div", "&lt;", "&amp;", "&nbsp;", "\n\n"] {
        assert!(
            !p.description.contains(bad),
            "{bad:?} left in {}",
            p.description
        );
    }
}

#[test]
fn greenhouse_board_and_job() {
    let b = board("greenhouse", "anthropic", "");
    let postings = greenhouse::parse_board(&fixture("greenhouse_board.json"), &b);
    assert_eq!(postings.len(), 2);
    // The list carries no posting text.
    assert!(postings[0].description.is_empty());

    let p = &greenhouse::parse_one(&fixture("greenhouse_job.json"), &b).unwrap();
    clean(p);
    assert_eq!(
        (&p.id, &p.title, &p.posted),
        (&postings[0].id, &postings[0].title, &postings[0].posted)
    );
    assert_eq!(p.id, "5456619008");
    assert_eq!(p.title, "3P Revenue Accounting & Reporting");
    assert_eq!(p.company, "Anthropic");
    assert_eq!(p.location, "San Francisco, CA | Seattle, WA");
    assert_eq!(
        p.url,
        "https://job-boards.greenhouse.io/anthropic/jobs/5456619008"
    );
    assert_eq!(p.posted.as_deref(), Some("2026-10-19"));
    assert_eq!(p.remote, None);
    assert!(
        p.description.starts_with("About Anthropic\n"),
        "{}",
        p.description
    );
    assert!(
        p.description.lines().any(|l| l.starts_with("- ")),
        "{}",
        p.description
    );
}

#[test]
fn lever_board() {
    let postings = lever::parse_board(
        &fixture("lever_board.json"),
        &board("lever", "spotify", "Spotify"),
    );
    assert_eq!(postings.len(), 2);
    let p = &postings[0];
    clean(p);
    assert_eq!(p.id, "a7434f24-4a92-4771-9a5e-82d3f73da02f");
    assert_eq!(p.location, "London");
    assert_eq!(p.remote, Some(false));
    assert_eq!(p.company, "Spotify");
    assert_eq!(p.posted.as_deref(), Some("2026-11-30"));
    assert!(p.apply_url.ends_with("/apply"));
    assert!(
        p.description.contains("What You'll Do\n- "),
        "{}",
        p.description
    );
    assert!(p.description.contains("equal opportunity employer"));
}

#[test]
fn ashby_board() {
    let postings = ashby::parse_board(
        &fixture("ashby_board.json"),
        &board("ashby", "linear", "Linear"),
    );
    assert_eq!(postings.len(), 2);
    let p = &postings[0];
    clean(p);
    assert_eq!(p.title, "Senior / Staff Fullstack Engineer");
    assert_eq!(p.location, "Europe");
    assert_eq!(p.remote, Some(true));
    assert_eq!(p.posted.as_deref(), Some("2021-04-27"));
    assert!(p.description.starts_with("At Linear"), "{}", p.description);
}

#[test]
fn workable_board_and_job() {
    let b = board("workable", "huggingface", "");
    let postings = workable::parse_board(&fixture("workable_board.json"), &b);
    assert_eq!(postings.len(), 2);
    let p = &postings[0];
    clean(p);
    assert_eq!(p.id, "81B46579FE");
    assert_eq!(p.company, "Hugging Face");
    assert_eq!(p.location, "Paris, Île-de-France, France");
    assert_eq!(p.remote, Some(true));
    assert_eq!(p.posted.as_deref(), Some("2026-05-29"));
    assert_eq!(p.url, "https://apply.workable.com/huggingface/j/81B46579FE");

    let one = workable::parse_job(
        &fixture("workable_job.json"),
        &board("workable", "huggingface", "Hugging Face"),
    )
    .unwrap();
    clean(&one);
    assert_eq!(one.title, p.title);
    assert_eq!(one.location, p.location);
    assert_eq!(one.posted, p.posted);
    assert!(
        one.description
            .contains("\nRequirements\nPlease provide a cover letter"),
        "{}",
        one.description
    );
}

#[test]
fn smartrecruiters_board_and_job() {
    let b = board("smartrecruiters", "BoschGroup", "");
    let postings = smartrecruiters::parse_board(&fixture("smartrecruiters_board.json"), &b);
    assert_eq!(postings.len(), 2);
    let p = &postings[0];
    assert_eq!(p.id, "744000165685478");
    assert_eq!(p.company, "Bosch Group");
    assert_eq!(p.location, "bangalore, India");
    assert_eq!(p.remote, Some(false));
    assert_eq!(p.posted.as_deref(), Some("2026-12-07"));
    assert_eq!(
        p.url,
        "https://jobs.smartrecruiters.com/BoschGroup/744000165685478"
    );
    // The list carries no posting text.
    assert!(p.description.is_empty());

    let one = smartrecruiters::parse_board(
        &serde_json::json!({ "content": [fixture("smartrecruiters_job.json")] }),
        &b,
    )
    .remove(0);
    clean(&one);
    assert!(
        one.description.starts_with("Company Description\n"),
        "{}",
        one.description
    );
    assert_eq!(crate::dedupe_key(&one.url), crate::dedupe_key(&p.url));
}

#[test]
fn recruitee_board() {
    let postings = recruitee::parse_board(
        &fixture("recruitee_board.json"),
        &board("recruitee", "bunq", ""),
    );
    assert_eq!(postings.len(), 2);
    let p = &postings[0];
    clean(p);
    assert_eq!(p.id, "product-owner-reporting");
    assert_eq!(p.company, "bunq");
    assert_eq!(p.location, "Amsterdam, Noord-Holland, Netherlands");
    assert_eq!(p.remote, Some(false));
    assert_eq!(p.posted.as_deref(), Some("2026-12-03"));
    assert!(p.description.contains("\n- "), "{}", p.description);
}

#[test]
fn recognises_posting_links() {
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "https://boards.greenhouse.io/anthropic/jobs/5456619008",
            "greenhouse",
            "anthropic",
            "5456619008",
        ),
        (
            "https://job-boards.eu.greenhouse.io/acme/jobs/123?gh_src=x",
            "greenhouse",
            "acme",
            "123",
        ),
        (
            "https://boards.greenhouse.io/embed/job_app?for=stripe&token=42",
            "greenhouse",
            "stripe",
            "42",
        ),
        (
            "https://jobs.lever.co/spotify/a7434f24-4a92-4771-9a5e-82d3f73da02f",
            "lever",
            "spotify",
            "a7434f24-4a92-4771-9a5e-82d3f73da02f",
        ),
        (
            "https://jobs.eu.lever.co/blackshark/a7434f24-4a92-4771-9a5e-82d3f73da02f/apply",
            "lever",
            "blackshark",
            "a7434f24-4a92-4771-9a5e-82d3f73da02f",
        ),
        (
            "https://jobs.ashbyhq.com/linear/d3bc1ced-3ce4-4086-a050-555055dbb1ff/application",
            "ashby",
            "linear",
            "d3bc1ced-3ce4-4086-a050-555055dbb1ff",
        ),
        (
            "https://apply.workable.com/huggingface/j/81B46579FE/",
            "workable",
            "huggingface",
            "81B46579FE",
        ),
        (
            "https://apply.workable.com/j/81B46579FE",
            "workable",
            "",
            "81B46579FE",
        ),
        (
            "https://jobs.smartrecruiters.com/BoschGroup/744000165685478-calibration-engineer",
            "smartrecruiters",
            "BoschGroup",
            "744000165685478",
        ),
        (
            "https://bunq.recruitee.com/o/product-owner-reporting",
            "recruitee",
            "bunq",
            "product-owner-reporting",
        ),
        (
            "https://bunq.recruitee.com/en/o/product-owner-reporting/c/new",
            "recruitee",
            "bunq",
            "product-owner-reporting",
        ),
    ];
    for (url, ats, b, id) in cases {
        let r = job_ref(url).unwrap_or_else(|| panic!("not recognised: {url}"));
        assert_eq!(
            (r.ats, r.board.as_str(), r.id.as_str()),
            (*ats, *b, *id),
            "{url}"
        );
    }
    assert_eq!(
        job_ref("https://jobs.eu.lever.co/x/a7434f24-4a92-4771-9a5e-82d3f73da02f")
            .unwrap()
            .region
            .as_deref(),
        Some("eu")
    );
    for url in [
        "https://boards.greenhouse.io/anthropic",
        "https://jobs.lever.co/spotify",
        "https://jobs.ashbyhq.com/linear",
        "https://apply.workable.com/huggingface/",
        "https://jobs.smartrecruiters.com/BoschGroup",
        "https://bunq.recruitee.com/",
        "https://careers.bunq.com/o/product-owner-reporting",
        "https://www.linkedin.com/jobs/view/123",
        "https://acme.com/careers?gh_jid=123",
        "ftp://jobs.lever.co/a/b",
        "not a link",
    ] {
        assert!(job_ref(url).is_none(), "{url}");
        assert!(crate::posting_from_url(url).unwrap().is_none(), "{url}");
    }
}

#[test]
fn postings_without_id_or_title() {
    use serde_json::json;
    let b = board("x", "acme", "Acme");
    assert!(greenhouse::parse_board(&json!({"jobs": [{}]}), &b).is_empty());
    assert!(lever::parse_board(&json!([{}]), &b).is_empty());
    assert!(workable::parse_board(&json!({"jobs": [{}]}), &b).is_empty());
    assert!(smartrecruiters::parse_board(&json!({"content": [{}]}), &b).is_empty());
    assert!(recruitee::parse_board(&json!({"offers": [{}]}), &b).is_empty());
    assert!(ashby::parse_board(&json!({"jobs": [{}]}), &b).is_empty());
    assert!(greenhouse::parse_one(&json!({}), &b).is_err());
    assert!(lever::parse_one(&json!({}), &b).is_err());
    assert!(workable::parse_job(&json!({}), &b).is_err());
    assert!(smartrecruiters::parse_one(&json!({}), &b).is_err());
    assert!(recruitee::parse_one(&json!({"offer": null}), &b).is_err());
    assert!(recruitee::parse_one(&json!({}), &b).is_err());
}

//! Live checks against one real board per system. Run with `cargo test -p jsa-feeds -- --ignored`.

use jsa_feeds::{Board, fetch_board, posting_from_url};

fn check(ats: &str, board: &str, region: Option<&str>) {
    let b = Board {
        ats: ats.into(),
        board: board.into(),
        name: String::new(),
        region: region.map(Into::into),
    };
    let postings = fetch_board(&b).unwrap_or_else(|e| panic!("{ats}/{board}: {e}"));
    assert!(!postings.is_empty(), "{ats}/{board}: no postings");
    let first = &postings[0];
    assert!(
        !first.title.is_empty() && first.url.starts_with("https://"),
        "{first:?}"
    );
    // The board's own link for a posting reads back as that posting, with its full text.
    let one = posting_from_url(&first.url)
        .unwrap_or_else(|e| panic!("{}: {e}", first.url))
        .expect("link recognised");
    assert_eq!(one.title, first.title);
    assert_eq!(
        jsa_feeds::dedupe_key(&one.url),
        jsa_feeds::dedupe_key(&first.url)
    );
    assert!(
        one.description.len() > 200,
        "{}: short description",
        first.url
    );
    eprintln!(
        "{ats}/{board}: {} postings; first {:?} at {:?}, posted {:?}",
        postings.len(),
        first.title,
        first.location,
        first.posted
    );
}

#[test]
#[ignore]
fn greenhouse_live() {
    check("greenhouse", "anthropic", Some("us"));
}

#[test]
#[ignore]
fn greenhouse_eu_live() {
    check("greenhouse", "cambridgeconsultantslimited", Some("eu"));
}

#[test]
#[ignore]
fn lever_live() {
    check("lever", "spotify", Some("us"));
}

#[test]
#[ignore]
fn lever_eu_live() {
    check("lever", "blackshark", Some("eu"));
}

#[test]
#[ignore]
fn ashby_live() {
    check("ashby", "linear", None);
}

#[test]
#[ignore]
fn workable_live() {
    check("workable", "huggingface", None);
}

#[test]
#[ignore]
fn workable_short_link_live() {
    let b = Board {
        ats: "workable".into(),
        board: "huggingface".into(),
        name: String::new(),
        region: None,
    };
    let code = fetch_board(&b).unwrap()[0].id.clone();
    let one = posting_from_url(&format!("https://apply.workable.com/j/{code}"))
        .unwrap()
        .unwrap();
    assert_eq!(one.board, "huggingface");
    assert_eq!(one.company, "Hugging Face");
}

#[test]
#[ignore]
fn smartrecruiters_live() {
    check("smartrecruiters", "BoschGroup", None);
}

#[test]
#[ignore]
fn recruitee_live() {
    check("recruitee", "bunq", None);
}

#[test]
#[ignore]
fn missing_board_says_so() {
    let b = Board {
        ats: "lever".into(),
        board: "no-such-board-jsa-test".into(),
        name: String::new(),
        region: None,
    };
    assert_eq!(
        fetch_board(&b).unwrap_err(),
        "This company's job board could not be found. It may have moved."
    );
}

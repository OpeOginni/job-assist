//! Company name -> job boards, from the bundled career-ops employer registry (CC BY 4.0,
//! see `data/ATTRIBUTION.md`). `data/build-directory.py` makes `boards.tsv`.

use std::sync::OnceLock;

use crate::{Board, matching::fold};

const BOARDS: &str = include_str!("../data/boards.tsv");
const MAX_RESULTS: usize = 10;
/// Words that people leave out or add when typing a company name: legal forms ("Inc", "GmbH"),
/// and "Group", "Careers" or ".com" ("Booking.com" is "Booking").
const SUFFIXES: &[&str] = &[
    "inc",
    "incorporated",
    "ltd",
    "limited",
    "llc",
    "llp",
    "lp",
    "gmbh",
    "ag",
    "sa",
    "sas",
    "sarl",
    "srl",
    "spa",
    "bv",
    "nv",
    "plc",
    "corp",
    "corporation",
    "co",
    "company",
    "oy",
    "ab",
    "as",
    "aps",
    "kg",
    "se",
    "pty",
    "pte",
    "kk",
    "group",
    "holding",
    "holdings",
    "careers",
    "career",
    "jobs",
    "com",
];

/// ats, region, board, name, and the name normalised.
type Row = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    String,
);

fn rows() -> &'static [Row] {
    static ROWS: OnceLock<Vec<Row>> = OnceLock::new();
    ROWS.get_or_init(|| {
        BOARDS
            .lines()
            .filter_map(|line| {
                let mut f = line.split('\t');
                let (ats, region, board, name) = (f.next()?, f.next()?, f.next()?, f.next()?);
                Some((ats, region, board, name, normalise(name)))
            })
            .collect()
    })
}

fn board(ats: &str, region: &str, board: &str, name: &str) -> Board {
    Board {
        ats: ats.into(),
        board: board.into(),
        name: name.into(),
        region: (!region.is_empty()).then(|| region.into()),
    }
}

fn normalise(name: &str) -> String {
    // Initials written with dots are one word: "S.A." is "sa", "L.L.C." is "llc".
    let folded: String = fold(name)
        .split_whitespace()
        .map(|w| {
            let letters: Vec<&str> = w.split('.').filter(|l| !l.is_empty()).collect();
            if letters.len() > 1 && letters.iter().all(|l| l.chars().count() == 1) {
                letters.concat()
            } else {
                w.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let mut words: Vec<&str> = folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    while words.len() > 1 && SUFFIXES.contains(words.last().unwrap()) {
        words.pop();
    }
    words.join(" ")
}

/// Company name typed by the person -> boards in the bundled directory, best match first.
/// The same name (give or take "Inc" or "Group"), then the board's own id. Nothing else: "Marriott"
/// must not find "Marriott Marquis City Center Doha".
pub fn find_boards(company: &str) -> Vec<Board> {
    let wanted = normalise(company);
    if wanted.is_empty() {
        return Vec::new();
    }
    let compact: String = wanted.replace(' ', "");
    let (mut exact, mut by_id) = (Vec::new(), Vec::new());
    for (ats, region, id, name, have) in rows() {
        if *have == wanted {
            exact.push(board(ats, region, id, name));
        } else if id.eq_ignore_ascii_case(&compact) {
            by_id.push(board(ats, region, id, name));
        }
    }
    exact.into_iter().chain(by_id).take(MAX_RESULTS).collect()
}

/// The employer's name for a board, when the directory knows it.
pub(crate) fn name_for(ats: &str, id: &str) -> Option<String> {
    rows()
        .iter()
        .find(|(a, _, b, _, _)| *a == ats && b.eq_ignore_ascii_case(id))
        .map(|(_, _, _, name, _)| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_names() {
        assert_eq!(normalise("Acme, Inc."), "acme");
        assert_eq!(normalise("ACME GmbH & Co. KG"), "acme");
        assert_eq!(normalise("Hugging Face"), "hugging face");
        assert_eq!(normalise("Co"), "co");
        assert_eq!(normalise("Nestlé Group"), "nestle");
        assert_eq!(normalise("Booking.com"), "booking");
        assert_eq!(normalise("Acme S.A."), "acme");
        assert_eq!(normalise("Acme L.L.C."), "acme");
        assert_eq!(normalise("Acme, S.p.A."), "acme");
        assert_eq!(normalise("Acme B.V."), "acme");
        assert_eq!(normalise("Acme S.A.S"), "acme");
        assert_eq!(normalise("J.P. Morgan"), "jp morgan");
        assert_eq!(normalise("A.B.C."), "abc");
    }

    #[test]
    fn finds_boards() {
        let found = find_boards("anthropic");
        assert_eq!(
            found[0],
            board("greenhouse", "us", "anthropic", "Anthropic")
        );

        let found = find_boards("Hugging Face Inc");
        assert!(
            found
                .iter()
                .any(|b| b.ats == "workable" && b.board == "huggingface"),
            "{found:?}"
        );

        // Lever and Greenhouse EU boards carry their region.
        assert!(
            find_boards("Aave Labs")
                .iter()
                .any(|b| b.ats == "lever" && b.region.as_deref() == Some("eu"))
        );

        // Exact matches come before prefix matches.
        let found = find_boards("Stripe");
        assert_eq!(found[0].name, "Stripe");

        assert!(find_boards("  ").is_empty());
        assert!(find_boards("zzzz no such employer zzzz").is_empty());
        assert!(find_boards("a").len() <= MAX_RESULTS);
    }

    #[test]
    fn no_guessing_from_the_start_of_a_name() {
        assert!(
            find_boards("Marriott")
                .iter()
                .all(|b| !b.name.contains("Doha"))
        );
        assert!(
            find_boards("Unilever")
                .iter()
                .all(|b| !b.name.contains("Prestige"))
        );
        assert!(
            find_boards("Meta")
                .iter()
                .all(|b| normalise(&b.name) == "meta" || b.board.eq_ignore_ascii_case("meta"))
        );
        // "Group" is a word people leave out.
        assert!(
            find_boards("Bosch Group")
                .iter()
                .any(|b| b.board == "BoschGroup")
        );
    }

    #[test]
    fn name_lookup() {
        assert_eq!(name_for("recruitee", "bunq").as_deref(), Some("bunq"));
        assert_eq!(name_for("lever", "no-such-board-xyz"), None);
    }
}

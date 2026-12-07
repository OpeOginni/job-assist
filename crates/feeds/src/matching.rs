//! The cheap title and location filter, and the same-posting key.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
use url::Url;

use crate::Posting;

const STOP_WORDS: &[&str] = &[
    "a", "an", "and", "at", "for", "in", "of", "or", "the", "to", "with",
];

/// Cheap filter before any AI scoring: does the title fit one of the wanted roles, the location fit
/// one of the wanted places ("Remote" matches remote postings), and nothing in `avoid` match the title?
pub fn matches(
    posting: &Posting,
    roles: &[String],
    locations: &[String],
    avoid: &[String],
) -> bool {
    let wanted_roles: Vec<&String> = roles.iter().filter(|r| !words(r).is_empty()).collect();
    if !wanted_roles.is_empty() && !wanted_roles.iter().any(|r| has_words(&posting.title, r)) {
        return false;
    }
    if avoid
        .iter()
        .any(|a| !words(a).is_empty() && has_words(&posting.title, a))
    {
        return false;
    }
    // Places keep their stop words: "OR", "IN" and "AT" are state and country codes.
    let places: Vec<&String> = locations.iter().filter(|l| !tokens(l).is_empty()).collect();
    places.is_empty()
        // A gap in the feed must not hide a real job.
        || (posting.location.trim().is_empty() && posting.remote.is_none())
        || places.iter().any(|place| location_fits(posting, place))
}

fn location_fits(posting: &Posting, place: &str) -> bool {
    // A place of one word keeps it whatever it is ("OR", "IN"). In a longer one ("Remote in
    // Europe") the filler words are not required of the posting.
    let all = tokens(place);
    let wanted = if all.len() > 1 && !words(place).is_empty() {
        words(place)
    } else {
        all
    };
    if wanted.iter().any(|w| w == "remote") {
        // The location text only decides when the feed gives no flag: "London (No Remote)".
        let is_remote = posting
            .remote
            .unwrap_or_else(|| says_remote(&posting.location));
        let rest: Vec<String> = wanted.into_iter().filter(|w| w != "remote").collect();
        return is_remote
            && (rest.is_empty()
                || posting.location.trim().is_empty()
                || contains_all(&posting.location, &rest));
    }
    if posting.location.trim().is_empty() {
        return true;
    }
    contains_all(&posting.location, &wanted)
}

/// Every significant word of `needle` appears as a whole word in `haystack`, ignoring case,
/// accents and punctuation. Plurals count both ways ("Nurses" has "Nurse", "Secretary" has
/// "Secretaries"). A two-letter word matches only itself ("LA" is not in "Las Vegas").
fn has_words(haystack: &str, needle: &str) -> bool {
    contains_all(haystack, &words(needle))
}

/// Whether a location says remote: "Remote - US" does, "London (No Remote)" does not.
pub(crate) fn says_remote(location: &str) -> bool {
    let words = split(location);
    words.iter().enumerate().any(|(i, w)| {
        w == "remote" && (i == 0 || !matches!(words[i - 1].as_str(), "no" | "not" | "non"))
    })
}

fn contains_all(haystack: &str, wanted: &[String]) -> bool {
    // "Co-ordinator", "Co ordinator" and "Coordinator" are the same word.
    let parts = split(haystack);
    let mut hay: Vec<String> = parts.windows(2).map(|p| p.concat()).collect();
    hay.extend(tokens(haystack));
    hay.extend(parts);
    wanted.iter().all(|w| hay.iter().any(|h| same_word(h, w)))
}

fn same_word(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if short.len() <= 2 || short == long {
        return short == long;
    }
    let Some(end) = long.strip_prefix(short) else {
        return short
            .strip_suffix('y')
            .is_some_and(|stem| long.strip_prefix(stem) == Some("ies"));
    };
    matches!(end, "s" | "es")
}

fn words(text: &str) -> Vec<String> {
    tokens(text)
        .into_iter()
        .filter(|w| !STOP_WORDS.contains(&w.as_str()))
        .collect()
}

/// Words as typed: a hyphenated word stays one ("co-ordinator" is "coordinator").
fn tokens(text: &str) -> Vec<String> {
    fold(text)
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .map(|w| w.replace('-', ""))
        .filter(|w| !w.is_empty())
        .collect()
}

/// Words split at every mark: "Entry-Level" is "entry", "level".
fn split(text: &str) -> Vec<String> {
    fold(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Lowercase, without accents or apostrophes: "Zürich" is "zurich", "Children's" is "childrens".
pub(crate) fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c) && !matches!(c, '\'' | '\u{2019}'))
        .collect::<String>()
        .to_lowercase()
}

/// Same posting, same key, whatever tracking parameters the link carries.
///
/// A link to a known system gives a short key (`greenhouse:{id}`, `lever:{id}`, ...); any other
/// link gives the URL without tracking parameters, fragment, trailing slash or case in the path.
/// Rules follow career-ops `url-key.mjs` `canonicalJobKey` and `scan.mjs` `normalizeUrlForDedup` (MIT).
pub fn dedupe_key(url: &str) -> String {
    let trimmed = url.trim();
    if let Some(job) = crate::job_ref(trimmed) {
        let id = job.id.to_lowercase();
        return match job.ats {
            "smartrecruiters" | "recruitee" => {
                format!("{}:{}/{id}", job.ats, job.board.to_lowercase())
            }
            ats => format!("{ats}:{id}"),
        };
    }
    let Ok(mut parsed) = Url::parse(trimmed) else {
        return trimmed.to_string();
    };
    // Company career pages that embed a Greenhouse board carry the posting id in `gh_jid`.
    if let Some((_, id)) = parsed.query_pairs().find(|(k, _)| k == "gh_jid")
        && !id.is_empty()
        && id.chars().all(|c| c.is_ascii_digit())
    {
        return format!("greenhouse:{id}");
    }
    let mut kept: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| !is_tracking(k))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    kept.sort();
    parsed.set_query(None);
    if !kept.is_empty() {
        parsed.query_pairs_mut().extend_pairs(kept);
    }
    parsed.set_fragment(None);
    if parsed.scheme() == "http" {
        let _ = parsed.set_scheme("https");
    }
    let path = parsed.path().trim_end_matches('/').to_lowercase();
    parsed.set_path(if path.is_empty() { "/" } else { &path });
    let _ = parsed.set_host(
        parsed
            .host_str()
            .map(|h| h.trim_start_matches("www.").to_string())
            .as_deref(),
    );
    parsed.to_string()
}

/// Whether a job title can be at the person's level. Only a title that states another level says
/// no: a junior person skips "Senior", "Principal", "Director" or "Head of" titles, a senior one skips
/// "Intern", "Junior" or "Apprentice" titles. Words that only sometimes mean a level ("Staff Nurse",
/// "Account Manager", "Lead Generation", "Graduate Teaching Assistant", "Trainee Solicitor") pass
/// and are left to the AI scorer. An empty or unknown level takes every title.
pub fn seniority_fits(title: &str, seniority: &str) -> bool {
    // The person's own level, in their words.
    const EARLY: &[&str] = &[
        "intern",
        "internship",
        "graduate",
        "grad",
        "junior",
        "jr",
        "entry",
        "trainee",
        "apprentice",
        "apprenticeship",
        "student",
    ];
    const LATE: &[&str] = &[
        "senior",
        "sr",
        "snr",
        "staff",
        "principal",
        "lead",
        "director",
        "vp",
        "head",
        "manager",
        "chief",
        "executive",
    ];
    // Words that set a title's level in any line of work.
    const JUNIOR_TITLE: &[&str] = &[
        "intern",
        "internship",
        "junior",
        "jr",
        "entry level",
        "apprentice",
        "apprenticeship",
    ];
    const SENIOR_TITLE: &[&str] = &[
        "senior",
        "sr",
        "snr",
        "principal",
        "director",
        "vp",
        "svp",
        "evp",
        "vice president",
        "chief",
        "head of",
    ];
    const TOP_TITLE: &[&str] = &[
        "director",
        "vp",
        "svp",
        "evp",
        "vice president",
        "chief",
        "head of",
    ];
    let want = split(seniority);
    let title = split(title);
    let has = |list: &[&str]| {
        list.iter().any(|phrase| {
            let phrase: Vec<&str> = phrase.split(' ').collect();
            title
                .windows(phrase.len())
                .any(|w| w.iter().zip(&phrase).all(|(a, b)| a == b))
        })
    };
    let wants = |list: &[&str]| want.iter().any(|w| list.contains(&w.as_str()));
    if wants(EARLY) {
        // "Junior Product Manager" names its level: it fits.
        return has(JUNIOR_TITLE) || !has(SENIOR_TITLE);
    }
    if wants(LATE) {
        return has(SENIOR_TITLE) || !has(JUNIOR_TITLE);
    }
    if want
        .iter()
        .any(|w| matches!(w.as_str(), "mid" | "intermediate"))
    {
        return !has(&["intern", "internship", "apprentice", "apprenticeship"]) && !has(TOP_TITLE);
    }
    true
}

fn is_tracking(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    key.starts_with("utm_")
        || matches!(
            key.as_str(),
            "ref"
                | "src"
                | "source"
                | "gh_src"
                | "lever-origin"
                | "lever-source"
                | "rltr"
                | "language"
                | "lang"
                | "locale"
                | "gclid"
                | "fbclid"
                | "trk"
                | "oga"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seniority() {
        for title in [
            "Senior Data Analyst",
            "Sr. Data Analyst",
            "Snr Staff Nurse",
            "Principal Analyst",
            "Director of Nursing",
            "VP, Analytics",
            "Vice President Data",
            "Head of Finance",
            "Chief Engineer",
        ] {
            assert!(!seniority_fits(title, "junior"), "{title}");
            assert!(!seniority_fits(title, "Entry level"), "{title}");
            assert!(seniority_fits(title, "senior"), "{title}");
        }
        for title in [
            "Data Analyst Intern",
            "Junior Data Analyst",
            "Jr Analyst",
            "Data Analyst (Entry-Level)",
            "Apprentice Electrician",
        ] {
            assert!(!seniority_fits(title, "senior"), "{title}");
            assert!(!seniority_fits(title, "Staff"), "{title}");
            assert!(seniority_fits(title, "junior"), "{title}");
        }
        // Words that only sometimes name a level, no level, or both: kept.
        for (title, level) in [
            ("Staff Nurse", "junior"),
            ("Account Manager", "junior"),
            ("Office Manager", "junior"),
            ("Case Manager", "entry level"),
            ("Social Media Manager", "junior"),
            ("Lead Generation Specialist", "junior"),
            ("Assistant Store Manager", "junior"),
            ("Graduate Teaching Assistant", "senior"),
            ("Trainee Solicitor", "senior"),
            ("Data Entry Clerk", "senior"),
            ("Data Analyst", "junior"),
            ("Analyst II", "junior"),
            ("Junior Product Manager", "junior"),
            ("Forehead Designer", "junior"),
            ("Head Chef", "junior"),
        ] {
            assert!(seniority_fits(title, level), "{title} / {level}");
        }
        assert!(seniority_fits("Data Analyst", "senior"));
        assert!(seniority_fits("Senior Data Analyst", ""));
        assert!(seniority_fits("Data Analyst Intern", "whatever"));
        assert!(seniority_fits("Senior Data Analyst", "mid"));
        assert!(
            !seniority_fits("Data Analyst Intern", "mid") && !seniority_fits("Head of Data", "mid")
        );
    }

    fn posting(title: &str, location: &str, remote: Option<bool>) -> Posting {
        Posting {
            ats: "lever".into(),
            board: "acme".into(),
            id: "1".into(),
            url: String::new(),
            apply_url: String::new(),
            company: "Acme".into(),
            title: title.into(),
            location: location.into(),
            remote,
            description: String::new(),
            posted: None,
        }
    }

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn roles_match_whole_words() {
        let none: Vec<String> = vec![];
        assert!(matches(
            &posting("Senior Data Analyst", "", None),
            &v(&["Analyst"]),
            &none,
            &none
        ));
        assert!(!matches(
            &posting("Psychoanalyst", "", None),
            &v(&["Analyst"]),
            &none,
            &none
        ));
        assert!(matches(
            &posting("QA Engineer", "", None),
            &v(&["qa"]),
            &none,
            &none
        ));
        assert!(!matches(
            &posting("Quality Engineer", "", None),
            &v(&["QA"]),
            &none,
            &none
        ));
        assert!(!matches(
            &posting("PMO Lead", "", None),
            &v(&["PM"]),
            &none,
            &none
        ));
        assert!(matches(
            &posting("PM, Payments", "", None),
            &v(&["PM"]),
            &none,
            &none
        ));
        // All significant words, in any order; stop words ignored.
        assert!(matches(
            &posting("Manager, Product (Growth)", "", None),
            &v(&["Product Manager"]),
            &none,
            &none
        ));
        assert!(matches(
            &posting("Head of Finance", "", None),
            &v(&["Head Finance"]),
            &none,
            &none
        ));
        assert!(!matches(
            &posting("Product Designer", "", None),
            &v(&["Product Manager"]),
            &none,
            &none
        ));
        // Plurals both ways, case, accents and punctuation.
        assert!(matches(
            &posting("Registered Nurses", "", None),
            &v(&["registered nurse"]),
            &none,
            &none
        ));
        assert!(matches(
            &posting("Nurse", "", None),
            &v(&["Nurses"]),
            &none,
            &none
        ));
        assert!(matches(
            &posting("Medical Secretaries", "", None),
            &v(&["Medical Secretary"]),
            &none,
            &none
        ));
        assert!(matches(
            &posting("Children's Nurse", "", None),
            &v(&["Childrens Nurse"]),
            &none,
            &none
        ));
        assert!(matches(
            &posting("Care Co-ordinator", "", None),
            &v(&["Care Coordinator"]),
            &none,
            &none
        ));
        assert!(matches(
            &posting("Care Coordinator", "", None),
            &v(&["Care Co-ordinator"]),
            &none,
            &none
        ));
        assert!(matches(
            &posting("Front End Developer", "", None),
            &v(&["Front-End Developer"]),
            &none,
            &none
        ));
        assert!(matches(
            &posting("Pâtissier", "", None),
            &v(&["Patissier"]),
            &none,
            &none
        ));
        assert!(matches(
            &posting("SALES ASSISTANT - Part Time", "", None),
            &v(&["Sales Assistant"]),
            &none,
            &none
        ));
        assert!(!matches(
            &posting("Sales Associate", "", None),
            &v(&["Sales Assistant"]),
            &none,
            &none
        ));
        // No roles means no title filter.
        assert!(matches(&posting("Anything", "", None), &none, &none, &none));
    }

    #[test]
    fn avoid_words_drop_titles() {
        let none: Vec<String> = vec![];
        let roles = v(&["Engineer"]);
        assert!(!matches(
            &posting("Software Engineer Intern", "", None),
            &roles,
            &none,
            &v(&["Intern"])
        ));
        assert!(matches(
            &posting("Internal Tools Engineer", "", None),
            &roles,
            &none,
            &v(&["Intern"])
        ));
        assert!(!matches(
            &posting("Staff Engineer", "", None),
            &none,
            &none,
            &v(&["staff"])
        ));
    }

    #[test]
    fn locations() {
        let none: Vec<String> = vec![];
        let london = v(&["London"]);
        assert!(matches(
            &posting("x", "London, UK", None),
            &none,
            &london,
            &none
        ));
        assert!(!matches(
            &posting("x", "New London, CT", Some(false)),
            &none,
            &v(&["New York"]),
            &none
        ));
        assert!(!matches(
            &posting("x", "Berlin", None),
            &none,
            &london,
            &none
        ));
        // Missing location data passes.
        assert!(matches(&posting("x", "", None), &none, &london, &none));
        // Remote.
        let remote = v(&["Remote"]);
        assert!(matches(
            &posting("x", "Europe", Some(true)),
            &none,
            &remote,
            &none
        ));
        assert!(matches(
            &posting("x", "Remote - US", None),
            &none,
            &remote,
            &none
        ));
        assert!(!matches(
            &posting("x", "Paris", Some(false)),
            &none,
            &remote,
            &none
        ));
        assert!(matches(
            &posting("x", "Europe", Some(true)),
            &none,
            &v(&["Remote Europe"]),
            &none
        ));
        assert!(!matches(
            &posting("x", "United States", Some(true)),
            &none,
            &v(&["Remote Europe"]),
            &none
        ));
        assert!(matches(
            &posting("x", "Paris", Some(false)),
            &none,
            &v(&["Remote", "Paris"]),
            &none
        ));
    }

    #[test]
    fn dedupe_keys() {
        assert_eq!(
            dedupe_key(
                "https://boards.greenhouse.io/anthropic/jobs/5456619008?gh_src=abc&utm_source=x"
            ),
            dedupe_key("https://job-boards.greenhouse.io/anthropic/jobs/5456619008")
        );
        assert_eq!(
            dedupe_key("https://job-boards.eu.greenhouse.io/acme/jobs/123/"),
            "greenhouse:123"
        );
        assert_eq!(
            dedupe_key("https://www.acme.com/careers/job?gh_jid=123&utm_medium=li"),
            "greenhouse:123"
        );
        assert_eq!(
            dedupe_key(
                "https://jobs.lever.co/spotify/A7434F24-4a92-4771-9a5e-82d3f73da02f/apply?lever-source=LinkedIn"
            ),
            "lever:a7434f24-4a92-4771-9a5e-82d3f73da02f"
        );
        assert_eq!(
            dedupe_key(
                "https://jobs.ashbyhq.com/linear/d3bc1ced-3ce4-4086-a050-555055dbb1ff/application?utm_source=x"
            ),
            "ashby:d3bc1ced-3ce4-4086-a050-555055dbb1ff"
        );
        assert_eq!(
            dedupe_key("https://apply.workable.com/j/81B46579FE"),
            "workable:81b46579fe"
        );
        assert_eq!(
            dedupe_key("https://apply.workable.com/huggingface/j/81B46579FE/apply"),
            "workable:81b46579fe"
        );
        assert_eq!(
            dedupe_key(
                "https://jobs.smartrecruiters.com/BoschGroup/744000165685478-calibration-engineer?oga=true"
            ),
            "smartrecruiters:boschgroup/744000165685478"
        );
        assert_eq!(
            dedupe_key("https://bunq.recruitee.com/o/product-owner/c/new"),
            "recruitee:bunq/product-owner"
        );
        assert_eq!(
            dedupe_key("https://WWW.Example.com/Careers/Job-42/?utm_campaign=a&ref=b&id=7#apply"),
            "https://example.com/careers/job-42?id=7"
        );
        assert_eq!(dedupe_key("not a url"), "not a url");
    }

    #[test]
    fn short_and_stop_word_locations() {
        let none: Vec<String> = vec![];
        assert!(!matches(
            &posting("x", "Berlin", None),
            &none,
            &v(&["OR"]),
            &none
        ));
        assert!(!matches(
            &posting("x", "Berlin", None),
            &none,
            &v(&["IN"]),
            &none
        ));
        assert!(!matches(
            &posting("x", "Berlin", None),
            &none,
            &v(&["AT"]),
            &none
        ));
        assert!(matches(
            &posting("x", "Portland, OR", None),
            &none,
            &v(&["OR"]),
            &none
        ));
        assert!(!matches(
            &posting("x", "Las Vegas, NV", None),
            &none,
            &v(&["LA"]),
            &none
        ));
        assert!(matches(
            &posting("x", "LA, CA", None),
            &none,
            &v(&["LA"]),
            &none
        ));
    }

    #[test]
    fn remote_flag_beats_location_text() {
        let none: Vec<String> = vec![];
        assert!(!matches(
            &posting("x", "London (No Remote)", Some(false)),
            &none,
            &v(&["Remote"]),
            &none
        ));
        assert!(!matches(
            &posting("x", "London (No Remote)", None),
            &none,
            &v(&["Remote"]),
            &none
        ));
        assert!(!matches(
            &posting("x", "Leeds, non-remote", None),
            &none,
            &v(&["Remote"]),
            &none
        ));
        assert_eq!(crate::remote_from_location("London (No Remote)"), None);
        assert_eq!(crate::remote_from_location("Remote - UK"), Some(true));
    }

    #[test]
    fn accents_in_places() {
        let none: Vec<String> = vec![];
        assert!(matches(
            &posting("x", "Zürich, Switzerland", None),
            &none,
            &v(&["Zurich"]),
            &none
        ));
        assert!(matches(
            &posting("x", "Zurich", None),
            &none,
            &v(&["Zürich"]),
            &none
        ));
        assert!(matches(
            &posting("x", "São Paulo", None),
            &none,
            &v(&["Sao Paulo"]),
            &none
        ));
    }

    #[test]
    fn dedupe_key_edges() {
        assert_eq!(
            dedupe_key("https://boards.greenhouse.io/anthropic/JOBS/123"),
            "greenhouse:123"
        );
        assert_eq!(
            dedupe_key("https://acme.com/job?a=1&b=2"),
            dedupe_key("https://acme.com/job?b=2&a=1")
        );
        assert_eq!(
            dedupe_key("http://acme.com/job/1"),
            dedupe_key("https://acme.com/job/1")
        );
        assert!(
            crate::job_ref("https://boards.greenhouse.io/embed/job_app?for=a/b&token=123")
                .is_none()
        );
        assert!(
            crate::job_ref("https://boards.greenhouse.io/embed/job_app?for=acme_co-1&token=123")
                .is_some()
        );
    }
}

#[cfg(test)]
mod place_tests {
    use super::*;

    fn posting(location: &str, remote: Option<bool>) -> Posting {
        Posting {
            ats: "x".into(),
            board: "x".into(),
            id: "1".into(),
            url: String::new(),
            apply_url: String::new(),
            company: "Acme".into(),
            title: "Data Analyst".into(),
            location: location.into(),
            remote,
            description: String::new(),
            posted: None,
        }
    }

    #[test]
    fn filler_words_in_a_place_are_not_required() {
        let roles = vec!["Data Analyst".to_string()];
        assert!(matches(
            &posting("Remote, Europe", Some(true)),
            &roles,
            &["Remote in Europe".into()],
            &[]
        ));
        assert!(matches(
            &posting("City of London", None),
            &roles,
            &["London".into()],
            &[]
        ));
        assert!(!matches(
            &posting("London", None),
            &roles,
            &["City of London".into()],
            &[]
        ));
    }

    #[test]
    fn a_one_word_place_that_is_a_filler_word_still_filters() {
        let roles = vec!["Data Analyst".to_string()];
        assert!(matches(
            &posting("Portland, OR", None),
            &roles,
            &["OR".into()],
            &[]
        ));
        assert!(!matches(
            &posting("Berlin, Germany", None),
            &roles,
            &["OR".into()],
            &[]
        ));
    }
}

//! Deterministic checks a generated CV or letter must pass before it shows as ready.
//!
//! `check_claims` traces every claim to what the person gave us: their base CV (`cv.md`) and
//! their saved answers (`answers.json`). `check_voice` is a short lint for AI-sounding text.
//! Each finding is written for the model that wrote the document, so it says what to change.
//!
//! Both checks only report what they can decide. A claim they cannot judge passes, because a
//! second reading by a model runs after them and a check that blocks true documents makes the
//! app unusable. An invented number, name, tool, employer or date never passes.

use jsa_doc::{Claim, ClaimKind};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

pub struct AnswerSource {
    pub id: String,
    pub question: String,
    pub answer: String,
}

pub struct Sources {
    /// Base CV lines, index 0 = line 1, without the "[n] " prefix.
    pub cv_lines: Vec<String>,
    pub answers: Vec<AnswerSource>,
    pub job_company: String,
    pub job_title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    /// Where the claim sits in the document JSON.
    pub path: String,
    /// The claim text as written.
    pub text: String,
    /// What is wrong and what to do about it.
    pub problem: String,
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid regex")
}

impl Sources {
    /// Reads `cv.md` (lines look like `[12] text`) and `answers.json` from the app's data folder.
    /// A missing `answers.json` means no answers yet.
    pub fn load(data_dir: &Path, job_company: &str, job_title: &str) -> std::io::Result<Self> {
        static CV_LINE: LazyLock<Regex> = LazyLock::new(|| re(r"^\[(\d+)\] ?(.*)$"));
        let cv = std::fs::read_to_string(data_dir.join("cv.md"))?;
        let mut cv_lines: Vec<String> = Vec::new();
        for line in cv.lines() {
            let Some(c) = CV_LINE.captures(line.trim_end()) else { continue };
            let n: usize = c[1].parse().unwrap_or(0);
            if n == 0 {
                continue;
            }
            if cv_lines.len() < n {
                cv_lines.resize(n, String::new());
            }
            cv_lines[n - 1] = c[2].to_string();
        }

        #[derive(serde::Deserialize)]
        struct RawAnswer {
            id: serde_json::Value,
            #[serde(default)]
            question: String,
            #[serde(default)]
            answer: String,
        }
        let answers = match std::fs::read_to_string(data_dir.join("answers.json")) {
            Ok(text) => serde_json::from_str::<Vec<RawAnswer>>(&text)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("answers.json: {e}")))?
                .into_iter()
                .map(|a| AnswerSource {
                    id: match a.id {
                        serde_json::Value::String(s) => s,
                        other => other.to_string(),
                    },
                    question: a.question,
                    answer: a.answer,
                })
                .collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        Ok(Sources { cv_lines, answers, job_company: job_company.into(), job_title: job_title.into() })
    }

    /// The text a source id stands for, or why it does not resolve.
    fn resolve(&self, id: &str) -> Result<String, String> {
        static NEGATIVE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^\s*(no|not|never|none|nope|n/a)\b"));
        if let Some(n) = id.strip_prefix("cv:") {
            let n: usize = n.trim().parse().map_err(|_| format!("source \"{id}\" is not a CV line number"))?;
            return match self.cv_lines.get(n.wrapping_sub(1)) {
                Some(line) if !line.trim().is_empty() => Ok(line.clone()),
                Some(_) => Err(format!("source \"{id}\" is an empty line of the CV")),
                None => Err(format!("source \"{id}\" does not exist: the CV has {} lines", self.cv_lines.len())),
            };
        }
        if let Some(key) = id.strip_prefix("answer:") {
            let a = self.answers.iter().find(|a| a.id == key).ok_or(format!("source \"{id}\" does not exist: there is no saved answer with id \"{key}\""))?;
            // A short "yes" or "2 years" only makes sense with its question. A "no" never
            // vouches for what the question named.
            return Ok(if NEGATIVE.is_match(&a.answer) { a.answer.clone() } else { format!("{}\n{}", a.answer, a.question) });
        }
        Err(format!("source \"{id}\" is not a valid source id: use \"cv:<line>\" or \"answer:<id>\""))
    }

    /// Every source with its id, for telling the model which line holds a fact it cited wrongly.
    fn all(&self) -> Vec<(String, String)> {
        let cv = self.cv_lines.iter().enumerate().filter(|(_, l)| !l.trim().is_empty()).map(|(i, l)| (format!("cv:{}", i + 1), l.clone()));
        let answers = self.answers.iter().map(|a| (format!("answer:{}", a.id), a.answer.clone()));
        cv.chain(answers).collect()
    }
}

// ---------------------------------------------------------------------------------------------
// Evidence: the numbers, words and months a set of source texts contains.

#[derive(Default)]
struct Evidence {
    words: HashSet<String>,
    numbers: HashSet<String>,
    months: HashSet<u32>,
}

impl Evidence {
    fn of<'a>(texts: impl IntoIterator<Item = &'a str>) -> Self {
        let mut ev = Evidence::default();
        for text in texts {
            ev.add(text);
        }
        ev
    }

    fn add(&mut self, text: &str) {
        let text = &straighten(text);
        for (key, _) in numbers_in(text, true) {
            if let Some(plain) = key.strip_suffix('%') {
                self.numbers.insert(plain.to_string());
            }
            self.numbers.insert(key);
        }
        for m in TOKEN.find_iter(text) {
            let tok = clean_token(m.as_str());
            let lower = tok.to_lowercase();
            if let Some(month) = month_number(tok) {
                self.months.insert(month);
            }
            for part in lower.split(['-', '/', '.', '@', '\'']) {
                if !part.is_empty() {
                    self.words.insert(part.to_string());
                }
            }
            self.words.insert(lower);
        }
        for c in NUMERIC_MONTH.captures_iter(text) {
            let m = c.get(1).or(c.get(2)).map_or("0", |m| m.as_str());
            self.months.insert(m.parse().unwrap_or(0));
        }
    }
}

static TOKEN: LazyLock<Regex> = LazyLock::new(|| re(r"[\p{L}\p{N}][\p{L}\p{N}+#@._/'-]*"));
static NUMERIC_MONTH: LazyLock<Regex> = LazyLock::new(|| re(r"\b(0?[1-9]|1[0-2])[/.](?:19|20)\d\d\b|\b(?:19|20)\d\d-(0[1-9]|1[0-2])\b"));

/// Curly quotes to straight ones, so "Greenfield’s" and "Greenfield's" read the same.
fn straighten(text: &str) -> String {
    text.replace(['\u{2018}', '\u{2019}'], "'").replace(['\u{201C}', '\u{201D}'], "\"")
}

/// Drop trailing punctuation and a possessive.
fn clean_token(tok: &str) -> &str {
    let tok = tok.trim_end_matches(['.', ',', '\'', '-', '_', '/', '@']);
    tok.strip_suffix("'s").unwrap_or(tok)
}

const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

/// A capitalised month name or abbreviation ("Jan", "Sept", "January"), as 1-12.
fn month_number(tok: &str) -> Option<u32> {
    if !tok.starts_with(|c: char| c.is_uppercase()) {
        return None;
    }
    let lower = tok.trim_end_matches('.').to_lowercase();
    if lower == "sept" {
        return Some(9);
    }
    MONTHS.iter().position(|m| lower == *m || (lower.len() == 3 && m.starts_with(&lower))).map(|i| i as u32 + 1)
}

const SMALL_NUMBERS: [&str; 20] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
const TENS: [&str; 8] = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];

/// Numbers in a text as normalised keys ("1000", "2.5", "30%"), each with the text it came from.
/// `1,000` and `1000` give the same key, as do `30%`, `30 percent` and `thirty percent`, and
/// `5k` and `5,000`. Spelled-out "one" is left out of claims: "one of", "no one".
fn numbers_in(text: &str, is_source: bool) -> Vec<(String, String)> {
    static DIGITS: LazyLock<Regex> = LazyLock::new(|| {
        re(r"(?i)\b(\d{1,3}(?:,\d{3})+|\d+)(?:\.(\d+))?(?:(k|m|bn)\b|\s(thousand|million|billion)\b)?(\s?%|\s(?:percent|per cent)\b)?")
    });
    static WORDS: LazyLock<Regex> = LazyLock::new(|| {
        let small = SMALL_NUMBERS.join("|");
        let tens = TENS.join("|");
        re(&format!(r"(?i)\b(?:({tens})(?:[- ]({small}))?|({small}))\b(\s?%|\s(?:percent|per cent)\b)?"))
    });
    let mut out = Vec::new();
    for c in DIGITS.captures_iter(text) {
        let int = c[1].replace(',', "");
        let frac = c.get(2).map_or("", |m| m.as_str()).trim_end_matches('0');
        let mult = c.get(3).or(c.get(4)).map(|m| m.as_str().to_lowercase());
        let mut key = match mult.as_deref() {
            None => {
                let int = int.trim_start_matches('0');
                let int = if int.is_empty() { "0" } else { int };
                if frac.is_empty() { int.to_string() } else { format!("{int}.{frac}") }
            }
            Some(m) => {
                let factor = match m {
                    "k" | "thousand" => 1e3,
                    "m" | "million" => 1e6,
                    _ => 1e9,
                };
                let v: f64 = format!("{int}.{frac}0").parse::<f64>().unwrap_or(0.0) * factor;
                format!("{}", (v * 1000.0).round() / 1000.0)
            }
        };
        if c.get(5).is_some() {
            key.push('%');
        }
        out.push((key, c[0].trim().to_string()));
    }
    for c in WORDS.captures_iter(text) {
        let idx = |list: &[&str], s: &str| list.iter().position(|w| w.eq_ignore_ascii_case(s)).unwrap_or(0);
        let value = match (c.get(1), c.get(2), c.get(3)) {
            (Some(t), unit, _) => (idx(&TENS, t.as_str()) + 2) * 10 + unit.map_or(0, |u| idx(&SMALL_NUMBERS, u.as_str())),
            (None, _, Some(s)) => {
                if !is_source && s.as_str().eq_ignore_ascii_case("one") {
                    continue;
                }
                idx(&SMALL_NUMBERS, s.as_str())
            }
            _ => continue,
        };
        let key = if c.get(4).is_some() { format!("{value}%") } else { value.to_string() };
        out.push((key, c[0].trim().to_string()));
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Names: proper nouns, acronyms, tools and products.

/// True when a token names something: an acronym (SQL), a capitalised word away from the start
/// of a sentence (Greenfield), a mixed-case or symbol name (iOS, C++, Node.js), or an email.
fn is_name(tok: &str, sentence_start: bool) -> bool {
    if tok == "I" || tok == "A" || tok.starts_with("I'") {
        return false;
    }
    let has_letter = tok.chars().any(char::is_alphabetic);
    let has_digit = tok.chars().any(|c| c.is_ascii_digit());
    if !has_letter {
        return false;
    }
    if has_digit || tok.contains(['+', '#', '@']) || tok.trim_matches('.').contains('.') {
        return true;
    }
    if tok.chars().skip(1).any(char::is_uppercase) {
        return true;
    }
    tok.starts_with(char::is_uppercase) && !sentence_start
}

/// True when the token at `start` opens a sentence, where any word is capitalised.
fn at_sentence_start(text: &str, start: usize) -> bool {
    let before = text[..start].trim_end_matches(|c: char| c.is_whitespace() || "\"'(*•-\u{2013}\u{2014}".contains(c));
    before.is_empty() || before.ends_with(['.', '!', '?'])
}

/// Words a greeting, closing or signature may use besides the job and the person's name.
const FRAME_WORDS: &[&str] = &[
    "dear", "hiring", "manager", "managers", "team", "recruiting", "recruitment", "recruiter", "talent", "acquisition", "committee",
    "panel", "sir", "sirs", "madam", "to", "whom", "it", "may", "concern", "hello", "hi", "sincerely", "regards", "kind", "best",
    "warm", "warmest", "yours", "faithfully", "truly", "respectfully", "thank", "thanks", "you", "with", "many", "mr", "mrs", "ms",
    "miss", "mx", "dr", "the", "at", "of", "and", "for", "hr", "human", "resources", "department", "people", "colleagues",
];

// ---------------------------------------------------------------------------------------------
// Scope verbs.
//
// Ported from career-ops (MIT, https://github.com/santifer/career-ops), `verify-cv-facts.mjs`
// `SCOPE_VERB_TIERS`, `openingScopeVerb`, `opensWithJobTitle` and `scopeInflationClaims`.
// Added for this app: ran, taught and assisted, managed, headed, directed, oversaw, spearheaded.
// Tier 1: took part. Tier 2: did the work. Tier 3: owned the mandate.

const SCOPE_TIERS: &[(&str, u8)] = &[
    ("contribute", 1), ("contributed", 1), ("contributes", 1), ("contributing", 1),
    ("help", 1), ("helped", 1), ("helps", 1), ("helping", 1),
    ("support", 1), ("supported", 1), ("supports", 1), ("supporting", 1),
    ("assist", 1), ("assisted", 1), ("assists", 1), ("assisting", 1),
    ("build", 2), ("built", 2), ("builds", 2), ("building", 2),
    ("implement", 2), ("implemented", 2), ("implements", 2), ("implementing", 2),
    ("design", 2), ("designed", 2), ("designs", 2), ("designing", 2),
    ("run", 2), ("ran", 2), ("runs", 2), ("running", 2),
    ("teach", 2), ("taught", 2), ("teaches", 2), ("teaching", 2),
    ("lead", 3), ("led", 3), ("leads", 3), ("leading", 3),
    ("own", 3), ("owned", 3), ("owns", 3), ("owning", 3),
    ("architect", 3), ("architected", 3), ("architects", 3), ("architecting", 3),
    ("drive", 3), ("drove", 3), ("drives", 3), ("driving", 3),
    ("manage", 3), ("managed", 3), ("manages", 3), ("managing", 3),
    ("head", 3), ("headed", 3), ("heads", 3), ("heading", 3),
    ("direct", 3), ("directed", 3), ("directs", 3), ("directing", 3),
    ("oversee", 3), ("oversaw", 3), ("oversees", 3), ("overseeing", 3),
    ("spearhead", 3), ("spearheaded", 3), ("spearheads", 3), ("spearheading", 3),
];

fn tier(word: &str) -> Option<u8> {
    let word = word.to_lowercase();
    SCOPE_TIERS.iter().find(|(w, _)| *w == word).map(|(_, t)| *t)
}

const TIER_WORDS: [&str; 3] = ["helped, supported, contributed", "built, ran, taught, designed", "led, owned, managed"];

/// One work item and the verb that governs it.
fn scope_clauses(text: &str) -> Vec<&str> {
    static SPLIT: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\s*[,;:]\s*|\s+(?:and|then|plus|while|before|after)\s+"));
    SPLIT.split(text).map(str::trim).filter(|c| !c.is_empty()).collect()
}

fn first_word(text: &str) -> &str {
    let text = text.trim_start_matches(|c: char| !c.is_alphanumeric());
    let end = text.find(|c: char| !c.is_alphabetic()).unwrap_or(text.len());
    &text[..end]
}

/// "Lead teacher for ...", "Architect on ...": a job title, not a verb.
fn opens_with_job_title(text: &str) -> bool {
    const PREPOSITIONS: &[&str] = &["for", "on", "of", "at", "in", "with"];
    const DETERMINERS: &[&str] = &["the", "a", "an", "our", "my", "their", "its", "this", "that", "these", "those", "all", "every", "each", "both"];
    const ROLES: &[&str] = &["engineer", "developer", "designer", "architect", "manager", "scientist", "analyst", "consultant", "teacher", "researcher", "administrator", "specialist", "tutor", "instructor", "volunteer", "writer"];
    let words: Vec<String> = TOKEN.find_iter(text).map(|m| m.as_str().to_lowercase()).collect();
    if words.len() < 2 || !matches!(words[0].as_str(), "lead" | "architect" | "head") {
        return false;
    }
    if PREPOSITIONS.contains(&words[1].as_str()) {
        return true;
    }
    for w in words.iter().skip(1).take(3) {
        if DETERMINERS.contains(&w.as_str()) || w.starts_with(|c: char| c.is_ascii_digit()) {
            return false;
        }
        if ROLES.contains(&w.as_str()) {
            return true;
        }
    }
    false
}

/// The opening verb of a bullet clause, with its tier.
fn opening_verb(clause: &str) -> Option<(String, u8)> {
    static LED_TO: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^(?:lead|leads|leading|led)\s+to\b"));
    let clause = clause.trim_start_matches(|c: char| !c.is_alphanumeric());
    let verb = first_word(clause);
    let t = tier(verb)?;
    if LED_TO.is_match(clause) || opens_with_job_title(clause) {
        return None;
    }
    Some((verb.to_string(), t))
}

/// The verb a letter sentence applies to the person: "I led", "I have also taught".
fn sentence_verb(clause: &str) -> Option<(String, u8)> {
    static I_VERB: LazyLock<Regex> = LazyLock::new(|| re(r"\bI\s+(?:(?:have|had|also|then|later|personally|\w+ly)\s+)*([A-Za-z]+)"));
    let c = I_VERB.captures(clause)?;
    let verb = c.get(1)?.as_str();
    if verb.eq_ignore_ascii_case("led") && clause[c.get(1)?.end()..].trim_start().starts_with("to ") {
        return None;
    }
    tier(verb).map(|t| (verb.to_string(), t))
}

/// The tier a source clause gives its work item. `None` when its verb is not ranked, which
/// counts as support: only positive evidence that the source is weaker blocks a claim.
fn source_tier(clause: &str) -> Option<u8> {
    static SUBJECT: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^(?:yes\s+)?(?:i|we)\s+(?:(?:have|had|also|\w+ly)\s+)*"));
    static PHRASES: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^(?:worked\s+on|part\s+of\s+the\s+team)\b"));
    let clause = clause.trim_start_matches(|c: char| !c.is_alphanumeric());
    let clause = SUBJECT.replace(clause, "");
    if PHRASES.is_match(&clause) {
        return Some(1);
    }
    opening_verb(&clause).map(|(_, t)| t)
}

const STOPWORDS: &[&str] = &[
    "the", "and", "for", "with", "from", "into", "onto", "that", "this", "their", "them", "they", "our", "his", "her", "its", "was",
    "were", "are", "has", "have", "had", "who", "which", "used", "use", "using", "about", "over", "under", "per", "all", "each",
    "every", "also", "more", "most", "than", "then", "out", "new", "one", "who", "whom", "school",
];

/// Lowercase content words of a clause, without scope verbs, so a verb never links two items.
fn content_tokens(text: &str) -> HashSet<String> {
    TOKEN
        .find_iter(&straighten(text))
        .map(|m| clean_token(m.as_str()).to_lowercase())
        .filter(|w| (w.len() >= 3 || w.chars().all(|c| c.is_ascii_digit())) && !STOPWORDS.contains(&w.as_str()) && tier(w).is_none())
        .collect()
}

/// A line naming a role, school or period ("Mathematics Teacher, Greenfield College (2018 - 2024)")
/// says nothing about scope, so it neither accuses nor vouches.
fn is_heading_line(text: &str) -> bool {
    static YEAR: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:19|20)\d\d\b"));
    YEAR.is_match(text) || !text.chars().any(char::is_lowercase)
}

/// A finding when the claim's verb climbs above every cited source clause about the same work.
fn scope_problem(claim: &Claim, cited: &[(String, String)]) -> Option<String> {
    for clause in scope_clauses(&claim.text) {
        let found = if claim.kind == ClaimKind::Sentence { sentence_verb(clause) } else { opening_verb(clause) };
        let Some((verb, claimed)) = found else { continue };
        if claimed < 2 {
            continue;
        }
        let tokens = content_tokens(clause);
        if tokens.is_empty() {
            continue;
        }
        let mut weaker: Option<(u8, &str, &str)> = None;
        let mut vouched = false;
        for (id, text) in cited.iter().filter(|(_, t)| !is_heading_line(t)) {
            for source_clause in scope_clauses(text) {
                let shared = content_tokens(source_clause).intersection(&tokens).count();
                if shared == 0 {
                    continue;
                }
                match source_tier(source_clause) {
                    Some(t) if t < claimed => {
                        if shared >= tokens.len().min(2) && weaker.is_none_or(|(w, _, _)| t > w) {
                            weaker = Some((t, id, text));
                        }
                    }
                    _ => vouched = true,
                }
            }
        }
        if vouched {
            continue;
        }
        if let Some((t, id, text)) = weaker {
            let source_verb = scope_clauses(text).into_iter().find_map(|c| {
                let c = c.trim_start_matches(|ch: char| !ch.is_alphanumeric());
                let w = first_word(c);
                (tier(w).is_some() || w.eq_ignore_ascii_case("worked")).then(|| w.to_lowercase())
            });
            let source_verb = source_verb.map_or(String::new(), |v| format!(" (\"{v}\")"));
            return Some(format!(
                "The verb \"{verb}\" claims more ownership than the cited source {id} gives{source_verb}: \"{text}\". \
                 Use a verb no stronger than the source's, such as {}, or keep the source's own verb. \
                 Use \"{verb}\" only if a saved answer from the person says so, and cite it.",
                TIER_WORDS[(t as usize).saturating_sub(1).min(2)]
            ));
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// check_claims

/// Empty result = the document passes.
pub fn check_claims(claims: &[Claim], sources: &Sources) -> Vec<Finding> {
    let all = sources.all();
    let all_ev: Vec<(&str, Evidence)> = all.iter().map(|(id, t)| (id.as_str(), Evidence::of([t.as_str()]))).collect();
    let job = format!("{}\n{}", sources.job_company, sources.job_title);
    let mut out = Vec::new();

    for claim in claims {
        let mut problems: Vec<String> = Vec::new();
        if claim.text.trim().is_empty() {
            continue;
        }

        let (cited, ev) = if claim.kind == ClaimKind::Frame {
            // A frame names only the person, the company and the job.
            let name_line = sources.cv_lines.iter().find(|l| !l.trim().is_empty()).cloned().unwrap_or_default();
            let contact = sources.cv_lines.iter().take(3).cloned().collect::<Vec<_>>().join("\n");
            let mut ev = Evidence::of([job.as_str(), name_line.as_str()]);
            ev.numbers.extend(Evidence::of([contact.as_str()]).numbers);
            ev.words.extend(FRAME_WORDS.iter().map(|w| w.to_string()));
            (Vec::new(), ev)
        } else {
            if claim.sources.is_empty() {
                out.push(Finding {
                    path: claim.path.clone(),
                    text: claim.text.clone(),
                    problem: "This claim cites no source. Add the CV line (\"cv:<line>\") or saved answer (\"answer:<id>\") it comes from, or remove the claim.".into(),
                });
                continue;
            }
            let mut cited = Vec::new();
            for id in &claim.sources {
                match sources.resolve(id) {
                    Ok(text) => cited.push((id.clone(), text)),
                    Err(problem) => problems.push(format!("{problem}. Cite only sources that exist, or remove the claim.")),
                }
            }
            if cited.is_empty() {
                push_all(&mut out, claim, problems);
                continue;
            }
            let mut ev = Evidence::of(cited.iter().map(|(_, t)| t.as_str()));
            if claim.kind == ClaimKind::Sentence {
                ev.add(&job);
            }
            (cited, ev)
        };
        let cited_ids = if cited.is_empty() {
            "the job's company and title, and the person's name".to_string()
        } else {
            cited.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>().join(", ")
        };
        let elsewhere = |hit: &dyn Fn(&Evidence) -> bool| -> String {
            if claim.kind == ClaimKind::Frame {
                return String::new();
            }
            match all_ev.iter().find(|(_, e)| hit(e)) {
                Some((id, _)) => format!(" It appears in {id}: if the claim is about that, cite {id} too."),
                _ => " Nothing the person gave states it. Remove it, or ask the person and cite their answer.".into(),
            }
        };

        // Numbers.
        let text = straighten(&claim.text);
        for (key, shown) in numbers_in(&text, false) {
            if ev.numbers.contains(&key) {
                continue;
            }
            let hint = elsewhere(&|e: &Evidence| e.numbers.contains(&key));
            problems.push(format!("The number \"{shown}\" is not in the cited sources ({cited_ids}).{hint}"));
        }

        // Names, tools, places, months.
        for m in TOKEN.find_iter(&text) {
            if text[m.end()..].starts_with(':') {
                continue; // a label such as "Skills:"
            }
            let tok = clean_token(m.as_str());
            let start = claim.kind != ClaimKind::Fact && claim.kind != ClaimKind::Frame && at_sentence_start(&text, m.start());
            if let Some(month) = month_number(tok) {
                if !start && !ev.months.contains(&month) && !(tok == "May" && claim.kind == ClaimKind::Frame) {
                    let hint = elsewhere(&|e: &Evidence| e.months.contains(&month));
                    problems.push(format!("The month \"{tok}\" is not in the cited sources ({cited_ids}).{hint}"));
                }
                continue;
            }
            if !is_name(tok, start) {
                continue;
            }
            let lower = tok.to_lowercase();
            let missing: Vec<&str> = if ev.words.contains(&lower) {
                Vec::new()
            } else if tok.contains(['-', '/']) {
                tok.split(['-', '/']).filter(|p| is_name(p, start) && !ev.words.contains(&p.to_lowercase())).collect()
            } else {
                vec![tok]
            };
            for word in missing {
                let lw = word.to_lowercase();
                let hint = elsewhere(&|e: &Evidence| e.words.contains(&lw));
                let what = if claim.kind == ClaimKind::Frame {
                    format!("\"{word}\" is not the job's company or title or the person's name. A greeting, closing or signature may name only those.")
                } else {
                    format!("\"{word}\" is not in the cited sources ({cited_ids}).")
                };
                problems.push(format!("{what}{hint}"));
            }
        }

        // Scope of the verb.
        if matches!(claim.kind, ClaimKind::Bullet | ClaimKind::Sentence) {
            problems.extend(scope_problem(claim, &cited));
        }

        push_all(&mut out, claim, problems);
    }
    out
}

fn push_all(out: &mut Vec<Finding>, claim: &Claim, problems: Vec<String>) {
    let mut seen = HashSet::new();
    for problem in problems {
        if seen.insert(problem.clone()) {
            out.push(Finding { path: claim.path.clone(), text: claim.text.clone(), problem });
        }
    }
}

// ---------------------------------------------------------------------------------------------
// check_voice
//
// Lists merged from the owner's unslop skill, career-ops `cv-voice.mjs` and `modes/_writing.md`
// (MIT), and the CV and cover-letter additions in the career-ops research notes. Generic rules
// that are wrong for CVs are left out: bullets stay fragments, keep "Skills:" labels and date
// dashes, and parallel bullet structure is fine.

/// Stock words and phrases, each with what to write instead.
const STOCK: &[(&str, &str)] = &[
    ("passionate about", "say what the person did or wants to do"),
    ("results-oriented", "give a result from the sources instead"),
    ("results-driven", "give a result from the sources instead"),
    ("proven track record", "give the record itself from the sources"),
    ("track record of", "give the record itself from the sources"),
    ("leverage", "use \"use\""),
    ("leveraged", "use \"used\""),
    ("leverages", "use \"uses\""),
    ("leveraging", "use \"using\""),
    ("spearheaded", "use the verb the cited source uses"),
    ("spearheading", "use the verb the cited source uses"),
    ("facilitated", "use the verb the cited source uses"),
    ("facilitating", "use the verb the cited source uses"),
    ("synergy", "say what happened"),
    ("synergies", "say what happened"),
    ("cutting-edge", "name the tool or method"),
    ("state-of-the-art", "name the tool or method"),
    ("in today's fast-paced world", "delete it"),
    ("fast-paced", "delete it or say what the pace was"),
    ("demonstrated ability to", "give the example that shows it"),
    ("best practices", "name the practice"),
    ("significant impact", "give the impact from the sources"),
    ("measurable impact", "give the measure from the sources"),
    ("orchestrated", "use the verb the cited source uses"),
    ("championed", "use the verb the cited source uses"),
    ("utilize", "use \"use\""),
    ("utilized", "use \"used\""),
    ("utilizing", "use \"using\""),
    ("utilise", "use \"use\""),
    ("utilised", "use \"used\""),
    ("utilising", "use \"using\""),
    ("delve", "use a plain verb"),
    ("delved", "use a plain verb"),
    ("tapestry", "use the concrete word"),
    ("pivotal", "say what it changed"),
    ("robust", "say what makes it reliable"),
    ("seamless", "delete it"),
    ("seamlessly", "delete it"),
    ("innovative", "say what was new"),
    ("additionally", "use \"also\" or start a new sentence"),
    ("crucial", "say why it matters"),
    ("enhance", "say what changed"),
    ("enhanced", "say what changed"),
    ("foster", "use a plain verb"),
    ("fostered", "use a plain verb"),
    ("fostering", "use a plain verb"),
    ("landscape", "use the concrete word"),
    ("showcase", "use \"show\""),
    ("showcased", "use \"showed\""),
    ("showcasing", "use \"showing\""),
    ("testament", "say what it shows"),
    ("underscore", "say it directly"),
    ("underscores", "say it directly"),
    ("vibrant", "delete it"),
    ("team player", "give an example of the teamwork from the sources"),
    ("detail-oriented", "give an example from the sources"),
    ("hard-working", "give an example from the sources"),
    ("hardworking", "give an example from the sources"),
    ("self-starter", "give an example from the sources"),
    ("go-getter", "delete it"),
    ("think outside the box", "say what was done"),
    ("instrumental in", "say what the person did"),
    ("key player", "say what the person did"),
    ("in order to", "use \"to\""),
    ("it is important to note", "delete it"),
    ("serves as", "use \"is\""),
    ("stands as", "use \"is\""),
    ("boasts", "use \"has\""),
    ("world-class", "delete it"),
    ("game-changer", "say what changed"),
    ("game-changing", "say what changed"),
    ("holistic", "use the concrete word"),
    ("thrive", "say what the person did"),
    ("unwavering", "delete it"),
    ("meticulous", "give an example from the sources"),
    ("meticulously", "delete it"),
];

/// Cover-letter openers and closers that could sit in any letter. Letter sentences only.
const LETTER_STOCK: &[&str] = &[
    "i am writing to express",
    "i am writing to apply",
    "i'm writing to apply",
    "i am excited to apply",
    "i am thrilled",
    "i'm thrilled",
    "i am excited to submit",
    "i believe i would be a great fit",
    "i would be a great fit",
    "perfect fit",
    "great fit for",
    "ideal candidate",
    "unique opportunity",
    "thank you for considering my application",
    "thank you for your time and consideration",
    "please find attached",
    "i am confident that my skills",
];

/// Text a chat assistant writes, never a person in a CV or letter.
const CHATBOT: &[&str] = &[
    "i hope this helps",
    "let me know if",
    "as an ai",
    "as a language model",
    "here is your",
    "here's your",
    "here is the revised",
    "here's the revised",
    "great question",
    "i'd be happy to help",
    "i would be happy to help",
    "certainly!",
    "absolutely!",
];

/// A word-boundary, case-insensitive pattern for a phrase; a hyphen also matches a space.
fn phrase_regex(phrase: &str) -> Regex {
    let mut p = String::from(r"(?i)(?:^|[^\p{L}\p{N}])");
    for c in phrase.chars() {
        match c {
            '-' => p.push_str("[- ]?"),
            ' ' => p.push_str(r"\s+"),
            '\'' => p.push_str("['\u{2019}]"),
            c => p.push_str(&regex::escape(&c.to_string())),
        }
    }
    if phrase.ends_with(|c: char| c.is_alphanumeric()) {
        p.push_str(r"(?:$|[^\p{L}\p{N}])");
    }
    re(&p)
}

static STOCK_RE: LazyLock<Vec<(&str, &str, Regex)>> = LazyLock::new(|| STOCK.iter().map(|(p, hint)| (*p, *hint, phrase_regex(p))).collect());
static LETTER_RE: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| LETTER_STOCK.iter().map(|p| (*p, phrase_regex(p))).collect());
static CHATBOT_RE: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| CHATBOT.iter().map(|p| (*p, phrase_regex(p))).collect());

/// Text with date and number ranges written as "2018 to 2024", so the dash checks skip them.
fn without_ranges(text: &str) -> String {
    static RANGE: LazyLock<Regex> = LazyLock::new(|| {
        let months = "jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec";
        re(&format!(r"(?i)(\d[\d,.%]*|\b(?:{months})[a-z]*\.?)\s*(?:-|--|\u{{2013}}|\u{{2014}})\s*(\d|present\b|now\b|current\b|today\b|date\b|(?:{months})[a-z]*\b)"))
    });
    RANGE.replace_all(text, "$1 to $2").into_owned()
}

/// `own_text` is the person's base CV plus their answers: the voice reference.
pub fn check_voice(claims: &[Claim], own_text: &str) -> Vec<Finding> {
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| re(r"[\u{00AD}\u{200B}-\u{200F}\u{2028}\u{2029}\u{202A}-\u{202E}\u{2060}-\u{2064}\u{2066}-\u{2069}\u{FEFF}\u{E0000}-\u{E007F}]"));
    static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
        re(r"\[[^\]\n]*\p{L}[^\]\n]*\]|\{\{?\s*[A-Za-z_][A-Za-z_ ]{0,40}\}?\}|<[A-Z][A-Za-z ]{1,30}>|\b(?:XXX+|TODO|TBD|Lorem ipsum)\b")
    });
    static NOT_JUST: LazyLock<Regex> = LazyLock::new(|| {
        re(r"(?i)\bnot\s+(?:just|only|merely|simply)\b[^.;!?]{1,80}?\bbut\b|\b(?:isn't|is not|wasn't|was not)\s+(?:just|only|merely)\b[^.;!?]{1,80}?[,;]\s*(?:it's|it is|it was)\b")
    });
    static LABEL: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*[A-Z][A-Za-z ]{0,25}:\s"));
    static SPACED_HYPHEN: LazyLock<Regex> = LazyLock::new(|| re(r"\s--?\s"));

    let own = straighten(own_text);
    let own_ranges = without_ranges(&own);
    let mut out = Vec::new();
    let mut push = |claim: &Claim, problem: String| out.push(Finding { path: claim.path.clone(), text: claim.text.clone(), problem });

    for claim in claims {
        let text = straighten(&claim.text);
        let kind = claim.kind;
        let prose = matches!(kind, ClaimKind::Bullet | ClaimKind::Sentence);

        if HIDDEN.is_match(&text) {
            push(claim, "The text contains a hidden or zero-width character. Remove it; applicant systems read it as junk.".into());
        }
        for m in PLACEHOLDER.find_iter(&text) {
            push(claim, format!("\"{}\" is a leftover placeholder. Replace it with the real value from the sources or the job, or remove it.", m.as_str()));
        }
        for (phrase, re) in CHATBOT_RE.iter() {
            if re.is_match(&text) && !re.is_match(&own) {
                push(claim, format!("\"{phrase}\" is chat-assistant wording, not part of a CV or letter. Delete it."));
            }
        }
        if kind == ClaimKind::Frame {
            continue;
        }
        for (phrase, hint, re) in STOCK_RE.iter() {
            if re.is_match(&text) && !re.is_match(&own) {
                push(claim, format!("\"{phrase}\" is stock wording the person does not use. Rewrite without it: {hint}. Keep every fact as it is."));
            }
        }
        if prose {
            let ranged = without_ranges(&text);
            for (dash, name) in [('\u{2014}', "an em dash"), ('\u{2013}', "an en dash")] {
                if ranged.contains(dash) && !own_ranges.contains(dash) {
                    push(claim, format!("The text uses {name} as punctuation. Use a period or a comma instead. Dashes in date ranges are fine."));
                }
            }
            if let Some(m) = NOT_JUST.find(&text).filter(|_| !NOT_JUST.is_match(&own)) {
                push(claim, format!("\"{}\" is the \"not just X but Y\" pattern. State the point directly.", m.as_str().trim()));
            }
        }
        if kind == ClaimKind::Sentence {
            if SPACED_HYPHEN.is_match(&without_ranges(&text)) && !SPACED_HYPHEN.is_match(&own_ranges) {
                push(claim, "The sentence uses a spaced hyphen as a dash. Use a period or a comma instead.".into());
            }
            for (phrase, re) in LETTER_RE.iter() {
                if re.is_match(&text) && !re.is_match(&own) {
                    push(claim, format!("\"{phrase}\" is a stock cover-letter line that could open or close any letter. Replace it with something specific to this job and the person's sources, or delete it."));
                }
            }
            if let Some(m) = LABEL.find(&text) {
                push(claim, format!("A letter sentence should not open with a label (\"{}\"). Write it as a plain sentence.", m.as_str().trim()));
            }
        }
    }

    // The same opening verb on three or more bullets of one entry.
    let own_openings: HashMap<String, usize> = own.lines().fold(HashMap::new(), |mut acc, line| {
        let line = line.trim_start();
        let line = line.strip_prefix('[').and_then(|l| l.split_once("] ")).map_or(line, |(_, rest)| rest);
        *acc.entry(first_word(line).to_lowercase()).or_default() += 1;
        acc
    });
    let mut by_entry: Vec<(&str, Vec<&Claim>)> = Vec::new();
    for claim in claims.iter().filter(|c| c.kind == ClaimKind::Bullet) {
        let Some((entry, _)) = claim.path.rsplit_once(".bullets[") else { continue };
        match by_entry.iter_mut().find(|(e, _)| *e == entry) {
            Some((_, list)) => list.push(claim),
            None => by_entry.push((entry, vec![claim])),
        }
    }
    for (_, bullets) in by_entry {
        let mut counts: Vec<(String, Vec<&Claim>)> = Vec::new();
        for b in &bullets {
            let verb = first_word(&b.text).to_lowercase();
            match counts.iter_mut().find(|(v, _)| *v == verb) {
                Some((_, list)) => list.push(b),
                None if !verb.is_empty() => counts.push((verb, vec![b])),
                None => {}
            }
        }
        for (verb, list) in counts {
            if list.len() < 3 || own_openings.get(&verb).copied().unwrap_or(0) >= 3 {
                continue;
            }
            for b in &list[2..] {
                push(b, format!(
                    "{} bullets of this entry open with \"{}\". Start this one with a different verb that the cited source supports, no stronger than the source's own verb.",
                    list.len(), first_word(&b.text)
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;

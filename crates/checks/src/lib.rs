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
use unicode_normalization::UnicodeNormalization;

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
            let Some(c) = CV_LINE.captures(line.trim_end()) else {
                continue;
            };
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
                .map_err(|e| {
                    std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("answers.json: {e}"),
                    )
                })?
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
        Ok(Sources {
            cv_lines,
            answers,
            job_company: job_company.into(),
            job_title: job_title.into(),
        })
    }

    /// The text a source id stands for, or why it does not resolve.
    fn resolve(&self, id: &str) -> Result<String, String> {
        if let Some(n) = id.strip_prefix("cv:") {
            let n: usize = n
                .trim()
                .parse()
                .map_err(|_| format!("source \"{id}\" is not a CV line number"))?;
            return match self.cv_lines.get(n.wrapping_sub(1)) {
                Some(line) if !line.trim().is_empty() => Ok(line.clone()),
                Some(_) => Err(format!("source \"{id}\" is an empty line of the CV")),
                None => Err(format!(
                    "source \"{id}\" does not exist: the CV has {} lines",
                    self.cv_lines.len()
                )),
            };
        }
        if let Some(key) = id.strip_prefix("answer:") {
            let a = self.answers.iter().find(|a| a.id == key).ok_or(format!(
                "source \"{id}\" does not exist: there is no saved answer with id \"{key}\""
            ))?;
            return Ok(answer_evidence(a));
        }
        Err(format!(
            "source \"{id}\" is not a valid source id: use \"cv:<line>\" or \"answer:<id>\""
        ))
    }

    /// Every source with its id, for telling the model which line holds a fact it cited wrongly.
    fn all(&self) -> Vec<(String, String)> {
        let cv = self
            .cv_lines
            .iter()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
            .map(|(i, l)| (format!("cv:{}", i + 1), l.clone()));
        let answers = self
            .answers
            .iter()
            .map(|a| (format!("answer:{}", a.id), answer_evidence(a)));
        cv.chain(answers).collect()
    }
}

/// What an answer vouches for: its sentences that deny nothing, and the question only when the
/// answer opens with a plain yes. "No, I have never used Tableau." vouches for nothing.
fn answer_evidence(a: &AnswerSource) -> String {
    static SENTENCE_END: LazyLock<Regex> = LazyLock::new(|| re(r"[.!?;]+(?:\s+|$)|\n"));
    static NEGATION: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)\b(?:no|not|never|none|nothing|nobody|neither|nor|without|unfortunately|cannot)\b|n't\b",
        )
    });
    static AFFIRMATIVE: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)^\W*(?:yes|yeah|yep|yup|sure|correct|definitely|absolutely|of course|i (?:have|did|do|am|was|had|can)|we (?:have|did|do|had))\b",
        )
    });
    let answer = normalise(&a.answer);
    let sentences: Vec<&str> = SENTENCE_END
        .split(&answer)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let mut kept: Vec<&str> = sentences
        .iter()
        .copied()
        .filter(|s| !NEGATION.is_match(s))
        .collect();
    if sentences
        .first()
        .is_some_and(|s| AFFIRMATIVE.is_match(s) && !NEGATION.is_match(s))
    {
        kept.push(&a.question);
    }
    kept.join("\n")
}

// ---------------------------------------------------------------------------------------------
// Evidence: the numbers, words and months a set of source texts contains.

#[derive(Default)]
struct Evidence {
    words: HashSet<String>,
    numbers: Vec<NumberUse>,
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
        let text = &normalise(text);
        self.numbers.extend(numbers_in(text, true));
        for m in TOKEN.find_iter(text) {
            let tok = clean_token(m.as_str());
            let lower = tok.to_lowercase();
            if let Some(month) = month_number(tok) {
                self.months.insert(month);
            }
            for part in lower.split(['-', '/', '.', '@', '\'']) {
                if !part.is_empty() {
                    self.words.insert(fold(part));
                    self.words.insert(part.to_string());
                }
            }
            self.words.insert(fold(&lower));
            self.words.insert(lower);
        }
        for c in NUMERIC_MONTH.captures_iter(text) {
            let m = c.get(1).or(c.get(2)).map_or("0", |m| m.as_str());
            self.months.insert(m.parse().unwrap_or(0));
        }
    }

    /// True when the sources contain this word, in any of its spellings or numbers.
    fn has_word(&self, word: &str) -> bool {
        let lower = word.to_lowercase();
        self.words.contains(&lower) || self.words.contains(&fold(&lower))
    }
}

static TOKEN: LazyLock<Regex> = LazyLock::new(|| re(r"[\p{L}\p{N}][\p{L}\p{N}+#@._/'-]*"));
static NUMERIC_MONTH: LazyLock<Regex> = LazyLock::new(|| {
    re(r"\b(0?[1-9]|1[0-2])[/.](?:19|20)\d\d\b|\b(?:19|20)\d\d-(0[1-9]|1[0-2])\b")
});

/// Curly quotes to straight ones, so "Greenfield’s" and "Greenfield's" read the same.
fn straighten(text: &str) -> String {
    text.replace(['\u{2018}', '\u{2019}'], "'")
        .replace(['\u{201C}', '\u{201D}'], "\"")
}

/// Straight quotes, composed Unicode (NFC) and plain spaces, so text typed or pasted in
/// different ways compares the same.
fn normalise(text: &str) -> String {
    straighten(&text.nfc().collect::<String>()).replace(['\u{00A0}', '\u{2007}', '\u{202F}'], " ")
}

/// Drop trailing punctuation and a possessive.
fn clean_token(tok: &str) -> &str {
    let tok = tok.trim_end_matches(['.', ',', '\'', '-', '_', '/', '@']);
    tok.strip_suffix("'s").unwrap_or(tok)
}

/// One form for the spellings of a word: singular, American, without dots ("B.Sc." = "BSc",
/// "Visualisations" = "visualization", "Maths" = "mathematics").
fn fold(word: &str) -> String {
    let mut w: String = word.to_lowercase().chars().filter(|c| *c != '.').collect();
    let n = w.chars().count();
    if n > 4 && w.ends_with("ies") {
        w.truncate(w.len() - 3);
        w.push('y');
    } else if n > 4
        && ["sses", "xes", "ches", "shes"]
            .iter()
            .any(|e| w.ends_with(e))
    {
        w.truncate(w.len() - 2);
    } else if n > 3 && w.ends_with('s') && !["ss", "us", "is"].iter().any(|e| w.ends_with(e)) {
        w.pop();
    }
    const SUFFIXES: &[(&str, &str, usize)] = &[
        ("isation", "ization", 8),
        ("ised", "ized", 6),
        ("ising", "izing", 7),
        ("iser", "izer", 6),
        ("ise", "ize", 5),
        ("ysed", "yzed", 6),
        ("ysing", "yzing", 7),
        ("yse", "yze", 5),
        ("tre", "ter", 5),
        ("our", "or", 6),
        ("ogue", "og", 7),
    ];
    if let Some((from, to, _)) = SUFFIXES
        .iter()
        .find(|(from, _, min)| w.ends_with(from) && n >= *min)
    {
        w.truncate(w.len() - from.len());
        w.push_str(to);
    }
    match w.as_str() {
        "math" => "mathematic".into(),
        "programme" => "program".into(),
        "licence" => "license".into(),
        _ => w,
    }
}

/// `fold` without verb endings, so "tracked", "tracking" and "track" compare equal.
fn stem(word: &str) -> String {
    let mut w = fold(word);
    let n = w.chars().count();
    if n > 5 && w.ends_with("ing") {
        w.truncate(w.len() - 3);
    } else if n > 4 && w.ends_with("ied") {
        w.truncate(w.len() - 3);
        w.push('y');
    } else if n > 4 && w.ends_with("ed") {
        w.truncate(w.len() - 2);
    } else if n > 3 && w.ends_with('e') {
        w.pop();
    }
    let b = w.as_bytes();
    if b.len() > 3 && b[b.len() - 1] == b[b.len() - 2] && !b"aeiou".contains(&b[b.len() - 1]) {
        w.pop();
    }
    w
}

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// A capitalised month name or abbreviation ("Jan", "Sept", "January"), as 1-12.
fn month_number(tok: &str) -> Option<u32> {
    if !tok.starts_with(|c: char| c.is_uppercase()) {
        return None;
    }
    let lower = tok.trim_end_matches('.').to_lowercase();
    if lower == "sept" {
        return Some(9);
    }
    MONTHS
        .iter()
        .position(|m| lower == *m || (lower.len() == 3 && m.starts_with(&lower)))
        .map(|i| i as u32 + 1)
}

const SMALL_NUMBERS: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 8] = [
    "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];
const MULTIPLIERS: [(&str, u64); 4] = [
    ("hundred", 100),
    ("thousand", 1_000),
    ("million", 1_000_000),
    ("billion", 1_000_000_000),
];

/// A number as a claim or source uses it: its value, its unit and what it counts.
#[derive(Clone, Debug)]
struct NumberUse {
    /// Normalised value: "1000", "2.5", "30%", or "hundreds" for "hundreds of".
    key: String,
    /// The text it came from, for messages.
    shown: String,
    /// The text with what it counts ("14 teachers"), for messages.
    said: String,
    currency: Option<char>,
    /// An enlarging word with it: "more than" (+, over, above), "nearly", "up to", "at least".
    qualifier: Option<&'static str>,
    /// Stems of up to two words after it ("14 maths teachers" -> maths, teacher).
    after: Vec<String>,
    /// True when the first word after it reads as a plural noun: "2018 students" counts.
    counts: bool,
    /// Stem of the word before it, skipping "of", "to" and the like ("classes of 30" -> clas).
    before: String,
}

/// Numbers in a text with their units and counted nouns. `1,000`, `1000`, `1k` and `a thousand`
/// give the same key, as do `30%`, `30 percent` and `thirty per cent`. Spelled-out "one" on its
/// own is left out of claims: "one of", "no one".
fn numbers_in(text: &str, is_source: bool) -> Vec<NumberUse> {
    static DIGITS: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)\b(\d{1,3}(?:,\d{3})+|\d+)(?:\.(\d+))?(?:(k|m|bn)\b|\s(thousand|million|billion)\b)?(\s?%|\s(?:percent|per cent)\b)?",
        )
    });
    static WORDS: LazyLock<Regex> = LazyLock::new(|| {
        let mults = MULTIPLIERS.map(|(w, _)| w).join("|");
        let word = format!("(?:{}|{}|{mults})", SMALL_NUMBERS.join("|"), TENS.join("|"));
        re(&format!(
            r"(?i)\b(?:(?:a|an)\s+(?:{mults})\b|{word}\b)(?:[\s\-\u{{2010}}-\u{{2015}}]+{word}\b)*(\s?%|\s(?:percent|per cent)\b)?"
        ))
    });
    static ROUGH: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i)\b(hundreds|thousands|millions|dozens)\s+of\b"));
    static QUALIFIER: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)(?:^|[^\p{L}])(over|more\s+than|above|upwards\s+of|at\s+least|nearly|almost|up\s+to)\s*$",
        )
    });

    // (start, end, key)
    let mut spans: Vec<(usize, usize, String)> = Vec::new();
    for c in DIGITS.captures_iter(text) {
        let int = c[1].replace(',', "");
        let frac = c.get(2).map_or("", |m| m.as_str()).trim_end_matches('0');
        let mult = c.get(3).or(c.get(4)).map(|m| m.as_str().to_lowercase());
        let mut key = match mult.as_deref() {
            None => {
                let int = int.trim_start_matches('0');
                let int = if int.is_empty() { "0" } else { int };
                if frac.is_empty() {
                    int.to_string()
                } else {
                    format!("{int}.{frac}")
                }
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
        let m = c.get(0).unwrap();
        spans.push((m.start(), m.start() + m.as_str().trim_end().len(), key));
    }
    for c in WORDS.captures_iter(text) {
        let m = c.get(0).unwrap();
        if spans.iter().any(|(s, e, _)| m.start() < *e && *s < m.end()) {
            continue;
        }
        let words: Vec<String> = m
            .as_str()
            .split(|ch: char| {
                ch.is_whitespace() || ('\u{2010}'..='\u{2015}').contains(&ch) || ch == '-'
            })
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect();
        let (mut total, mut current) = (0u64, 0u64);
        for w in &words {
            if let Some(i) = SMALL_NUMBERS.iter().position(|x| x == w) {
                current += i as u64;
            } else if let Some(i) = TENS.iter().position(|x| x == w) {
                current += (i as u64 + 2) * 10;
            } else if w == "hundred" {
                current = current.max(1) * 100;
            } else if let Some((_, f)) = MULTIPLIERS.iter().find(|(x, _)| x == w) {
                total += current.max(1) * f;
                current = 0;
            }
        }
        let percent = c.get(1).is_some();
        if !is_source && !percent && words == ["one"] {
            continue;
        }
        let key = if percent {
            format!("{}%", total + current)
        } else {
            (total + current).to_string()
        };
        spans.push((m.start(), m.start() + m.as_str().trim_end().len(), key));
    }
    for c in ROUGH.captures_iter(text) {
        let m = c.get(0).unwrap();
        spans.push((m.start(), m.end(), c[1].to_lowercase()));
    }
    spans.sort_by_key(|s| s.0);

    let currency_before = |start: usize| {
        text[..start]
            .trim_end()
            .chars()
            .last()
            .filter(|c| "$£€₦¥".contains(*c))
    };
    let mut out: Vec<NumberUse> = Vec::new();
    let mut i = 0;
    while i < spans.len() {
        // A range ("30 to 35", "13-17", "£5 to £10") shares what it counts.
        let mut j = i;
        while j + 1 < spans.len() {
            let gap = text[spans[j].1..spans[j + 1].0]
                .trim()
                .trim_end_matches(|c: char| "$£€₦¥".contains(c))
                .trim()
                .to_lowercase();
            if !matches!(
                gap.as_str(),
                "-" | "\u{2010}"
                    | "\u{2011}"
                    | "\u{2012}"
                    | "\u{2013}"
                    | "\u{2014}"
                    | "\u{2212}"
                    | "to"
                    | "or"
                    | "and"
            ) {
                break;
            }
            j += 1;
        }
        let mut end = spans[j].1;
        let plus = text[end..].starts_with('+');
        if plus {
            end += 1;
        }
        let (after, counts, unit, used) = words_after(&text[end..]);
        let before = word_before(text, spans[i].0);
        for (k, (start, stop, key)) in spans[i..=j].iter().enumerate() {
            let last_plus = plus && i + k == j;
            let mut shown_start = *start;
            let currency = currency_before(*start);
            if let Some(c) = currency {
                shown_start = text[..*start].trim_end().len() - c.len_utf8();
            }
            let qual = QUALIFIER.captures(&text[..shown_start]);
            let qualifier = if last_plus {
                Some("more than")
            } else {
                qual.as_ref().map(|q| {
                    match q[1].to_lowercase().split_whitespace().next().unwrap_or("") {
                        "nearly" | "almost" => "nearly",
                        "up" => "up to",
                        "at" => "at least",
                        _ => "more than",
                    }
                })
            };
            if let Some(q) = qual.filter(|_| !last_plus) {
                shown_start = q.get(1).unwrap().start();
            }
            let shown_end = if last_plus { stop + 1 } else { *stop };
            out.push(NumberUse {
                key: key.clone(),
                shown: text[shown_start..shown_end].to_string(),
                said: text[shown_start..end + used]
                    .trim_end_matches(['.', ','])
                    .to_string(),
                currency: currency.or(unit),
                qualifier,
                after: after.clone(),
                counts,
                before: before.clone(),
            });
        }
        i = j + 1;
    }
    out
}

/// Words that end what a number counts: "14 teachers to spot", "1000 families a month".
const NUMBER_STOP: &[&str] = &[
    "a", "an", "the", "to", "of", "for", "in", "on", "at", "by", "with", "from", "and", "or",
    "but", "as", "per", "each", "every", "i", "we", "you", "he", "she", "they", "it", "who",
    "that", "which", "this", "these", "those", "is", "are", "was", "were", "be", "been", "has",
    "have", "had", "than", "into", "across", "during", "since", "until", "while", "when",
];

/// Up to two words after a number, as stems, whether the first is a plural noun, a currency
/// named in words ("500 pounds"), and how many bytes of `rest` those words take.
fn words_after(rest: &str) -> (Vec<String>, bool, Option<char>, usize) {
    let mut words: Vec<String> = Vec::new();
    let mut pos = 0;
    for m in TOKEN.find_iter(rest) {
        if words.len() == 2 || !rest[pos..m.start()].chars().all(char::is_whitespace) {
            break;
        }
        let tok = clean_token(m.as_str());
        let lower = tok.to_lowercase();
        if tok.starts_with(|c: char| c.is_ascii_digit())
            || NUMBER_STOP.contains(&lower.as_str())
            || ((lower.ends_with("ed") || lower.ends_with("ing")) && lower.len() > 4)
        {
            break;
        }
        words.push(lower);
        pos = m.end();
        if tok.len() != m.as_str().len() {
            break; // "students." ends the phrase
        }
    }
    let counts = words
        .first()
        .is_some_and(|w| w.ends_with('s') && !w.ends_with("ss"));
    let unit = match words.first().map(|w| stem(w)).as_deref() {
        Some("dollar" | "usd") => Some('$'),
        Some("pound" | "gbp") => Some('£'),
        Some("euro" | "eur") => Some('€'),
        Some("naira" | "ngn") => Some('₦'),
        _ => None,
    };
    if unit.is_some() {
        return (Vec::new(), false, unit, pos);
    }
    if words.first().is_some_and(|w| {
        w.starts_with("year-old")
            || (w.starts_with("year") && words.get(1).is_some_and(|o| o.starts_with("old")))
    }) {
        return (vec!["age".into()], false, None, pos);
    }
    (words.iter().map(|w| stem(w)).collect(), counts, None, pos)
}

/// The word right before a number, skipping small words: "classes of 30" -> "clas".
fn word_before(text: &str, start: usize) -> String {
    const SKIP: &[&str] = &[
        "of", "to", "by", "in", "for", "with", "at", "from", "the", "a", "an", "about", "around",
        "over", "nearly", "almost", "than", "more", "least", "up", "above",
    ];
    let mut slice = text[..start].trim_end_matches(|c: char| "$£€₦¥".contains(c));
    loop {
        let trimmed = slice.trim_end();
        if trimmed.len() == slice.len() && !slice.is_empty() {
            return String::new(); // glued to something: "+234"
        }
        let Some(m) = TOKEN
            .find_iter(trimmed)
            .last()
            .filter(|m| m.end() == trimmed.len())
        else {
            return String::new();
        };
        let tok = m.as_str();
        if clean_token(tok).len() != tok.len() || tok.starts_with(|c: char| c.is_ascii_digit()) {
            return String::new();
        }
        let lower = tok.to_lowercase();
        if !SKIP.contains(&lower.as_str()) {
            return if matches!(lower.as_str(), "aged" | "age" | "ages") {
                "age".into()
            } else {
                stem(&lower)
            };
        }
        slice = &trimmed[..m.start()];
    }
}

fn is_year(key: &str) -> bool {
    key.parse::<u32>().is_ok_and(|y| (1900..=2099).contains(&y))
}

enum NumberMiss {
    Absent,
    /// The source has the value, counting something else; with how the source says it.
    Unit(String),
    Qualifier,
}

/// Whether the sources state this number, with the same unit, for the same thing.
fn number_check(c: &NumberUse, ev: &[NumberUse]) -> Result<(), NumberMiss> {
    let same: Vec<&NumberUse> = ev.iter().filter(|s| s.key == c.key).collect();
    let Some(first) = same.first() else {
        return Err(NumberMiss::Absent);
    };
    let describes = |s: &NumberUse| {
        if s.currency != c.currency {
            return false;
        }
        if !c.after.is_empty() && (!is_year(&c.key) || c.counts) {
            return c
                .after
                .iter()
                .any(|w| s.after.contains(w) || s.before == *w);
        }
        if c.after.is_empty()
            && c.currency.is_none()
            && !c.key.ends_with('%')
            && !is_year(&c.key)
            && !c.before.is_empty()
        {
            return s.after.contains(&c.before) || s.before == c.before;
        }
        true
    };
    let matching: Vec<&&NumberUse> = same.iter().filter(|s| describes(s)).collect();
    if matching.is_empty() {
        return Err(NumberMiss::Unit(first.said.clone()));
    }
    if c.qualifier.is_some() && !matching.iter().any(|s| s.qualifier == c.qualifier) {
        return Err(NumberMiss::Qualifier);
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Names: proper nouns, acronyms, tools and products.

/// True when a token names something: an acronym (SQL), a capitalised word (Greenfield), a
/// mixed-case or symbol name (iOS, C++, Node.js), or an email.
fn is_name(tok: &str) -> bool {
    if tok == "I" || tok == "A" || tok.starts_with("I'") {
        return false;
    }
    static SHORT_NUMBER: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^\d+(?:\.\d+)?(?:k|m|bn)$"));
    if matches!(
        tok.to_lowercase().trim_end_matches('.'),
        "e.g" | "i.e" | "eg" | "ie" | "etc" | "vs"
    ) || SHORT_NUMBER.is_match(tok)
    {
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
    tok.chars().any(char::is_uppercase)
}

/// True when the token at `start` opens a sentence or follows a colon, where any word is capitalised.
fn at_sentence_start(text: &str, start: usize) -> bool {
    let before = text[..start]
        .trim_end_matches(|c: char| c.is_whitespace() || "\"'(*•-\u{2013}\u{2014}".contains(c));
    before.is_empty() || before.ends_with(['.', '!', '?', ':'])
}

/// Words that open sentences without naming anything.
const FUNCTION_WORDS: &[&str] = &[
    "a",
    "an",
    "the",
    "i",
    "we",
    "my",
    "our",
    "your",
    "their",
    "his",
    "her",
    "its",
    "this",
    "that",
    "these",
    "those",
    "there",
    "here",
    "it",
    "they",
    "you",
    "he",
    "she",
    "me",
    "us",
    "them",
    "and",
    "or",
    "but",
    "so",
    "yet",
    "nor",
    "at",
    "in",
    "on",
    "of",
    "for",
    "to",
    "from",
    "by",
    "with",
    "without",
    "within",
    "into",
    "onto",
    "over",
    "under",
    "after",
    "before",
    "during",
    "since",
    "until",
    "while",
    "when",
    "where",
    "which",
    "who",
    "whom",
    "whose",
    "what",
    "why",
    "how",
    "as",
    "if",
    "then",
    "than",
    "though",
    "although",
    "because",
    "about",
    "across",
    "along",
    "alongside",
    "around",
    "among",
    "between",
    "beyond",
    "through",
    "throughout",
    "toward",
    "towards",
    "upon",
    "via",
    "per",
    "also",
    "again",
    "always",
    "often",
    "sometimes",
    "usually",
    "mostly",
    "mainly",
    "currently",
    "previously",
    "recently",
    "later",
    "now",
    "today",
    "first",
    "second",
    "third",
    "next",
    "finally",
    "still",
    "just",
    "only",
    "even",
    "both",
    "each",
    "every",
    "either",
    "neither",
    "all",
    "any",
    "some",
    "many",
    "most",
    "more",
    "much",
    "several",
    "few",
    "other",
    "another",
    "such",
    "same",
    "is",
    "are",
    "was",
    "were",
    "be",
    "been",
    "being",
    "am",
    "have",
    "has",
    "had",
    "having",
    "do",
    "does",
    "did",
    "will",
    "would",
    "can",
    "could",
    "should",
    "may",
    "might",
    "must",
    "shall",
    "yes",
    "no",
    "not",
    "please",
    "thank",
    "thanks",
    "dear",
    "outside",
    "inside",
    "besides",
    "beside",
    "together",
    "plus",
    "once",
    "twice",
    "working",
    "hands-on",
    "self-taught",
];

/// Common CV verbs a bullet may open with in present or past tense (compared by stem).
const COMMON_VERBS: &[&str] = &[
    "achieve",
    "analyse",
    "answer",
    "apply",
    "arrange",
    "assess",
    "audit",
    "automate",
    "calculate",
    "check",
    "clean",
    "coach",
    "collaborate",
    "collect",
    "communicate",
    "compare",
    "compile",
    "complete",
    "conduct",
    "coordinate",
    "create",
    "deliver",
    "deploy",
    "develop",
    "document",
    "draft",
    "edit",
    "enter",
    "establish",
    "evaluate",
    "explain",
    "fix",
    "forecast",
    "gather",
    "generate",
    "guide",
    "handle",
    "identify",
    "improve",
    "increase",
    "introduce",
    "investigate",
    "keep",
    "kept",
    "launch",
    "learn",
    "maintain",
    "make",
    "made",
    "map",
    "measure",
    "mentor",
    "model",
    "monitor",
    "organise",
    "plan",
    "prepare",
    "present",
    "prioritise",
    "process",
    "produce",
    "program",
    "provide",
    "publish",
    "query",
    "raise",
    "record",
    "reduce",
    "report",
    "research",
    "resolve",
    "review",
    "save",
    "schedule",
    "score",
    "select",
    "serve",
    "set",
    "share",
    "simplify",
    "solve",
    "streamline",
    "study",
    "summarise",
    "test",
    "track",
    "train",
    "translate",
    "tutor",
    "update",
    "visualise",
    "volunteer",
    "work",
    "write",
    "wrote",
    "gave",
    "give",
    "took",
    "take",
    "sent",
    "send",
    "met",
    "meet",
    "got",
    "get",
    "began",
    "begin",
    "chose",
    "choose",
    "drew",
    "draw",
    "found",
    "find",
    "held",
    "hold",
    "sold",
    "sell",
    "spoke",
    "speak",
    "told",
    "tell",
    "won",
    "win",
    "brought",
    "bring",
    "bought",
    "buy",
    "grew",
    "grow",
    "showed",
    "show",
    "cut",
    "put",
];

/// Words of a leading CV label ("Programming Languages:", "Technical Skills:").
const LABEL_WORDS: &[&str] = &[
    "skills",
    "skill",
    "languages",
    "language",
    "programming",
    "spoken",
    "tools",
    "tool",
    "technologies",
    "technology",
    "technical",
    "certifications",
    "certification",
    "certificates",
    "education",
    "experience",
    "summary",
    "profile",
    "interests",
    "key",
    "core",
    "other",
    "software",
    "and",
    "&",
];

/// True for a capitalised word at a sentence start that is an ordinary word, not a name: a
/// function word, a known verb, or a word the person's sources use in lowercase somewhere.
fn is_ordinary(tok: &str, ordinary: &HashSet<String>) -> bool {
    let rest_lower = tok.chars().skip(1).all(|c| !c.is_uppercase());
    if !rest_lower {
        return false;
    }
    let lower = tok.to_lowercase();
    let s = stem(&lower);
    FUNCTION_WORDS.contains(&lower.as_str())
        || tier(&lower).is_some()
        || SMALL_NUMBERS.contains(&lower.as_str())
        || TENS.contains(&lower.as_str())
        || COMMON_VERBS.iter().any(|v| stem(v) == s)
        || (lower.len() >= 5
            && lower.ends_with("ed")
            && lower.chars().all(|c| c.is_ascii_lowercase()))
        || (lower.len() >= 9
            && lower.ends_with("ly")
            && lower.chars().all(|c| c.is_ascii_lowercase()))
        || ordinary.contains(&s)
}

/// Stems of the words the person writes in lowercase, across every source.
fn ordinary_words(all: &[(String, String)]) -> HashSet<String> {
    let mut out = HashSet::new();
    for (_, text) in all {
        for m in TOKEN.find_iter(&normalise(text)) {
            let tok = clean_token(m.as_str());
            if tok.starts_with(char::is_lowercase) {
                out.insert(stem(tok));
            }
        }
    }
    out
}

/// Words a greeting, closing or signature may use besides the job and the person's name.
const FRAME_WORDS: &[&str] = &[
    "dear",
    "hiring",
    "manager",
    "managers",
    "team",
    "recruiting",
    "recruitment",
    "recruiter",
    "talent",
    "acquisition",
    "committee",
    "panel",
    "sir",
    "sirs",
    "madam",
    "to",
    "whom",
    "it",
    "may",
    "concern",
    "hello",
    "hi",
    "sincerely",
    "regards",
    "kind",
    "best",
    "warm",
    "warmest",
    "yours",
    "faithfully",
    "truly",
    "respectfully",
    "thank",
    "thanks",
    "you",
    "with",
    "many",
    "mr",
    "mrs",
    "ms",
    "miss",
    "mx",
    "dr",
    "the",
    "at",
    "of",
    "and",
    "for",
    "hr",
    "human",
    "resources",
    "department",
    "people",
    "colleagues",
];

// ---------------------------------------------------------------------------------------------
// Scope verbs.
//
// Ported from career-ops (MIT, https://github.com/santifer/career-ops), `verify-cv-facts.mjs`
// `SCOPE_VERB_TIERS`, `openingScopeVerb`, `opensWithJobTitle` and `scopeInflationClaims`.
// Added for this app: ran, taught and assisted, managed, headed, directed, oversaw, spearheaded.
// Tier 1: took part. Tier 2: did the work. Tier 3: owned the mandate.

const SCOPE_TIERS: &[(u8, &[&str])] = &[
    (
        1,
        &["contribute", "contributed", "contributes", "contributing"],
    ),
    (1, &["help", "helped", "helps", "helping"]),
    (1, &["support", "supported", "supports", "supporting"]),
    (1, &["assist", "assisted", "assists", "assisting"]),
    (1, &["use", "used", "uses", "using"]),
    (2, &["build", "built", "builds", "building"]),
    (
        2,
        &["implement", "implemented", "implements", "implementing"],
    ),
    (2, &["design", "designed", "designs", "designing"]),
    (2, &["run", "ran", "runs", "running"]),
    (2, &["teach", "taught", "teaches", "teaching"]),
    (3, &["lead", "led", "leads", "leading"]),
    (3, &["own", "owned", "owns", "owning"]),
    (
        3,
        &["architect", "architected", "architects", "architecting"],
    ),
    (3, &["drive", "drove", "drives", "driving"]),
    (3, &["manage", "managed", "manages", "managing"]),
    (3, &["head", "headed", "heads", "heading"]),
    (3, &["direct", "directed", "directs", "directing"]),
    (3, &["oversee", "oversaw", "oversees", "overseeing"]),
    (
        3,
        &["spearhead", "spearheaded", "spearheads", "spearheading"],
    ),
    (3, &["supervise", "supervised", "supervises", "supervising"]),
    (3, &["founded", "founding", "founds", "co-founded"]),
];

/// The tier of a scope verb and all its forms.
fn verb_group(word: &str) -> Option<(u8, &'static [&'static str])> {
    let word = word.to_lowercase();
    SCOPE_TIERS
        .iter()
        .find(|(_, forms)| forms.contains(&word.as_str()))
        .copied()
}

fn tier(word: &str) -> Option<u8> {
    verb_group(word).map(|(t, _)| t)
}

const TIER_WORDS: [&str; 3] = [
    "helped, supported, contributed",
    "built, ran, taught, designed",
    "led, owned, managed",
];

/// One work item and the verb that governs it.
fn scope_clauses(text: &str) -> Vec<&str> {
    static SPLIT: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i)\s*[,;:]\s*|\s+(?:and|then|plus|while|before|after)\s+"));
    SPLIT
        .split(text)
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .collect()
}

fn first_word(text: &str) -> &str {
    let text = text.trim_start_matches(|c: char| !c.is_alphanumeric());
    let end = text
        .find(|c: char| !c.is_alphabetic())
        .unwrap_or(text.len());
    &text[..end]
}

/// "Lead teacher for ...", "Architect on ...": a job title, not a verb.
fn opens_with_job_title(text: &str) -> bool {
    const PREPOSITIONS: &[&str] = &["for", "on", "of", "at", "in", "with"];
    const DETERMINERS: &[&str] = &[
        "the", "a", "an", "our", "my", "their", "its", "this", "that", "these", "those", "all",
        "every", "each", "both",
    ];
    const ROLES: &[&str] = &[
        "engineer",
        "developer",
        "designer",
        "architect",
        "manager",
        "scientist",
        "analyst",
        "consultant",
        "teacher",
        "researcher",
        "administrator",
        "specialist",
        "tutor",
        "instructor",
        "volunteer",
        "writer",
    ];
    let words: Vec<String> = TOKEN
        .find_iter(text)
        .map(|m| m.as_str().to_lowercase())
        .collect();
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
    static LED_TO: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i)^(?:lead|leads|leading|led)\s+to\b"));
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
    static I_VERB: LazyLock<Regex> = LazyLock::new(|| {
        re(r"\bI\s+(?:(?:have|had|also|then|later|personally|\w+ly)\s+)*([A-Za-z]+)")
    });
    let c = I_VERB.captures(clause)?;
    let verb = c.get(1)?.as_str();
    if verb.eq_ignore_ascii_case("led") && clause[c.get(1)?.end()..].trim_start().starts_with("to ")
    {
        return None;
    }
    tier(verb).map(|t| (verb.to_string(), t))
}

/// The tier a source clause gives its work item. `None` when its verb is not ranked, which
/// counts as support: only positive evidence that the source is weaker blocks a claim.
fn source_tier(clause: &str) -> Option<u8> {
    static SUBJECT: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i)^(?:yes\s+)?(?:i|we)\s+(?:(?:have|had|also|\w+ly)\s+)*"));
    static PHRASES: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i)^(?:worked\s+on|part\s+of\s+the\s+team)\b"));
    let clause = clause.trim_start_matches(|c: char| !c.is_alphanumeric());
    let clause = SUBJECT.replace(clause, "");
    if PHRASES.is_match(&clause) {
        return Some(1);
    }
    opening_verb(&clause).map(|(_, t)| t)
}

const STOPWORDS: &[&str] = &[
    "the", "and", "for", "with", "from", "into", "onto", "that", "this", "their", "them", "they",
    "our", "his", "her", "its", "was", "were", "are", "has", "have", "had", "who", "which", "used",
    "use", "using", "about", "over", "under", "per", "all", "each", "every", "also", "more",
    "most", "than", "then", "out", "new", "one", "who", "whom", "school",
];

/// Lowercase content words of a clause, without scope verbs, so a verb never links two items.
fn content_tokens(text: &str) -> HashSet<String> {
    TOKEN
        .find_iter(&straighten(text))
        .map(|m| clean_token(m.as_str()).to_lowercase())
        .filter(|w| {
            (w.len() >= 3 || w.chars().all(|c| c.is_ascii_digit()))
                && !STOPWORDS.contains(&w.as_str())
                && tier(w).is_none()
        })
        .collect()
}

/// True when a cited text uses the claim's verb itself in any form ("building" for "Built"),
/// and not after "helped" or the like ("helped build" does not vouch for "Built").
fn source_uses_verb(verb: &str, cited: &[(String, String)]) -> bool {
    let Some((_, forms)) = verb_group(verb) else {
        return false;
    };
    cited.iter().any(|(_, text)| {
        let words: Vec<String> = TOKEN
            .find_iter(text)
            .map(|m| clean_token(m.as_str()).to_lowercase())
            .collect();
        words.iter().enumerate().any(|(i, w)| {
            forms.contains(&w.as_str())
                && !(forms[0] == "lead" && words.get(i + 1).is_some_and(|n| n == "to"))
                && !words[i.saturating_sub(2)..i]
                    .iter()
                    .any(|p| tier(p) == Some(1))
        })
    })
}

/// Words that claim ownership wherever they stand: "led", "manager", "head of", "independently".
fn ownership_words(text: &str) -> Vec<String> {
    static OWNERSHIP: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)\b(led|lead|leads|leading|manage|managed|manages|managing|managers?|headed|head\s+of|directed|directing|directors?|founded|founders?|co-founded|owned|owners?|oversaw|oversee|oversees|overseeing|supervised|supervise|supervising|supervisors?|spearheaded|spearheading|independently|single-handedly|singlehandedly)\b(\s+to\b)?",
        )
    });
    OWNERSHIP
        .captures_iter(text)
        .filter(|c| {
            let w = c[1].to_lowercase();
            let led_to =
                c.get(2).is_some() && matches!(w.as_str(), "led" | "lead" | "leads" | "leading");
            let hiring = w.starts_with("manager")
                && text[..c.get(1).unwrap().start()]
                    .to_lowercase()
                    .trim_end()
                    .ends_with("hiring");
            !led_to && !hiring
        })
        .map(|c| c[1].to_string())
        .collect()
}

/// A finding when the claim uses an ownership word and no cited source says the person owned
/// anything: no ownership word, no "alone" or "on my own".
fn ownership_problem(text: &str, cited: &[(String, String)], cited_ids: &str) -> Option<String> {
    static ALONE: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i)\b(?:alone|on\s+my\s+own|by\s+myself|solely|sole)\b"));
    let claimed = ownership_words(text);
    let word = claimed.first()?;
    let backed = cited
        .iter()
        .any(|(_, t)| !ownership_words(t).is_empty() || ALONE.is_match(t));
    (!backed).then(|| {
        format!(
            "\"{word}\" claims more ownership than the cited sources ({cited_ids}) give: none of them says the person led, managed or owned this. \
             Use the source's own wording, or use \"{word}\" only if a saved answer from the person says so, and cite it."
        )
    })
}

/// A finding when the claim's verb climbs above every cited source clause about the same work.
/// A source clause whose verb is not ranked counts as doing the work (tier 2).
fn scope_problem(kind: ClaimKind, text: &str, cited: &[(String, String)]) -> Option<String> {
    for clause in scope_clauses(text) {
        let found = if kind == ClaimKind::Sentence {
            sentence_verb(clause).or_else(|| opening_verb(clause))
        } else {
            opening_verb(clause)
        };
        let Some((verb, claimed)) = found else {
            continue;
        };
        if claimed < 2 {
            continue;
        }
        let tokens = content_tokens(clause);
        if tokens.is_empty() || source_uses_verb(&verb, cited) {
            continue;
        }
        let mut weaker: Option<(u8, usize, &str, &str)> = None;
        let mut vouched = false;
        for (id, text) in cited {
            for source_clause in scope_clauses(text) {
                let shared = content_tokens(source_clause).intersection(&tokens).count();
                if shared == 0 {
                    continue;
                }
                let t = source_tier(source_clause).unwrap_or(2);
                if t >= claimed {
                    vouched = true;
                } else if shared >= tokens.len().min(2)
                    && weaker.is_none_or(|(w, n, _, _)| (t, shared) > (w, n))
                {
                    weaker = Some((t, shared, id, text));
                }
            }
        }
        if vouched {
            continue;
        }
        if let Some((t, _, id, text)) = weaker {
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

/// The text with every whole occurrence of `phrase` taken out (any case, any punctuation between
/// its words), so a letter may name the job without vouching for each word of its title.
fn without_phrase(text: &str, phrase: &str) -> String {
    let words: Vec<String> = phrase
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(regex::escape)
        .collect();
    if words.is_empty() {
        return text.to_string();
    }
    re(&format!(r"(?i)\b{}\b", words.join(r"[^\p{L}\p{N}]+")))
        .replace_all(text, " ")
        .into_owned()
}

/// Empty result = the document passes.
pub fn check_claims(claims: &[Claim], sources: &Sources) -> Vec<Finding> {
    static LABEL: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*\p{L}[\p{L} &/-]{0,40}:"));
    let all = sources.all();
    let all_ev: Vec<(&str, Evidence)> = all
        .iter()
        .map(|(id, t)| (id.as_str(), Evidence::of([t.as_str()])))
        .collect();
    let ordinary = ordinary_words(&all);
    let job = format!("{}\n{}", sources.job_company, sources.job_title);
    let mut out = Vec::new();

    for claim in claims {
        let mut problems: Vec<String> = Vec::new();
        if claim.text.trim().is_empty() {
            continue;
        }

        let (cited, ev) = if claim.kind == ClaimKind::Frame {
            // A frame names only the person, the company and the job.
            let name_line = sources
                .cv_lines
                .iter()
                .find(|l| !l.trim().is_empty())
                .cloned()
                .unwrap_or_default();
            let contact = sources
                .cv_lines
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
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
                    Ok(text) => cited.push((id.clone(), normalise(&text))),
                    Err(problem) => problems.push(format!(
                        "{problem}. Cite only sources that exist, or remove the claim."
                    )),
                }
            }
            if cited.is_empty() {
                push_all(&mut out, claim, problems);
                continue;
            }
            (
                cited.clone(),
                Evidence::of(cited.iter().map(|(_, t)| t.as_str())),
            )
        };
        let cited_ids = if cited.is_empty() {
            "the job's company and title, and the person's name".to_string()
        } else {
            cited
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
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

        // A letter sentence may name the company and the job title, each as a whole.
        let mut text = normalise(&claim.text);
        if claim.kind == ClaimKind::Sentence {
            for phrase in [&sources.job_title, &sources.job_company] {
                text = without_phrase(&text, phrase);
            }
        }

        // Numbers: the same value, unit and counted thing as a cited source.
        for n in numbers_in(&text, false) {
            let shown = &n.shown;
            match number_check(&n, &ev.numbers) {
                Ok(()) => {}
                Err(NumberMiss::Absent) => {
                    let hint = elsewhere(&|e: &Evidence| number_check(&n, &e.numbers).is_ok());
                    problems.push(format!("The number \"{shown}\" is not in the cited sources ({cited_ids}).{hint}"));
                }
                Err(NumberMiss::Unit(said)) => {
                    let hint = elsewhere(&|e: &Evidence| number_check(&n, &e.numbers).is_ok());
                    problems.push(format!(
                        "The number \"{shown}\" does not match the cited sources ({cited_ids}): there it is \"{said}\", which counts something else or has another unit. \
                         Use the number only for what the source counts.{hint}"
                    ));
                }
                Err(NumberMiss::Qualifier) => problems.push(format!(
                    "\"{shown}\" is larger than the cited sources ({cited_ids}) say: they give the number without that word. Write the number as the source states it."
                )),
            }
        }

        // Names, tools, places, months.
        let label_end = if claim.kind == ClaimKind::Frame {
            0
        } else {
            LABEL.find(&text).map_or(0, |m| m.end())
        };
        for m in TOKEN.find_iter(&text) {
            let tok = clean_token(m.as_str());
            let in_label = m.end() < label_end;
            if in_label && LABEL_WORDS.contains(&tok.to_lowercase().as_str()) {
                continue;
            }
            let lenient = in_label
                || (matches!(claim.kind, ClaimKind::Bullet | ClaimKind::Sentence)
                    && at_sentence_start(&text, m.start()));
            if let Some(month) = month_number(tok) {
                let by_number = text[m.end()..]
                    .trim_start()
                    .starts_with(|c: char| c.is_ascii_digit())
                    || text[..m.start()]
                        .trim_end()
                        .ends_with(|c: char| c.is_ascii_digit());
                if tok == "May" && !by_number {
                    continue; // the verb
                }
                if !ev.months.contains(&month) {
                    let hint = elsewhere(&|e: &Evidence| e.months.contains(&month));
                    problems.push(format!(
                        "The month \"{tok}\" is not in the cited sources ({cited_ids}).{hint}"
                    ));
                }
                continue;
            }
            let needs_source = |w: &str| is_name(w) && !(lenient && is_ordinary(w, &ordinary));
            if !needs_source(tok) {
                continue;
            }
            let missing: Vec<&str> = if ev.has_word(tok) {
                Vec::new()
            } else if tok.contains(['-', '/']) {
                tok.split(['-', '/'])
                    .filter(|p| needs_source(p) && !ev.has_word(p))
                    .collect()
            } else {
                vec![tok]
            };
            for word in missing {
                let hint = elsewhere(&|e: &Evidence| e.has_word(word));
                let what = if claim.kind == ClaimKind::Frame {
                    format!(
                        "\"{word}\" is not the job's company or title or the person's name. A greeting, closing or signature may name only those."
                    )
                } else {
                    format!("\"{word}\" is not in the cited sources ({cited_ids}).")
                };
                problems.push(format!("{what}{hint}"));
            }
        }

        // Scope of the verb, then ownership words anywhere in the claim.
        if matches!(claim.kind, ClaimKind::Bullet | ClaimKind::Sentence) {
            match scope_problem(claim.kind, &text, &cited) {
                Some(p) => problems.push(p),
                None => problems.extend(ownership_problem(&text, &cited, &cited_ids)),
            }
        }

        push_all(&mut out, claim, problems);
    }
    out
}

fn push_all(out: &mut Vec<Finding>, claim: &Claim, problems: Vec<String>) {
    let mut seen = HashSet::new();
    for problem in problems {
        if seen.insert(problem.clone()) {
            out.push(Finding {
                path: claim.path.clone(),
                text: claim.text.clone(),
                problem,
            });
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
    (
        "proven track record",
        "give the record itself from the sources",
    ),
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
    (
        "team player",
        "give an example of the teamwork from the sources",
    ),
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

static STOCK_RE: LazyLock<Vec<(&str, &str, Regex)>> = LazyLock::new(|| {
    STOCK
        .iter()
        .map(|(p, hint)| (*p, *hint, phrase_regex(p)))
        .collect()
});
static LETTER_RE: LazyLock<Vec<(&str, Regex)>> =
    LazyLock::new(|| LETTER_STOCK.iter().map(|p| (*p, phrase_regex(p))).collect());
static CHATBOT_RE: LazyLock<Vec<(&str, Regex)>> =
    LazyLock::new(|| CHATBOT.iter().map(|p| (*p, phrase_regex(p))).collect());

/// Text with date and number ranges written as "2018 to 2024", so the dash checks skip them.
fn without_ranges(text: &str) -> String {
    static RANGE: LazyLock<Regex> = LazyLock::new(|| {
        let months = "jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec";
        re(&format!(
            r"(?i)(\d[\d,.%]*|\b(?:{months})[a-z]*\.?)\s*(?:-|--|\u{{2013}}|\u{{2014}})\s*(\d|present\b|now\b|current\b|today\b|date\b|(?:{months})[a-z]*\b)"
        ))
    });
    RANGE.replace_all(text, "$1 to $2").into_owned()
}

/// `own_text` is the person's base CV plus their answers: the voice reference.
pub fn check_voice(claims: &[Claim], own_text: &str) -> Vec<Finding> {
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"[\u{00AD}\u{200B}-\u{200F}\u{2028}\u{2029}\u{202A}-\u{202E}\u{2060}-\u{2064}\u{2066}-\u{2069}\u{FEFF}\u{E0000}-\u{E007F}]",
        )
    });
    static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"\[[^\]\n]*\p{L}[^\]\n]*\]|\{\{?\s*[A-Za-z_][A-Za-z_ ]{0,40}\}?\}|<[A-Z][A-Za-z ]{1,30}>|\b(?:XXX+|TODO|TBD|Lorem ipsum)\b",
        )
    });
    static NOT_JUST: LazyLock<Regex> = LazyLock::new(|| {
        re(
            r"(?i)\bnot\s+(?:just|only|merely|simply)\b[^.;!?]{1,80}?\bbut\b|\b(?:isn't|is not|wasn't|was not)\s+(?:just|only|merely)\b[^.;!?]{1,80}?[,;]\s*(?:it's|it is|it was)\b",
        )
    });
    static LABEL: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*[A-Z][A-Za-z ]{0,25}:\s"));
    static SPACED_HYPHEN: LazyLock<Regex> = LazyLock::new(|| re(r"\s--?\s"));

    let own = straighten(own_text);
    let own_ranges = without_ranges(&own);
    let mut out = Vec::new();
    let mut push = |claim: &Claim, problem: String| {
        out.push(Finding {
            path: claim.path.clone(),
            text: claim.text.clone(),
            problem,
        })
    };

    for claim in claims {
        let text = straighten(&claim.text);
        let kind = claim.kind;
        let prose = matches!(kind, ClaimKind::Bullet | ClaimKind::Sentence);

        if HIDDEN.is_match(&text) {
            push(claim, "The text contains a hidden or zero-width character. Remove it; applicant systems read it as junk.".into());
        }
        for m in PLACEHOLDER.find_iter(&text) {
            push(
                claim,
                format!(
                    "\"{}\" is a leftover placeholder. Replace it with the real value from the sources or the job, or remove it.",
                    m.as_str()
                ),
            );
        }
        for (phrase, re) in CHATBOT_RE.iter() {
            if re.is_match(&text) && !re.is_match(&own) {
                push(
                    claim,
                    format!(
                        "\"{phrase}\" is chat-assistant wording, not part of a CV or letter. Delete it."
                    ),
                );
            }
        }
        if kind == ClaimKind::Frame {
            continue;
        }
        for (phrase, hint, re) in STOCK_RE.iter() {
            if re.is_match(&text) && !re.is_match(&own) {
                push(
                    claim,
                    format!(
                        "\"{phrase}\" is stock wording the person does not use. Rewrite without it: {hint}. Keep every fact as it is."
                    ),
                );
            }
        }
        if prose {
            let ranged = without_ranges(&text);
            for (dash, name) in [('\u{2014}', "an em dash"), ('\u{2013}', "an en dash")] {
                if ranged.contains(dash) && !own_ranges.contains(dash) {
                    push(
                        claim,
                        format!(
                            "The text uses {name} as punctuation. Use a period or a comma instead. Dashes in date ranges are fine."
                        ),
                    );
                }
            }
            if let Some(m) = NOT_JUST.find(&text).filter(|_| !NOT_JUST.is_match(&own)) {
                push(
                    claim,
                    format!(
                        "\"{}\" is the \"not just X but Y\" pattern. State the point directly.",
                        m.as_str().trim()
                    ),
                );
            }
        }
        if kind == ClaimKind::Sentence {
            if SPACED_HYPHEN.is_match(&without_ranges(&text))
                && !SPACED_HYPHEN.is_match(&own_ranges)
            {
                push(
                    claim,
                    "The sentence uses a spaced hyphen as a dash. Use a period or a comma instead."
                        .into(),
                );
            }
            for (phrase, re) in LETTER_RE.iter() {
                if re.is_match(&text) && !re.is_match(&own) {
                    push(
                        claim,
                        format!(
                            "\"{phrase}\" is a stock cover-letter line that could open or close any letter. Replace it with something specific to this job and the person's sources, or delete it."
                        ),
                    );
                }
            }
            if let Some(m) = LABEL.find(&text) {
                push(
                    claim,
                    format!(
                        "A letter sentence should not open with a label (\"{}\"). Write it as a plain sentence.",
                        m.as_str().trim()
                    ),
                );
            }
        }
    }

    // The same opening verb on three or more bullets of one entry.
    let own_openings: HashMap<String, usize> = own.lines().fold(HashMap::new(), |mut acc, line| {
        let line = line.trim_start();
        let line = line
            .strip_prefix('[')
            .and_then(|l| l.split_once("] "))
            .map_or(line, |(_, rest)| rest);
        *acc.entry(first_word(line).to_lowercase()).or_default() += 1;
        acc
    });
    let mut by_entry: Vec<(&str, Vec<&Claim>)> = Vec::new();
    for claim in claims.iter().filter(|c| c.kind == ClaimKind::Bullet) {
        let Some((entry, _)) = claim.path.rsplit_once(".bullets[") else {
            continue;
        };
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
                push(
                    b,
                    format!(
                        "{} bullets of this entry open with \"{}\". Start this one with a different verb that the cited source supports, no stronger than the source's own verb.",
                        list.len(),
                        first_word(&b.text)
                    ),
                );
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;

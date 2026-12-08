//! The shape of a generated CV and cover letter.
//!
//! Skills write these as JSON (`jobs/<id>/cv.json`, `jobs/<id>/letter.json`). The checks read
//! them to trace every claim to its source, and the renderer turns them into a PDF.
//!
//! A source is `cv:<line number>` (a line of the person's base CV, `cv.md`) or
//! `answer:<id>` (an answer the person gave, in `answers.json`).

use serde::{Deserialize, Serialize};

/// A piece of text written in the person's name, with where each fact in it comes from.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Sourced {
    pub text: String,
    #[serde(default)]
    pub sources: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct CvDoc {
    pub name: Sourced,
    /// Location, email, phone, links: one item each.
    pub contact: Vec<Sourced>,
    /// Optional opening lines under the name, one sentence per item.
    pub summary: Vec<Sourced>,
    pub sections: Vec<Section>,
    /// Language of the text as a two-letter code ("fr", "ar"). Empty means English.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub lang: String,
}

/// A CV section. `entries` for dated things (jobs, education), `lines` for plain lines (skills).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Section {
    pub title: String,
    pub entries: Vec<Entry>,
    pub lines: Vec<Sourced>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Entry {
    /// Job title, degree or project name.
    pub title: String,
    /// Employer or school, with its place if the CV gives one.
    pub org: String,
    pub dates: String,
    /// Sources for the title, org and dates together.
    pub sources: Vec<String>,
    pub bullets: Vec<Sourced>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct LetterDoc {
    /// "Dear ... ," The only names allowed here come from the job posting.
    pub greeting: String,
    /// Paragraphs of sentences. Every sentence carries its own sources.
    pub paragraphs: Vec<Vec<Sourced>>,
    pub closing: String,
    pub signature: String,
}

/// One checkable statement taken out of a document.
#[derive(Clone, Debug, PartialEq)]
pub struct Claim {
    /// Where it sits in the JSON, for example `sections[0].entries[1].bullets[2]`.
    pub path: String,
    pub text: String,
    pub sources: Vec<String>,
    /// CV bullets and entry headings follow CV conventions (fragments, no subject).
    pub kind: ClaimKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimKind {
    /// Name, contact line, entry heading, skills line: facts copied over, not prose.
    Fact,
    /// A CV bullet or summary sentence.
    Bullet,
    /// A sentence of the cover letter.
    Sentence,
    /// Greeting, closing, signature: no sources of their own. They may name only the
    /// person, the company and the job title.
    Frame,
}

impl CvDoc {
    pub fn claims(&self) -> Vec<Claim> {
        let mut out = Vec::new();
        let fact = |path: String, s: &Sourced, kind| Claim {
            path,
            text: s.text.clone(),
            sources: s.sources.clone(),
            kind,
        };
        out.push(fact("name".into(), &self.name, ClaimKind::Fact));
        for (i, c) in self.contact.iter().enumerate() {
            out.push(fact(format!("contact[{i}]"), c, ClaimKind::Fact));
        }
        for (i, s) in self.summary.iter().enumerate() {
            out.push(fact(format!("summary[{i}]"), s, ClaimKind::Bullet));
        }
        for (si, section) in self.sections.iter().enumerate() {
            for (ei, entry) in section.entries.iter().enumerate() {
                let heading: Vec<&str> = [
                    entry.title.as_str(),
                    entry.org.as_str(),
                    entry.dates.as_str(),
                ]
                .into_iter()
                .filter(|x| !x.trim().is_empty())
                .collect();
                out.push(Claim {
                    path: format!("sections[{si}].entries[{ei}]"),
                    text: heading.join(", "),
                    sources: entry.sources.clone(),
                    kind: ClaimKind::Fact,
                });
                for (bi, bullet) in entry.bullets.iter().enumerate() {
                    out.push(fact(
                        format!("sections[{si}].entries[{ei}].bullets[{bi}]"),
                        bullet,
                        ClaimKind::Bullet,
                    ));
                }
            }
            for (li, line) in section.lines.iter().enumerate() {
                out.push(fact(
                    format!("sections[{si}].lines[{li}]"),
                    line,
                    ClaimKind::Fact,
                ));
            }
        }
        out
    }
}

impl LetterDoc {
    pub fn claims(&self) -> Vec<Claim> {
        let frame = |path: &str, text: &str| Claim {
            path: path.into(),
            text: text.into(),
            sources: Vec::new(),
            kind: ClaimKind::Frame,
        };
        let mut out = vec![frame("greeting", &self.greeting)];
        for (pi, paragraph) in self.paragraphs.iter().enumerate() {
            for (si, sentence) in paragraph.iter().enumerate() {
                out.push(Claim {
                    path: format!("paragraphs[{pi}][{si}]"),
                    text: sentence.text.clone(),
                    sources: sentence.sources.clone(),
                    kind: ClaimKind::Sentence,
                });
            }
        }
        out.push(frame("closing", &self.closing));
        out.push(frame("signature", &self.signature));
        out
    }
}

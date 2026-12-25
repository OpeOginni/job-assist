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
    /// The letter's last sentence when it cites nothing ("I would welcome the chance to talk
    /// about the role."): checked like a frame, written like a sentence.
    ClosingSentence,
    /// A section title that is not a standard heading ("Clinical Placements"): every name and
    /// number in it must be somewhere in the person's CV or answers.
    Heading,
}

/// Words of the headings any CV has, without accents: one string each for English, French,
/// German, Spanish, Portuguese, Italian and Dutch. A title made only of these ("Work
/// Experience", "Formation", "Berufserfahrung") states nothing about the person.
const HEADING_WORDS: &[&str] = &[
    // English
    "experience experiences work working employment professional career history education \
     educational academic background qualifications qualification training skills skill key \
     core technical competencies competences strengths expertise areas summary profile \
     personal statement objective about me languages language certifications certification \
     certificates licenses licences license licence registrations registration projects \
     project volunteering volunteer community interests hobbies activities extracurricular \
     achievements accomplishments awards honours honors publications research references \
     additional information other relevant selected memberships affiliations development \
     courses continuing tools technologies software contact details and of the",
    // French
    "professionnelle professionnelles professionnel professionnels parcours formation \
     formations etudes diplomes competence langues certificats projets benevolat centres \
     interet interets loisirs profil resume informations complementaires autres cles \
     techniques realisations activites associatives distinctions prix d l de des du la le \
     les et en",
    // German
    "berufserfahrung erfahrung beruflicher berufliche werdegang ausbildung bildung \
     bildungsweg schulbildung studium kenntnisse fahigkeiten kompetenzen sprachen \
     sprachkenntnisse zertifikate zertifizierungen weiterbildung fortbildungen projekte \
     ehrenamt ehrenamtliches engagement interessen hobbys kurzprofil zusammenfassung \
     personliche daten angaben sonstiges auszeichnungen veroffentlichungen edv und uber \
     mich",
    // Spanish
    "experiencia profesional laboral trayectoria educacion formacion academica estudios \
     habilidades competencias aptitudes conocimientos idiomas certificaciones certificados \
     cursos proyectos voluntariado intereses aficiones perfil resumen sobre mi datos \
     personales otros logros premios publicaciones referencias informacion adicional y del \
     el e",
    // Portuguese
    "profissional profissionais formacao educacao escolaridade linguas certificacoes \
     projetos projectos interesses resumo mim pessoais outras informacoes conquistas \
     publicacoes adicionais da do",
    // Italian
    "esperienza esperienze professionale professionali lavorativa lavorative istruzione \
     formazione studi competenze capacita lingue linguistiche certificazioni certificati \
     corsi progetti volontariato interessi hobby profilo sommario riepilogo chi sono dati \
     personali altre informazioni aggiuntive premi pubblicazioni referenze di della",
    // Dutch
    "werkervaring ervaring loopbaan opleiding opleidingen onderwijs vaardigheden \
     competenties talen talenkennis certificaten certificeringen cursussen projecten \
     vrijwilligerswerk profiel samenvatting over mij persoonlijke gegevens overige \
     informatie aanvullende prestaties publicaties referenties van het",
];

/// Whether a section title is a standard heading, in any case and with or without accents.
pub fn is_standard_heading(title: &str) -> bool {
    let folded: String = title
        .to_lowercase()
        .chars()
        .filter(|c| !('\u{300}'..='\u{36F}').contains(c))
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            c => c,
        })
        .collect();
    folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .all(|w| HEADING_WORDS.iter().any(|l| l.split(' ').any(|h| h == w)))
}

/// Whether `c` belongs to a script that needs the zero-width joiner and non-joiner (U+200D,
/// U+200C) to be spelled right: Arabic (with Persian and Urdu), Syriac, and the scripts of India
/// and Sri Lanka. Next to such a character the two are part of the word; anywhere else they are
/// junk.
pub fn needs_joiners(c: char) -> bool {
    matches!(c,
        '\u{0600}'..='\u{074F}' // Arabic, Syriac
        | '\u{0750}'..='\u{077F}' // Arabic Supplement
        | '\u{0860}'..='\u{08FF}' // Syriac Supplement, Arabic Extended
        | '\u{0900}'..='\u{0DFF}' // Devanagari to Sinhala
        | '\u{A8E0}'..='\u{A8FF}' // Devanagari Extended
        | '\u{FB50}'..='\u{FDFF}' // Arabic Presentation Forms-A
        | '\u{FE70}'..='\u{FEFC}' // Arabic Presentation Forms-B
    )
}

/// Whether `c` is a letter of a right-to-left script (Hebrew, Arabic, Syriac, Thaana, N'Ko).
/// Text with such letters is bidirectional, and needs the left-to-right and right-to-left
/// marks (U+200E, U+200F) to show numbers and Latin words in the right place.
pub fn is_rtl(c: char) -> bool {
    matches!(c,
        '\u{0590}'..='\u{08FF}'
        | '\u{FB1D}'..='\u{FDFF}'
        | '\u{FE70}'..='\u{FEFC}'
    )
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
            if !section.title.trim().is_empty() && !is_standard_heading(&section.title) {
                out.push(Claim {
                    path: format!("sections[{si}].title"),
                    text: section.title.clone(),
                    sources: Vec::new(),
                    kind: ClaimKind::Heading,
                });
            }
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
        // One plain closing sentence may cite nothing.
        if let Some(last) = out
            .last_mut()
            .filter(|c| c.kind == ClaimKind::Sentence && c.sources.is_empty())
        {
            last.kind = ClaimKind::ClosingSentence;
        }
        out.push(frame("closing", &self.closing));
        out.push(frame("signature", &self.signature));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sourced(text: &str, ids: &[&str]) -> Sourced {
        Sourced {
            text: text.into(),
            sources: ids.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn standard_headings() {
        for title in [
            "Experience",
            "WORK EXPERIENCE",
            "Professional Experience",
            "Education & Training",
            "Skills and Languages",
            "Licences / Registrations",
            "Certifications",
            "Expérience professionnelle",
            "Centres d'intérêt",
            "Compétences",
            "Berufserfahrung",
            "Persönliche Daten",
            "Experiencia laboral",
            "Educación",
            "Formação Acadêmica",
            "Esperienze lavorative",
            "Werkervaring",
            "",
        ] {
            assert!(is_standard_heading(title), "{title}");
        }
        for title in [
            "Certifications: CPA",
            "Clinical Placements",
            "Experience (10 years)",
            "Google Projects",
            "Teaching Practice",
        ] {
            assert!(!is_standard_heading(title), "{title}");
        }
    }

    #[test]
    fn only_other_section_titles_are_claims() {
        let cv = CvDoc {
            sections: vec![
                Section {
                    title: "Experience".into(),
                    ..Default::default()
                },
                Section {
                    title: "Certifications: CPA".into(),
                    lines: vec![sourced("Google Data Analytics Certificate", &["cv:19"])],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let headings: Vec<Claim> = cv
            .claims()
            .into_iter()
            .filter(|c| c.kind == ClaimKind::Heading)
            .collect();
        assert_eq!(headings.len(), 1);
        assert_eq!(headings[0].path, "sections[1].title");
        assert_eq!(headings[0].text, "Certifications: CPA");
    }

    #[test]
    fn last_sentence_without_sources_is_the_closing_sentence() {
        let mut letter = LetterDoc {
            greeting: "Dear Acme hiring team,".into(),
            paragraphs: vec![
                vec![sourced("I taught maths for six years.", &["cv:5"])],
                vec![
                    sourced("I have no source.", &[]),
                    sourced("I would welcome the chance to talk.", &[]),
                ],
            ],
            closing: "Kind regards,".into(),
            signature: "Amara Okafor".into(),
        };
        let kinds =
            |l: &LetterDoc| -> Vec<ClaimKind> { l.claims().iter().map(|c| c.kind).collect() };
        use ClaimKind::*;
        assert_eq!(
            kinds(&letter),
            [Frame, Sentence, Sentence, ClosingSentence, Frame, Frame]
        );
        // A last sentence with sources is an ordinary sentence.
        letter.paragraphs[1][1].sources = vec!["cv:5".into()];
        assert_eq!(
            kinds(&letter),
            [Frame, Sentence, Sentence, Sentence, Frame, Frame]
        );
        letter.paragraphs.clear();
        assert_eq!(kinds(&letter), [Frame, Frame, Frame]);
    }

    #[test]
    fn joiner_and_bidi_scripts() {
        for c in ['ی', 'ک', 'ے', 'क', '्', 'ক', 'ம', 'ස', 'ܐ'] {
            assert!(needs_joiners(c), "{c}");
        }
        for c in ['a', 'é', 'א', '中', '😀', '\u{FEFF}'] {
            assert!(!needs_joiners(c), "{c}");
        }
        for c in ['א', 'ب', 'ی'] {
            assert!(is_rtl(c), "{c}");
        }
        for c in ['a', 'क', '1', '\u{FEFF}'] {
            assert!(!is_rtl(c), "{c}");
        }
    }
}

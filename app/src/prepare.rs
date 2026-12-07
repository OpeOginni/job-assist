//! Preparing an application: from a scored job to a tailored CV and cover letter, with every line
//! checked against what the person gave, then turned into PDFs (DECISIONS.md, sections 4 and 9).
//! Runs on a thread like scoring does; each step shows as the job's status text.

use std::collections::HashSet;

use jsa_checks::{Finding, Sources, check_claims, check_voice};
use jsa_doc::{CvDoc, LetterDoc};
use jsa_render::{Paper, render_cv, render_letter};
use rune::{AppHandle, Pixels};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::opencode::Client;
use crate::paths::Paths;
use crate::state::{Run, State};
use crate::store::{self, HistoryEntry, Job, Profile, read_json, write_json};

/// The question a typed direction is saved under, so a fact stated in it can be cited.
pub const DIRECTION_QUESTION: &str = "Your direction for this application";

const WRITER: &[&str] = &["ja-tailor-cv", "ja-voice"];
const LETTER: &[&str] = &["ja-cover-letter", "ja-voice"];

/// The documents of the job on screen, as page images, and what was left out of them.
pub struct Preview {
    pub job_id: String,
    pub cv: Vec<Pixels>,
    pub letter: Vec<Pixels>,
    pub left_out: Vec<LeftOut>,
}

/// A statement the app took out because nothing the person gave backs it up.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LeftOut {
    pub document: String,
    pub text: String,
    pub problem: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Doc {
    Cv,
    Letter,
}

impl Doc {
    fn file(self) -> &'static str {
        match self {
            Doc::Cv => "cv.json",
            Doc::Letter => "letter.json",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Doc::Cv => "CV",
            Doc::Letter => "Cover letter",
        }
    }
}

/// One problem with one statement. `claim` is false for a wording (voice) problem.
#[derive(Clone, Debug, PartialEq)]
struct Found {
    doc: Doc,
    claim: bool,
    finding: Finding,
}

/// Starts preparing the job's CV and letter. A direction typed by the person is saved as an
/// answer first, then passed to the writer.
pub fn start(s: &mut State, job_id: &str, direction: Option<String>) {
    let (Some(client), Some(handle), Some(model)) = (s.client(), s.handle.clone(), s.model.clone()) else {
        s.error = Some("The assistant is not ready yet. Sign in with ChatGPT first.".into());
        return;
    };
    if s.run_for(job_id).is_some() {
        return;
    }
    let direction = direction.map(|d| d.trim().to_owned()).filter(|d| !d.is_empty());
    if let Some(d) = &direction
        && let Err(e) = s.paths.add_answer(DIRECTION_QUESTION, d, Some(job_id.to_owned()))
    {
        s.error = Some(format!("Your change could not be saved: {e}"));
        return;
    }
    s.prepare_failed.retain(|(id, _)| id != job_id);
    s.runs.push(Run { job_id: job_id.to_owned(), session: String::new(), status: "Starting".into() });
    let work = Work { client, paths: s.paths.clone(), model, id: job_id.to_owned(), handle, sessions: Default::default() };
    std::thread::spawn(move || {
        let result = run(&work, direction.as_deref());
        // The job was deleted while the assistant worked: its conversations go too.
        if work.paths.load_job(&work.id).is_err() {
            for session in work.sessions.borrow().iter() {
                let _ = work.client.delete_session(session);
            }
        }
        let id = work.id.clone();
        work.handle.update(move |s, _| finish(s, &id, result));
    });
}

fn finish(s: &mut State, job_id: &str, result: Result<(), String>) {
    s.runs.retain(|r| r.job_id != job_id);
    s.steps.retain(|(id, _)| id != job_id);
    let Ok(mut job) = s.paths.load_job(job_id) else {
        s.reload_jobs();
        return;
    };
    match result {
        Ok(()) => {
            job.status = "ready".into();
            job.history.push(HistoryEntry { date: store::today(), status: job.status.clone(), note: "CV and cover letter ready".into() });
            if let Err(e) = s.paths.save_job(&job) {
                s.error = Some(e);
            }
            s.direction = rune::TextEdit::default();
        }
        Err(e) => s.prepare_failed.push((job_id.to_owned(), e)),
    }
    s.reload_jobs();
    if s.selected.as_deref() == Some(job_id) {
        show(s, job_id);
    }
}

/// What one run needs on its thread.
struct Work {
    client: Client,
    paths: Paths,
    model: String,
    id: String,
    handle: AppHandle<State>,
    sessions: std::cell::RefCell<Vec<String>>,
}

impl Work {
    fn step(&self, text: &'static str) {
        let id = self.id.clone();
        self.handle.update(move |s, _| {
            s.steps.retain(|(job, _)| *job != id);
            s.steps.push((id.clone(), text));
            if let Some(run) = s.runs.iter_mut().find(|r| r.job_id == id) {
                run.status = text.to_owned();
            }
        });
    }

    /// A new conversation, recorded in the job's folder so it is deleted with the job.
    fn session(&self, title: &str) -> Result<String, String> {
        let session = self.client.create_session(&format!("{title} {}", self.id), &self.model, json!({ "jobID": self.id, "kind": "prepare" }))?;
        if let Err(e) = self.paths.add_session(&self.id, &session) {
            let _ = self.client.delete_session(&session);
            return Err(format!("The job is gone: {e}"));
        }
        self.sessions.borrow_mut().push(session.clone());
        let (id, sid) = (self.id.clone(), session.clone());
        self.handle.update(move |s, _| {
            if let Some(run) = s.runs.iter_mut().find(|r| r.job_id == id) {
                run.session = sid;
            }
        });
        Ok(session)
    }

    /// Sends one message and waits until the assistant has finished with it.
    fn ask(&self, session: &str, text: &str, skills: &[&str]) -> Result<(), String> {
        // Questions are asked by the conversation on screen.
        let (id, sid) = (self.id.clone(), session.to_owned());
        self.handle.update(move |s, _| {
            if let Some(run) = s.runs.iter_mut().find(|r| r.job_id == id) {
                run.session = sid;
            }
        });
        self.client.prompt_with(session, text, skills)?;
        self.client.wait(session)?;
        if self.client.outcome(session)? != "succeeded" {
            return Err("The assistant stopped before it finished. Please try again.".into());
        }
        Ok(())
    }

    /// Reads a document the writer wrote. One that does not parse is sent back once.
    fn read<T: DeserializeOwned>(&self, writer: &str, doc: Doc, skills: &[&str]) -> Result<T, String> {
        let path = self.paths.job_dir(&self.id).join(doc.file());
        match read_json(&path) {
            Ok(value) => Ok(value),
            Err(e) => {
                self.ask(writer, &format!("jobs/{}/{} is not usable: {e}. Write the file again, following the skill exactly.", self.id, doc.file()), skills)?;
                read_json(&path).map_err(|e| format!("Your {} could not be read ({e}). Please try again.", doc.name().to_lowercase()))
            }
        }
    }

    fn documents(&self, writer: &str) -> Result<(CvDoc, LetterDoc), String> {
        Ok((self.read(writer, Doc::Cv, WRITER)?, self.read(writer, Doc::Letter, LETTER)?))
    }

    /// The app's own checks, then a second reading by the model in a fresh conversation.
    fn check(&self, job: &Job, cv: &CvDoc, letter: &LetterDoc) -> Result<Vec<Found>, String> {
        let sources = Sources::load(&self.paths.data, &job.company, &job.title).map_err(|e| format!("Your CV or answers could not be read: {e}"))?;
        let own = voice_reference(&self.paths, job);
        let mut out = Vec::new();
        for (doc, claims) in [(Doc::Cv, cv.claims()), (Doc::Letter, letter.claims())] {
            out.extend(check_claims(&claims, &sources).into_iter().map(|finding| Found { doc, claim: true, finding }));
            out.extend(check_voice(&claims, &own).into_iter().map(|finding| Found { doc, claim: false, finding }));
        }

        let file = self.paths.job_dir(&self.id).join("verify.json");
        let _ = std::fs::remove_file(&file);
        let session = self.session("Check")?;
        self.ask(&session, &format!("Check the documents for the job in jobs/{}/.", self.id), &["ja-verify"])?;
        let verify: Verify = read_json(&file).map_err(|_| "The second reading of your documents did not finish. Please try again.".to_owned())?;
        for (doc, claims, items) in [(Doc::Cv, cv.claims(), verify.cv), (Doc::Letter, letter.claims(), verify.letter)] {
            for item in items {
                if let Some(path) = claim_path(&claims, &item.path, &item.text) {
                    out.push(Found { doc, claim: true, finding: Finding { path, text: item.text, problem: item.problem } });
                }
            }
        }
        Ok(out)
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Verify {
    cv: Vec<VerifyItem>,
    letter: Vec<VerifyItem>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct VerifyItem {
    path: String,
    text: String,
    problem: String,
}

fn run(w: &Work, direction: Option<&str>) -> Result<(), String> {
    let id = &w.id;
    let dir = w.paths.job_dir(id);
    let with_direction = |text: String| match direction {
        Some(d) => format!("{text} The person's direction: {d}"),
        None => text,
    };

    let writer = w.session("Prepare")?;
    if direction.is_none() || !dir.join("cv.json").exists() {
        w.step("Checking what to ask you");
        w.ask(&writer, &format!("Ask about the gaps for the job in jobs/{id}/."), &["ja-gaps"])?;
    }
    w.step("Writing your CV");
    w.ask(&writer, &with_direction(format!("Tailor the CV for the job in jobs/{id}/.")), WRITER)?;
    w.read::<CvDoc>(&writer, Doc::Cv, WRITER)?;
    w.step("Writing your cover letter");
    w.ask(&writer, &with_direction(format!("Write the cover letter for the job in jobs/{id}/.")), LETTER)?;
    w.read::<LetterDoc>(&writer, Doc::Letter, LETTER)?;

    w.step("Making it sound like you");
    let voice = w.session("Voice")?;
    w.ask(&voice, &format!("Do the voice pass on the documents for the job in jobs/{id}/."), &["ja-voice"])?;

    w.step("Checking every line against your CV");
    let job = job_names(&w.paths, id)?;
    let mut found = Vec::new();
    for round in 0..2 {
        let (cv, letter) = w.documents(&writer)?;
        found = w.check(&job, &cv, &letter)?;
        if found.is_empty() {
            break;
        }
        if round == 0 {
            w.ask(&writer, &fix_message(id, &found), &["ja-voice"])?;
        }
    }

    // What still cannot be backed up is taken out by the app itself.
    let mut left_out = Vec::new();
    for doc in [Doc::Cv, Doc::Letter] {
        let mut seen = HashSet::new();
        let bad: Vec<&Finding> = found.iter().filter(|f| f.claim && f.doc == doc).map(|f| &f.finding).filter(|f| seen.insert(f.path.clone())).collect();
        if bad.is_empty() {
            continue;
        }
        let file = dir.join(doc.file());
        let mut value: Value = read_json(&file)?;
        let paths: Vec<&str> = bad.iter().map(|f| f.path.as_str()).collect();
        remove_statements(&mut value, &paths).map_err(|part| {
            format!("Your {} names {part} that we could not match to your CV or answers. Check your CV on the Profile screen, then try again.", doc.name().to_lowercase())
        })?;
        write_json(&file, &value)?;
        left_out.extend(bad.iter().map(|f| LeftOut { document: doc.name().into(), text: f.text.clone(), problem: f.problem.clone() }));
    }
    write_json(&dir.join("left_out.json"), &left_out)?;
    let (cv, letter) = w.documents(&writer)?;
    let sources = Sources::load(&w.paths.data, &job.company, &job.title).map_err(|e| e.to_string())?;
    if !check_claims(&cv.claims(), &sources).is_empty() || !check_claims(&letter.claims(), &sources).is_empty() {
        return Err("Some lines still could not be matched to your CV or answers. Please try again.".into());
    }

    w.step("Making the PDFs");
    let profile = w.paths.load_profile();
    let cv_pdf = render_cv(&cv, paper(&profile)).map_err(|e| format!("Your CV could not be made into a PDF: {e}"))?;
    let letter_pdf = render_letter(&letter, &cv, &letter_date(), paper(&profile)).map_err(|e| format!("Your cover letter could not be made into a PDF: {e}"))?;
    std::fs::write(dir.join("cv.pdf"), cv_pdf.pdf).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("letter.pdf"), letter_pdf.pdf).map_err(|e| e.to_string())?;
    Ok(())
}

/// The job with its employer and role filled in from the score when the job has none yet.
fn job_names(paths: &Paths, id: &str) -> Result<Job, String> {
    let mut job = paths.load_job(id)?;
    if let Ok(score) = paths.load_score(id) {
        if job.company.is_empty() {
            job.company = score.company;
        }
        if job.title.is_empty() {
            job.title = score.title;
        }
    }
    Ok(job)
}

/// The person's own words: their CV as given, their answers, and the job's names.
fn voice_reference(paths: &Paths, job: &Job) -> String {
    let mut own = paths.load_cv();
    for answer in paths.load_answers() {
        own.push('\n');
        own.push_str(&answer.answer);
    }
    format!("{own}\n{}\n{}", job.title, job.company)
}

/// US Letter where the person looks for work in North America, A4 everywhere else.
fn paper(profile: &Profile) -> Paper {
    let north_america = profile.locations.iter().any(|l| {
        let l = l.to_lowercase();
        l.contains("united states") || l.contains("canada") || l.split(|c: char| !c.is_alphanumeric()).any(|w| w == "usa")
    });
    if north_america { Paper::Letter } else { Paper::A4 }
}

/// Today, written like "7 December 2026".
fn letter_date() -> String {
    chrono::Local::now().format("%-d %B %Y").to_string()
}

/// The path of the statement a second reading points at: its path as written (less a trailing
/// field name), else the statement with the same text. `None` when it is in neither document.
fn claim_path(claims: &[jsa_doc::Claim], path: &str, text: &str) -> Option<String> {
    let path = [".text", ".title", ".org", ".dates", ".sources"].iter().fold(path.trim(), |p, suffix| p.strip_suffix(suffix).unwrap_or(p));
    claims
        .iter()
        .find(|c| c.path == path)
        .or_else(|| claims.iter().find(|c| c.text.trim() == text.trim()))
        .map(|c| c.path.clone())
}

/// One message to the writer listing every problem, by document and statement.
fn fix_message(job_id: &str, found: &[Found]) -> String {
    let mut text = String::from(
        "These statements are not backed up by the person's CV or answers, or do not read like them. Fix each one: reword it to what its sources say, cite the right source, or remove the statement. Change nothing else.\n",
    );
    for doc in [Doc::Cv, Doc::Letter] {
        let items: Vec<&Finding> = found.iter().filter(|f| f.doc == doc).map(|f| &f.finding).collect();
        if items.is_empty() {
            continue;
        }
        text.push_str(&format!("\n{} (jobs/{job_id}/{}):\n", doc.name(), doc.file()));
        let mut paths: Vec<&str> = Vec::new();
        for f in &items {
            if !paths.contains(&f.path.as_str()) {
                paths.push(&f.path);
            }
        }
        for path in paths {
            text.push_str(&format!("- {path}\n"));
            for f in items.iter().filter(|f| f.path == path) {
                text.push_str(&format!("  \"{}\": {}\n", f.text, f.problem));
            }
        }
    }
    text
}

/// The shapes of statements that can be taken out. A name, an entry's title, organisation and
/// dates, and the letter's greeting and sign-off cannot.
const REMOVABLE: &[&str] = &["contact[#]", "summary[#]", "sections[#].entries[#].bullets[#]", "sections[#].lines[#]", "paragraphs[#][#]"];

/// Takes the statements at `paths` out of a document, then any paragraph or section left empty.
/// On a path that cannot be removed, returns what it points at, in words, and changes nothing.
fn remove_statements(doc: &mut Value, paths: &[&str]) -> Result<(), String> {
    let mut targets = Vec::new();
    for path in paths {
        let (shape, numbers) = shape(path);
        if !REMOVABLE.contains(&shape.as_str()) {
            return Err(match shape.as_str() {
                "name" => "your name".into(),
                "sections[#].entries[#]" => "a job or course heading".into(),
                _ => "a line".into(),
            });
        }
        targets.push((numbers, *path));
    }
    // From the back, so an earlier removal never moves a later one.
    targets.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in targets {
        let (parent, index) = locate(doc, path).ok_or_else(|| "a line".to_owned())?;
        parent.remove(index);
    }
    if let Some(paragraphs) = doc.get_mut("paragraphs").and_then(Value::as_array_mut) {
        paragraphs.retain(|p| p.as_array().is_none_or(|s| !s.is_empty()));
    }
    if let Some(sections) = doc.get_mut("sections").and_then(Value::as_array_mut) {
        let empty = |s: &Value, key: &str| s[key].as_array().is_none_or(Vec::is_empty);
        sections.retain(|s| !(empty(s, "entries") && empty(s, "lines")));
    }
    Ok(())
}

/// A path with each index written `#`, and its indices: `paragraphs[2][0]` is `paragraphs[#][#]`, [2, 0].
fn shape(path: &str) -> (String, Vec<usize>) {
    let mut shape = String::new();
    let mut numbers = Vec::new();
    let mut digits = String::new();
    for c in path.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() {
            numbers.push(digits.parse().unwrap_or(usize::MAX));
            digits.clear();
            shape.push('#');
        }
        shape.push(c);
    }
    (shape, numbers)
}

/// The array holding the statement at `path`, and its index there.
fn locate<'a>(doc: &'a mut Value, path: &str) -> Option<(&'a mut Vec<Value>, usize)> {
    let mut steps: Vec<Result<&str, usize>> = Vec::new();
    for part in path.split('.') {
        let (name, rest) = part.split_once('[').map_or((part, ""), |(n, r)| (n, r));
        steps.push(Ok(name));
        for index in rest.split('[') {
            steps.push(Err(index.trim_end_matches(']').parse().ok()?));
        }
    }
    let Some(Err(last)) = steps.pop() else { return None };
    let mut at = doc;
    for step in steps {
        at = match step {
            Ok(name) => at.get_mut(name)?,
            Err(i) => at.get_mut(i)?,
        };
    }
    let array = at.as_array_mut()?;
    (last < array.len()).then_some((array, last))
}

/// Shows the selected job's documents: renders its CV and letter into page images on a thread.
pub fn show(s: &mut State, job_id: &str) {
    if s.preview.as_ref().is_some_and(|p| p.job_id != job_id) {
        s.preview = None;
    }
    let dir = s.paths.job_dir(job_id);
    let Some(handle) = s.handle.clone() else { return };
    if !dir.join("cv.json").exists() || !dir.join("letter.json").exists() {
        s.preview = None;
        return;
    }
    let profile = s.paths.load_profile();
    let id = job_id.to_owned();
    std::thread::spawn(move || {
        let pages = |r: jsa_render::Rendered| r.pages.into_iter().map(|p| Pixels::from_rgba(p.width, p.height, p.rgba)).collect::<Vec<_>>();
        let preview = (|| -> Result<Preview, String> {
            let cv: CvDoc = read_json(&dir.join("cv.json"))?;
            let letter: LetterDoc = read_json(&dir.join("letter.json"))?;
            Ok(Preview {
                job_id: id.clone(),
                cv: pages(render_cv(&cv, paper(&profile))?),
                letter: pages(render_letter(&letter, &cv, &letter_date(), paper(&profile))?),
                left_out: read_json(&dir.join("left_out.json")).unwrap_or_default(),
            })
        })();
        handle.update(move |s, _| match preview {
            Ok(p) if s.selected.as_deref() == Some(p.job_id.as_str()) => s.preview = Some(p),
            Ok(_) => {}
            Err(e) => s.error = Some(format!("Your documents could not be shown: {e}")),
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_statements_by_path() {
        let mut cv = json!({
            "name": { "text": "Amara", "sources": ["cv:1"] },
            "contact": [{ "text": "Lagos", "sources": ["cv:2"] }],
            "summary": [{ "text": "One", "sources": [] }, { "text": "Two", "sources": [] }],
            "sections": [
                { "title": "Experience", "entries": [{ "title": "Teacher", "bullets": [{ "text": "a" }, { "text": "b" }, { "text": "c" }] }], "lines": [] },
                { "title": "Skills", "entries": [], "lines": [{ "text": "SQL" }] }
            ]
        });
        remove_statements(&mut cv, &["sections[0].entries[0].bullets[0]", "sections[0].entries[0].bullets[2]", "summary[1]", "sections[1].lines[0]"]).unwrap();
        assert_eq!(cv["sections"][0]["entries"][0]["bullets"], json!([{ "text": "b" }]));
        assert_eq!(cv["summary"], json!([{ "text": "One", "sources": [] }]));
        assert_eq!(cv["sections"].as_array().unwrap().len(), 1, "the emptied Skills section goes");

        let before = cv.clone();
        assert_eq!(remove_statements(&mut cv, &["summary[0]", "name"]), Err("your name".into()));
        assert_eq!(remove_statements(&mut cv, &["sections[0].entries[0]"]), Err("a job or course heading".into()));
        assert_eq!(cv, before, "nothing changes when one path cannot be removed");

        let mut letter = json!({ "greeting": "Dear Acme hiring team,", "paragraphs": [[{ "text": "x" }], [{ "text": "y" }, { "text": "z" }]] });
        remove_statements(&mut letter, &["paragraphs[0][0]", "paragraphs[1][1]"]).unwrap();
        assert_eq!(letter["paragraphs"], json!([[{ "text": "y" }]]), "the empty paragraph goes too");
        assert_eq!(remove_statements(&mut letter, &["greeting"]), Err("a line".into()));
        assert_eq!(remove_statements(&mut letter, &["paragraphs[5][0]"]), Err("a line".into()));
    }

    #[test]
    fn fix_message_groups_by_document_and_path() {
        let f = |doc, path: &str, text: &str, problem: &str| Found { doc, claim: true, finding: Finding { path: path.into(), text: text.into(), problem: problem.into() } };
        let found = [
            f(Doc::Letter, "paragraphs[0][1]", "I led a team.", "cv:10 does not say led."),
            f(Doc::Cv, "sections[0].entries[0].bullets[1]", "Led 14 teachers", "cv:10 says used by 14 teachers."),
            f(Doc::Cv, "summary[0]", "Ten years", "No source says ten."),
            f(Doc::Cv, "sections[0].entries[0].bullets[1]", "Led 14 teachers", "Uses \"led\", the person writes \"built\"."),
        ];
        let text = fix_message("j1", &found);
        let body = text.split_once('\n').unwrap().1;
        assert_eq!(
            body,
            "\nCV (jobs/j1/cv.json):\n\
             - sections[0].entries[0].bullets[1]\n  \"Led 14 teachers\": cv:10 says used by 14 teachers.\n  \"Led 14 teachers\": Uses \"led\", the person writes \"built\".\n\
             - summary[0]\n  \"Ten years\": No source says ten.\n\
             \nCover letter (jobs/j1/letter.json):\n\
             - paragraphs[0][1]\n  \"I led a team.\": cv:10 does not say led.\n"
        );
    }

    #[test]
    fn second_reading_paths() {
        let cv = CvDoc { summary: vec![jsa_doc::Sourced { text: "Maths teacher.".into(), sources: vec![] }], ..CvDoc::default() };
        let claims = cv.claims();
        assert_eq!(claim_path(&claims, "summary[0].text", "whatever").as_deref(), Some("summary[0]"));
        assert_eq!(claim_path(&claims, "summary[9]", " Maths teacher. ").as_deref(), Some("summary[0]"));
        assert_eq!(claim_path(&claims, "summary[9]", "Nothing like it"), None);
    }

    #[test]
    fn paper_follows_where_the_person_looks() {
        let profile = |l: &[&str]| Profile { locations: l.iter().map(|s| s.to_string()).collect(), ..Profile::default() };
        assert!(matches!(paper(&profile(&["Lagos", "London"])), Paper::A4));
        assert!(matches!(paper(&profile(&["Remote, USA"])), Paper::Letter));
        assert!(matches!(paper(&profile(&["Toronto, Canada"])), Paper::Letter));
        assert!(matches!(paper(&profile(&["Jerusalem"])), Paper::A4));
    }
}

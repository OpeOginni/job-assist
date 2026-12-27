//! Preparing an application: from a scored job to a tailored CV and cover letter, with every line
//! checked against what the person gave, then turned into PDFs (DECISIONS.md, sections 4 and 9).
//! Runs on a thread like scoring does; each step shows as the job's status text.
//!
//! The writer works on the files in the job's folder. Until every check has passed, those files
//! are not the person's documents: a run that fails puts back the ones the last good run left.

use std::collections::HashSet;
use std::path::Path;

use jsa_checks::{Finding, Sources, check_claims, check_voice};
use jsa_doc::{Claim, CvDoc, LetterDoc, Sourced};
use jsa_render::{Paper, render_cv, render_letter};
use rune::{AppHandle, Pixels, TextEdit};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::opencode::{Client, ModelRef};
use crate::paths::Paths;
use crate::state::{Run, State};
use crate::store::{
    self, HistoryEntry, Job, Profile, Status, read_json, replace_file, write_json_in_place,
};

/// The question a typed direction is saved under, so a fact stated in it can be cited.
pub const DIRECTION_QUESTION: &str = "Your direction for this application";

const WRITER: &[&str] = &["ja-tailor-cv", "ja-voice"];
const LETTER: &[&str] = &["ja-cover-letter", "ja-voice"];

/// What a good run leaves in the job's folder, besides the PDFs. A failed run puts these and
/// the PDFs back as they were.
const OUTPUT: &[&str] = &["cv.json", "letter.json", "left_out.json", "documents.json"];

/// The steps of preparing, in order, as the job shows them while it works.
pub const STEPS: &[&str] = &[
    "Checking what to ask you",
    "Writing your CV",
    "Writing your cover letter",
    "Checking every line against your CV",
    "Making the PDFs",
];

/// The documents of the job on screen, as page images, and what was left out of them.
pub struct Preview {
    pub job_id: String,
    /// When the files the pages came from last changed, so an unchanged job is not laid out again.
    stamp: Vec<Option<std::time::SystemTime>>,
    pub cv: Vec<Pixels>,
    pub letter: Vec<Pixels>,
    pub left_out: Vec<LeftOut>,
    /// The documents the pages show, for correcting a line by hand.
    pub cv_doc: CvDoc,
    pub letter_doc: LetterDoc,
    /// Characters no font has, which print as empty boxes.
    pub no_font: Vec<String>,
}

/// The CV or letter open for correcting by hand, and the line being changed.
pub struct LineEdit {
    pub job_id: String,
    /// The line being changed: in the letter or the CV, its path, and the new words.
    pub open: Option<(bool, String, TextEdit)>,
    /// Why the last change was refused, in plain words.
    pub problems: Vec<String>,
}

/// What a job shows while a line corrected by hand is saved. It holds the job's run, so
/// preparing or filling a form cannot start meanwhile.
pub const SAVING_LINE: &str = "Saving your change";

/// Why preparing a job did not finish, and the direction it was given, for "Try again".
#[derive(Clone, Debug, PartialEq)]
pub struct Failed {
    pub problem: String,
    pub direction: Option<String>,
}

/// A statement the app took out because nothing the person gave backs it up.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LeftOut {
    pub document: String,
    pub text: String,
    pub problem: String,
}

/// How the PDFs were made (`documents.json`), so the pages on screen match them exactly.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Made {
    /// "a4" or "letter".
    paper: String,
    date: String,
    /// The PDFs' file names, which go to the employer. Documents made before these were kept
    /// are `cv.pdf` and `letter.pdf`.
    #[serde(default = "old_cv_pdf")]
    cv_pdf: String,
    #[serde(default = "old_letter_pdf")]
    letter_pdf: String,
}

fn old_cv_pdf() -> String {
    "cv.pdf".into()
}

fn old_letter_pdf() -> String {
    "letter.pdf".into()
}

impl Made {
    fn now(profile: &Profile, cv: &CvDoc) -> Made {
        let paper = if matches!(paper(profile), Paper::Letter) {
            "letter"
        } else {
            "a4"
        };
        let (cv_pdf, letter_pdf) = pdf_names(&cv.name.text);
        Made {
            paper: paper.into(),
            date: letter_date(),
            cv_pdf,
            letter_pdf,
        }
    }

    fn paper(&self) -> Paper {
        if self.paper == "letter" {
            Paper::Letter
        } else {
            Paper::A4
        }
    }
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
    // What was sent stays as it was sent, from the Jobs screen and the chat alike.
    if crate::apply::already_sent(&s.paths, job_id) {
        s.error = Some(
            "This application was already sent, so its CV and cover letter stay as they were sent."
                .into(),
        );
        return;
    }
    let (Some(client), Some(handle), Some(model)) = (s.client(), s.handle.clone(), s.model.clone())
    else {
        s.error = Some(crate::state::not_ready(s));
        return;
    };
    if s.run_for(job_id).is_some() {
        return;
    }
    let direction = direction
        .map(|d| d.trim().to_owned())
        .filter(|d| !d.is_empty());
    if let Some(d) = &direction
        && let Err(e) = s
            .paths
            .add_answer(DIRECTION_QUESTION, d, Some(job_id.to_owned()))
    {
        s.error = Some(format!("Your change could not be saved: {e}"));
        return;
    }
    // A fill waiting for its turn was started with the documents as they were.
    crate::apply::withdraw(s, job_id);
    let job = s.per_job_mut(job_id);
    job.prepare_failed = None;
    job.run = Some(Run::new("Starting"));
    let work = Work {
        client,
        paths: s.paths.clone(),
        model,
        id: job_id.to_owned(),
        handle,
        sessions: Default::default(),
    };
    std::thread::spawn(move || {
        let result = run(&work, direction.as_deref());
        // Nothing picks these conversations up again.
        for session in work.sessions.borrow().iter() {
            let _ = work.client.delete_session(session);
        }
        let id = work.id.clone();
        work.handle
            .update(move |s, _| finish(s, &id, direction, result));
    });
}

fn finish(s: &mut State, job_id: &str, direction: Option<String>, result: Result<(), String>) {
    if s.paths.load_job(job_id).is_err() {
        s.per_job.remove(job_id);
        s.reload_jobs();
        return;
    }
    let job = s.per_job_mut(job_id);
    job.run = None;
    job.step = None;
    match result {
        Ok(()) => {
            let saved = s.paths.update_job(job_id, |job| {
                job.status = Status::Ready;
                job.history.push(HistoryEntry {
                    date: store::today(),
                    status: job.status.as_str().into(),
                    note: "CV and cover letter ready".into(),
                });
            });
            if let Err(e) = saved {
                s.error = Some(e);
            }
            forget_form(s, job_id);
            // The "Change something" box holds the selected job's draft only.
            if s.selected.as_deref() == Some(job_id) {
                s.direction = rune::TextEdit::default();
            }
        }
        Err(problem) => s.per_job_mut(job_id).prepare_failed = Some(Failed { problem, direction }),
    }
    s.reload_jobs();
    if s.selected.as_deref() == Some(job_id) {
        // Shows the new documents, or the ones put back, or none when there are none.
        show(s, job_id);
    }
}

/// A form filled with the old documents is filled again before it is sent: its record goes, and
/// the conversation that filled it.
fn forget_form(s: &mut State, job_id: &str) {
    let mut session = String::new();
    let _ = s.paths.update_job(job_id, |job| {
        session = std::mem::take(&mut job.apply_session)
    });
    if let (false, Some(client)) = (session.is_empty(), s.client()) {
        std::thread::spawn(move || {
            let _ = client.delete_session(&session);
        });
    }
    let dir = s.paths.job_dir(job_id);
    let _ = std::fs::remove_file(dir.join("application.json"));
    let _ = std::fs::remove_file(dir.join("application.png"));
    s.per_job_mut(job_id).apply_failed = None;
    if s.selected.as_deref() == Some(job_id) {
        crate::apply::show(s, job_id);
    }
}

/// What one run needs on its thread.
struct Work {
    client: Client,
    paths: Paths,
    model: ModelRef,
    id: String,
    handle: AppHandle<State>,
    sessions: std::cell::RefCell<Vec<String>>,
}

impl Work {
    fn dir(&self) -> std::path::PathBuf {
        self.paths.job_dir(&self.id)
    }

    fn step(&self, text: &'static str) {
        let id = self.id.clone();
        self.handle.update(move |s, _| {
            if let Some(job) = s.per_job.get_mut(&id) {
                job.step = Some(text);
            }
            s.update_run(&id, |run| run.status = text.to_owned());
        });
    }

    /// A new conversation, deleted when the run ends.
    fn session(&self, title: &str) -> Result<String, String> {
        let session = self.client.create_session(
            &format!("{title} {}", self.id),
            &self.model,
            json!({ "jobID": self.id, "kind": "prepare" }),
        )?;
        self.sessions.borrow_mut().push(session.clone());
        Ok(session)
    }

    /// Sends one message and waits until the assistant has finished with it.
    fn ask(&self, session: &str, text: &str, skills: &[&str]) -> Result<(), String> {
        // Questions are asked by the conversation on screen.
        let (id, sid) = (self.id.clone(), session.to_owned());
        self.handle
            .update(move |s, _| s.update_run(&id, |run| run.session = sid));
        self.client.prompt_with(session, text, skills)?;
        self.client.wait(session)?;
        self.client.finished(session)
    }

    /// Reads a document the writer wrote. One that does not parse is sent back once.
    fn read<T: DeserializeOwned>(
        &self,
        writer: &str,
        doc: Doc,
        skills: &[&str],
    ) -> Result<T, String> {
        let path = self.dir().join(doc.file());
        match read_json(&path) {
            Ok(value) => Ok(value),
            Err(e) => {
                self.ask(writer, &format!("jobs/{}/{} is not usable: {e}. Write the file again, following the skill exactly.", self.id, doc.file()), skills)?;
                read_json(&path).map_err(|e| {
                    eprintln!("{}: {e}", path.display());
                    format!(
                        "Your {} came out unreadable. Please try again.",
                        doc.name().to_lowercase()
                    )
                })
            }
        }
    }

    fn documents(&self, writer: &str) -> Result<(CvDoc, LetterDoc), String> {
        let (cv, letter) = (
            self.read(writer, Doc::Cv, WRITER)?,
            self.read(writer, Doc::Letter, LETTER)?,
        );
        complete(&cv, &letter)?;
        Ok((cv, letter))
    }

    /// The app's own checks, then a second reading by the model in a fresh conversation.
    fn check(&self, job: &Job, cv: &CvDoc, letter: &LetterDoc) -> Result<Vec<Found>, String> {
        let sources = sources(&self.paths, job)
            .map_err(|e| format!("Your CV or answers could not be read: {e}"))?;
        let own = voice_reference(&self.paths, job);
        let mut out = Vec::new();
        for (doc, claims) in [(Doc::Cv, cv.claims()), (Doc::Letter, letter.claims())] {
            out.extend(
                check_claims(&claims, &sources)
                    .into_iter()
                    .map(|finding| Found {
                        doc,
                        claim: true,
                        finding,
                    }),
            );
            out.extend(check_voice(&claims, &own).into_iter().map(|finding| Found {
                doc,
                claim: false,
                finding,
            }));
        }

        let file = self.dir().join("verify.json");
        let _ = std::fs::remove_file(&file);
        let session = self.session("Check")?;
        self.ask(
            &session,
            &format!("Check the documents for the job in jobs/{}/.", self.id),
            &["ja-verify"],
        )?;
        let verify: Verify = read_json(&file).map_err(|_| {
            "The second reading of your documents did not finish. Please try again.".to_owned()
        })?;
        out.extend(second_reading(cv, letter, verify)?);
        Ok(out)
    }
}

/// What `ja-verify` writes. Both lists must be there and nothing else, so a file written in
/// another shape fails instead of passing as "no problems".
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Verify {
    cv: Vec<VerifyItem>,
    letter: Vec<VerifyItem>,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
struct VerifyItem {
    path: String,
    text: String,
    problem: String,
}

/// The second reading's findings, each tied to a statement of its document. One that points at
/// no statement fails the whole check: a problem must never be dropped unseen.
fn second_reading(cv: &CvDoc, letter: &LetterDoc, verify: Verify) -> Result<Vec<Found>, String> {
    let mut out = Vec::new();
    for (doc, claims, items) in [
        (Doc::Cv, cv.claims(), verify.cv),
        (Doc::Letter, letter.claims(), verify.letter),
    ] {
        for item in items {
            let Some(claim) = claim_for(&claims, &item.path, &item.text) else {
                return Err(format!(
                    "The second reading of your {} pointed at a line we could not find ({:?}). Please try again.",
                    doc.name().to_lowercase(),
                    item.path
                ));
            };
            out.push(Found {
                doc,
                claim: true,
                finding: Finding {
                    path: claim.path.clone(),
                    text: claim.text.clone(),
                    problem: item.problem,
                },
            });
        }
    }
    Ok(out)
}

/// A CV with a name and something under it, and a letter with something to say.
fn complete(cv: &CvDoc, letter: &LetterDoc) -> Result<(), String> {
    let said = |s: &Sourced| !s.text.trim().is_empty();
    if cv.name.text.trim().is_empty() {
        return Err("Your CV came out without your name. Please try again.".into());
    }
    let content = cv.sections.iter().any(|section| {
        section.lines.iter().any(said)
            || section.entries.iter().any(|e| {
                !e.title.trim().is_empty() || !e.org.trim().is_empty() || e.bullets.iter().any(said)
            })
    });
    if !content {
        return Err("Your CV came out with nothing under your name. Please try again.".into());
    }
    if !letter.paragraphs.iter().flatten().any(said) {
        return Err("Your cover letter came out with nothing in it. Please try again.".into());
    }
    Ok(())
}

/// A wording problem that must never reach a PDF: a hidden character, a leftover placeholder,
/// or a chat assistant's words. Matched on `check_voice`'s wording; a test holds the two together.
fn hard(f: &Finding) -> bool {
    [
        "hidden or zero-width character",
        "leftover placeholder",
        "chat-assistant wording",
    ]
    .iter()
    .any(|p| f.problem.contains(p))
}

/// The output files as they were before a run, put back when the run fails.
#[derive(Serialize, Deserialize)]
struct Snapshot(Vec<(String, Option<Vec<u8>>)>);

/// The [`Snapshot`] of a run still working, kept in its job's folder until the run ends. One there
/// at start belongs to a run the app did not live to finish.
const UNFINISHED: &str = ".before-prepare.json";

impl Snapshot {
    fn take(dir: &Path) -> Snapshot {
        let files = OUTPUT.iter().map(|f| f.to_string()).chain(our_pdfs(dir));
        Snapshot(
            files
                .map(|f| (f.clone(), std::fs::read(dir.join(&f)).ok()))
                .collect(),
        )
    }

    /// Puts every file back, or removes it when there was none, and removes PDFs the run made
    /// under new names. Nothing when the job is gone.
    fn restore(&self, dir: &Path) {
        if !dir.join("job.json").is_file() {
            return;
        }
        for pdf in our_pdfs(dir) {
            if !self.0.iter().any(|(f, _)| *f == pdf) {
                let _ = std::fs::remove_file(dir.join(pdf));
            }
        }
        for (file, bytes) in &self.0 {
            let path = dir.join(file);
            match bytes {
                Some(bytes) => drop(replace_file(&path, bytes)),
                None => drop(std::fs::remove_file(&path)),
            }
        }
    }
}

fn run(w: &Work, direction: Option<&str>) -> Result<(), String> {
    let dir = w.dir();
    let before = Snapshot::take(&dir);
    // On disk too: the writer changes the files in place, and the app may quit before the end.
    write_json_in_place(&dir.join(UNFINISHED), &before).map_err(|e| {
        format!("Your documents could not be set aside before writing them again: {e}")
    })?;
    let result = prepare(w, direction);
    if result.is_err() {
        before.restore(&dir);
    }
    let _ = std::fs::remove_file(dir.join(UNFINISHED));
    result
}

/// On start: puts back the documents of every run the app did not live to finish, so files the
/// writer left half done never show beside the PDFs they do not match.
pub fn undo_unfinished(paths: &Paths) {
    for (job, _) in paths.load_jobs() {
        let dir = paths.job_dir(&job.id);
        let file = dir.join(UNFINISHED);
        if let Ok(before) = read_json::<Snapshot>(&file) {
            before.restore(&dir);
        }
        let _ = std::fs::remove_file(file);
    }
}

fn prepare(w: &Work, direction: Option<&str>) -> Result<(), String> {
    let id = &w.id;
    let dir = w.dir();
    let with_direction = |text: String| match direction {
        Some(d) => format!("{text} The person's direction: {d}"),
        None => text,
    };

    let writer = w.session("Prepare")?;
    if direction.is_none() || !dir.join("cv.json").exists() {
        w.step("Checking what to ask you");
        w.ask(
            &writer,
            &format!("Ask about the gaps for the job in jobs/{id}/."),
            &["ja-gaps"],
        )?;
    }
    w.step("Writing your CV");
    w.ask(
        &writer,
        &with_direction(format!("Tailor the CV for the job in jobs/{id}/.")),
        WRITER,
    )?;
    w.read::<CvDoc>(&writer, Doc::Cv, WRITER)?;
    w.step("Writing your cover letter");
    w.ask(
        &writer,
        &with_direction(format!("Write the cover letter for the job in jobs/{id}/.")),
        LETTER,
    )?;
    w.documents(&writer)?;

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

    // What still cannot be backed up, or must never be printed, is taken out by the app itself.
    let left_out = take_out(&dir, &found)?;
    // Straight from the files: the writer is not asked again after the checks.
    let cv: CvDoc = read_json(&dir.join("cv.json"))?;
    let letter: LetterDoc = read_json(&dir.join("letter.json"))?;
    complete(&cv, &letter)?;
    let sources = sources(&w.paths, &job).map_err(|e| e.to_string())?;
    final_check(&cv, &letter, &sources, &voice_reference(&w.paths, &job))?;

    w.step("Making the PDFs");
    write_json_in_place(&dir.join("left_out.json"), &left_out)?;
    make_pdfs(&dir, &cv, &letter, &Made::now(&w.paths.load_profile(), &cv))
}

/// Makes the two PDFs and records how, then removes the PDFs an earlier make left under other
/// names.
fn make_pdfs(dir: &Path, cv: &CvDoc, letter: &LetterDoc, made: &Made) -> Result<(), String> {
    let cv_pdf = render_cv(cv, made.paper())
        .map_err(|e| format!("Your CV could not be made into a PDF: {e}"))?;
    let letter_pdf = render_letter(letter, cv, &made.date, made.paper())
        .map_err(|e| format!("Your cover letter could not be made into a PDF: {e}"))?;
    replace_file(&dir.join(&made.cv_pdf), &cv_pdf.pdf)?;
    replace_file(&dir.join(&made.letter_pdf), &letter_pdf.pdf)?;
    write_json_in_place(&dir.join("documents.json"), made)?;
    for old in our_pdfs(dir) {
        if old != made.cv_pdf && old != made.letter_pdf {
            let _ = std::fs::remove_file(dir.join(old));
        }
    }
    Ok(())
}

/// The PDFs' names: "Amara Okafor CV.pdf" and "Amara Okafor Cover Letter.pdf", with only the
/// characters a file name may hold on every system.
fn pdf_names(name: &str) -> (String, String) {
    let kept: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '\'' | '.') {
                c
            } else {
                ' '
            }
        })
        .take(60)
        .collect();
    let name = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.trim_matches('.');
    if name.is_empty() {
        ("CV.pdf".into(), "Cover Letter.pdf".into())
    } else {
        (format!("{name} CV.pdf"), format!("{name} Cover Letter.pdf"))
    }
}

/// The PDFs in the folder that the app made: named for the person, or the older fixed names.
fn our_pdfs(dir: &Path) -> Vec<String> {
    let names = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok());
    names
        .filter(|n| {
            ["cv.pdf", "letter.pdf", "CV.pdf", "Cover Letter.pdf"].contains(&n.as_str())
                || n.ends_with(" CV.pdf")
                || n.ends_with(" Cover Letter.pdf")
        })
        .collect()
}

/// The job's CV and letter PDFs: as `documents.json` names them, else `cv.pdf` and `letter.pdf`.
/// A name that is not a plain PDF file name in the job's folder counts as none.
pub fn pdfs(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let made: Option<Made> = read_json(&dir.join("documents.json")).ok();
    let (cv, letter) = made.map_or_else(
        || (old_cv_pdf(), old_letter_pdf()),
        |m| (m.cv_pdf, m.letter_pdf),
    );
    let cv = Some(cv).filter(|n| plain_pdf(n)).unwrap_or_else(old_cv_pdf);
    let letter = Some(letter)
        .filter(|n| plain_pdf(n))
        .unwrap_or_else(old_letter_pdf);
    (dir.join(cv), dir.join(letter))
}

/// A single file name ending in `.pdf`: no folder, no `..`, nothing that leads out of the folder.
fn plain_pdf(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    let one = matches!(
        (parts.next(), parts.next()),
        (Some(std::path::Component::Normal(n)), None) if n == name
    );
    one && name.ends_with(".pdf") && !name.contains(['/', '\\', ':'])
}

/// Takes out of the files every statement with a claim problem or a hard wording problem, and
/// returns what was taken out.
fn take_out(dir: &Path, found: &[Found]) -> Result<Vec<LeftOut>, String> {
    let mut left_out = Vec::new();
    for doc in [Doc::Cv, Doc::Letter] {
        let mut seen = HashSet::new();
        let bad: Vec<&Finding> = found
            .iter()
            .filter(|f| f.doc == doc && (f.claim || hard(&f.finding)))
            .map(|f| &f.finding)
            .filter(|f| seen.insert(f.path.clone()))
            .collect();
        if bad.is_empty() {
            continue;
        }
        let file = dir.join(doc.file());
        let mut value: Value = read_json(&file)?;
        let paths: Vec<&str> = bad.iter().map(|f| f.path.as_str()).collect();
        remove_statements(&mut value, &paths).map_err(|part| {
            format!(
                "Your {} has {part} that we could not match to your CV or answers, or that holds text that is not yours. Check your CV on the Profile screen, then try again.",
                doc.name().to_lowercase()
            )
        })?;
        write_json_in_place(&file, &value)?;
        left_out.extend(bad.iter().map(|f| LeftOut {
            document: doc.name().into(),
            text: f.text.clone(),
            problem: f.problem.clone(),
        }));
    }
    Ok(left_out)
}

/// The last gate before the PDFs: every statement traced, and no placeholder, hidden character
/// or chat-assistant text left anywhere.
fn final_check(cv: &CvDoc, letter: &LetterDoc, sources: &Sources, own: &str) -> Result<(), String> {
    for claims in [cv.claims(), letter.claims()] {
        if !check_claims(&claims, sources).is_empty() {
            return Err(
                "Some lines still could not be matched to your CV or answers. Please try again."
                    .into(),
            );
        }
        if let Some(f) = check_voice(&claims, own).into_iter().find(hard) {
            return Err(format!(
                "\u{201C}{}\u{201D} still has text that cannot go into a PDF: {} Please try again.",
                f.text, f.problem
            ));
        }
    }
    Ok(())
}

/// The job with its employer and role filled in from the score when the job has none yet.
/// What the app's checks hold a job's documents to: the person's CV and answers, and the job's
/// names and posting.
fn sources(paths: &Paths, job: &Job) -> std::io::Result<Sources> {
    let mut sources = Sources::load(&paths.data, &job.company, &job.title)?;
    sources.job_posting = match job.description.trim() {
        "" => std::fs::read_to_string(paths.job_dir(&job.id).join("Job posting.txt"))
            .unwrap_or_default(),
        text => text.to_owned(),
    };
    Ok(sources)
}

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
        let l = l.to_lowercase().replace('.', "");
        let words: Vec<&str> = l
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        words.iter().any(|w| matches!(*w, "us" | "usa" | "canada"))
            || words.windows(2).any(|w| w == ["united", "states"])
    });
    if north_america {
        Paper::Letter
    } else {
        Paper::A4
    }
}

/// Today, written like "7 December 2026".
fn letter_date() -> String {
    chrono::Local::now().format("%-d %B %Y").to_string()
}

/// A second reading's path in the shape the documents use: `cv.` or `letter.` taken off, a
/// field of a statement (`.text`, `.sources[0]`, an entry's `.org`) taken off, and a letter's
/// `paragraphs[1].sentences[2]` written `paragraphs[1][2]`.
fn normalize_path(path: &str) -> String {
    let mut p = path.trim().trim_start_matches("$.").to_owned();
    for prefix in ["cv.", "letter.", "cover_letter.", "coverLetter."] {
        if let Some(rest) = p.strip_prefix(prefix) {
            p = rest.to_owned();
        }
    }
    const FIELDS: &[&str] = &[
        "text",
        "sources",
        "source",
        "title",
        "org",
        "organization",
        "organisation",
        "company",
        "dates",
        "date",
    ];
    while let Some((head, last)) = p.rsplit_once('.') {
        let name = last.split('[').next().unwrap_or_default();
        if !FIELDS.contains(&name) {
            break;
        }
        p = head.to_owned();
    }
    if let Some(rest) = p.strip_prefix("paragraph[") {
        p = format!("paragraphs[{rest}");
    }
    if p.starts_with("paragraphs[") {
        for inner in [".sentences[", ".sentence[", ".statements[", ".claims["] {
            p = p.replace(inner, "[");
        }
    }
    p
}

/// The statement a second reading points at: its path, normalized, else the statement with the
/// same text. `None` when it is in neither form.
fn claim_for<'a>(claims: &'a [Claim], path: &str, text: &str) -> Option<&'a Claim> {
    let path = normalize_path(path);
    claims.iter().find(|c| c.path == path).or_else(|| {
        (!text.trim().is_empty())
            .then(|| claims.iter().find(|c| c.text.trim() == text.trim()))
            .flatten()
    })
}

/// One message to the writer listing every problem, by document and statement.
fn fix_message(job_id: &str, found: &[Found]) -> String {
    let mut text = String::from(
        "These statements are not backed up by the person's CV or answers, or do not read like them. Fix each one: reword it to what its sources say, cite the right source, or remove the statement. Change nothing else.\n",
    );
    for doc in [Doc::Cv, Doc::Letter] {
        let items: Vec<&Finding> = found
            .iter()
            .filter(|f| f.doc == doc)
            .map(|f| &f.finding)
            .collect();
        if items.is_empty() {
            continue;
        }
        text.push_str(&format!(
            "\n{} (jobs/{job_id}/{}):\n",
            doc.name(),
            doc.file()
        ));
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
/// dates, and the letter's greeting and sign-off cannot. A section's title is emptied rather than
/// removed: what is under it was checked on its own.
const REMOVABLE: &[&str] = &[
    "contact[#]",
    "summary[#]",
    "sections[#].entries[#].bullets[#]",
    "sections[#].lines[#]",
    "sections[#].title",
    "paragraphs[#][#]",
];

/// Takes the statements at `paths` out of a document, then any paragraph or section left empty.
/// On a path that cannot be removed, returns what it points at, in words, and changes nothing.
fn remove_statements(doc: &mut Value, paths: &[&str]) -> Result<(), String> {
    let (mut targets, mut titles) = (Vec::new(), Vec::new());
    for path in paths {
        let (shape, numbers) = shape(path);
        if !REMOVABLE.contains(&shape.as_str()) {
            return Err(match shape.as_str() {
                "name" => "your name".into(),
                "sections[#].entries[#]" => "a job or course heading".into(),
                _ => "a line".into(),
            });
        }
        if shape == "sections[#].title" {
            titles.push(numbers[0]);
        } else {
            targets.push((numbers, *path));
        }
    }
    for i in titles {
        if let Some(section) = doc.pointer_mut(&format!("/sections/{i}")) {
            section["title"] = Value::String(String::new());
        }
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
    let Some(Err(last)) = steps.pop() else {
        return None;
    };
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

/// Whether the job has documents that passed every check: both files and both PDFs. Whatever
/// status the person gives the job afterwards, these stay.
pub fn has_documents(dir: &Path) -> bool {
    let (cv, letter) = pdfs(dir);
    dir.join("cv.json").is_file()
        && dir.join("letter.json").is_file()
        && cv.is_file()
        && letter.is_file()
}

/// Shows the selected job's documents: renders its CV and letter into page images on a thread,
/// with the paper and date the PDFs were made with. Not while the job is being prepared, when
/// its files are not yet checked. The last render is kept, and used again while its job's files
/// are unchanged.
pub fn show(s: &mut State, job_id: &str) {
    s.preview_gen += 1;
    let generation = s.preview_gen;
    s.preview_error = None;
    if s.run_for(job_id).is_some() {
        return;
    }
    let dir = s.paths.job_dir(job_id);
    if !has_documents(&dir) {
        s.preview.take_if(|p| p.job_id == job_id);
        return;
    }
    let stamp: Vec<_> = ["cv.json", "letter.json", "documents.json", "left_out.json"]
        .iter()
        .map(|f| dir.join(f).metadata().and_then(|m| m.modified()).ok())
        .collect();
    if s.preview
        .as_ref()
        .is_some_and(|p| p.job_id == job_id && p.stamp == stamp)
    {
        return;
    }
    let Some(handle) = s.handle.clone() else {
        return;
    };
    let profile = s.paths.load_profile();
    let id = job_id.to_owned();
    std::thread::spawn(move || {
        let preview = (|| -> Result<Preview, String> {
            let cv: CvDoc = read_json(&dir.join("cv.json"))?;
            let letter: LetterDoc = read_json(&dir.join("letter.json"))?;
            // Documents made before `documents.json` was kept: as they would be made today.
            let made: Made =
                read_json(&dir.join("documents.json")).unwrap_or_else(|_| Made::now(&profile, &cv));
            let left_out = read_json(&dir.join("left_out.json")).unwrap_or_default();
            Ok(Preview {
                stamp,
                ..lay_out(&id, cv, letter, &made.paper, &made.date, left_out)?
            })
        })();
        handle.update(move |s, _| {
            // A later request for this job, or another job selected meanwhile, wins.
            if s.preview_gen != generation || s.selected.as_deref() != Some(id.as_str()) {
                return;
            }
            match preview {
                Ok(p) => s.preview = Some(p),
                Err(e) => {
                    eprintln!("{id}: documents not shown: {e}");
                    s.preview = None;
                    s.preview_error = Some((
                        id,
                        "Your CV and letter could not be shown. Prepare the application again."
                            .into(),
                    ));
                }
            }
        });
    });
}

/// The pages of a job's CV and letter on `paper` ("a4" or "letter"), and the characters no font has.
pub fn lay_out(
    job_id: &str,
    cv: CvDoc,
    letter: LetterDoc,
    paper: &str,
    date: &str,
    left_out: Vec<LeftOut>,
) -> Result<Preview, String> {
    let made = Made {
        paper: paper.into(),
        date: date.into(),
        cv_pdf: String::new(),
        letter_pdf: String::new(),
    };
    let (cv_pages, letter_pages) = (
        render_cv(&cv, made.paper())?,
        render_letter(&letter, &cv, date, made.paper())?,
    );
    let mut no_font = Vec::new();
    for warning in cv_pages.warnings.iter().chain(&letter_pages.warnings) {
        eprintln!("{job_id}: {warning}");
        // "no font has "X", so it prints as an empty box"
        if let Some(c) = warning
            .strip_prefix("no font has \"")
            .and_then(|w| w.split('"').next())
            && !no_font.iter().any(|x| x == c)
        {
            no_font.push(c.to_owned());
        }
    }
    let pages = |r: jsa_render::Rendered| {
        r.pages
            .into_iter()
            .map(|p| Pixels::from_rgba(p.width, p.height, p.rgba))
            .collect::<Vec<_>>()
    };
    Ok(Preview {
        job_id: job_id.to_owned(),
        stamp: Vec::new(),
        cv: pages(cv_pages),
        letter: pages(letter_pages),
        left_out,
        cv_doc: cv,
        letter_doc: letter,
        no_font,
    })
}

// ---- Correcting a line by hand -------------------------------------------------------------------

/// The statements a person can correct by hand: their name, each contact, summary, bullet and
/// skills line, and each sentence, greeting and closing of the letter. A job's heading is not:
/// its title, employer and dates come from the CV together.
pub fn editable(claim: &Claim) -> bool {
    let (shape, _) = shape(&claim.path);
    REMOVABLE.contains(&shape.as_str()) || ["name", "greeting", "closing"].contains(&shape.as_str())
}

/// Saves the line being changed; an empty line is taken out. The app's own checks run on it
/// first and a line they refuse is not saved. Then the PDFs are made again. No assistant runs.
pub fn save_line(s: &mut State) {
    let Some(edit) = s.line_edit.as_ref() else {
        return;
    };
    let Some((letter, path, text)) = edit
        .open
        .as_ref()
        .map(|(l, p, t)| (*l, p.clone(), t.text.trim().to_owned()))
    else {
        return;
    };
    let job_id = edit.job_id.clone();
    let refused = if crate::apply::already_sent(&s.paths, &job_id) {
        Some(
            "This application was already sent, so its CV and cover letter stay as they were sent."
                .to_owned(),
        )
    } else {
        s.run_for(&job_id)
            .map(|_| "The assistant is working on this job. Wait until it is done.".to_owned())
    };
    let result = match refused {
        Some(why) => Err(vec![why]),
        None => changed(&s.paths, &job_id, letter, &path, &text),
    };
    let Some(edit) = s.line_edit.as_mut() else {
        return;
    };
    let (cv, letter_doc) = match result {
        Ok(docs) => docs,
        Err(problems) => {
            edit.problems = problems;
            return;
        }
    };
    edit.problems.clear();
    crate::apply::withdraw(s, &job_id);
    s.per_job_mut(&job_id).run = Some(Run::new(SAVING_LINE));
    let (dir, profile) = (s.paths.job_dir(&job_id), s.paths.load_profile());
    let work = move || {
        let before = Snapshot::take(&dir);
        // The letter keeps its date; the files follow the name.
        let made = read_json::<Made>(&dir.join("documents.json")).map(|m| {
            let (cv_pdf, letter_pdf) = pdf_names(&cv.name.text);
            Made {
                cv_pdf,
                letter_pdf,
                ..m
            }
        });
        let result = write_json_in_place(&dir.join("cv.json"), &cv)
            .and_then(|_| write_json_in_place(&dir.join("letter.json"), &letter_doc))
            .and_then(|_| {
                make_pdfs(
                    &dir,
                    &cv,
                    &letter_doc,
                    &made.unwrap_or_else(|_| Made::now(&profile, &cv)),
                )
            });
        if result.is_err() {
            before.restore(&dir);
        }
        result
    };
    match s.handle.clone() {
        None => {
            let result = work();
            line_saved(s, &job_id, result);
        }
        Some(handle) => drop(std::thread::spawn(move || {
            let result = work();
            handle.update(move |s, _| line_saved(s, &job_id, result));
        })),
    }
}

fn line_saved(s: &mut State, job_id: &str, result: Result<(), String>) {
    if let Some(job) = s.per_job.get_mut(job_id) {
        job.run = None;
    }
    if let Some(edit) = s.line_edit.as_mut().filter(|e| e.job_id == job_id) {
        match &result {
            Ok(()) => edit.open = None,
            Err(e) => edit.problems = vec![e.clone()],
        }
    }
    if result.is_ok() {
        let filled = s.paths.update_job(job_id, |job| {
            if job.status == Status::Filled {
                job.status = Status::Ready;
            }
            job.history.push(HistoryEntry {
                date: store::today(),
                status: job.status.as_str().into(),
                note: "CV or cover letter corrected by hand".into(),
            });
        });
        if let Err(e) = filled {
            s.error = Some(e);
        }
        forget_form(s, job_id);
        s.reload_jobs();
    }
    if s.selected.as_deref() == Some(job_id) {
        show(s, job_id);
    }
}

/// The two documents with one line changed or taken out, once the app's checks pass the line;
/// else what is wrong with it, in plain words.
fn changed(
    paths: &Paths,
    job_id: &str,
    letter: bool,
    path: &str,
    text: &str,
) -> Result<(CvDoc, LetterDoc), Vec<String>> {
    let dir = paths.job_dir(job_id);
    let read = |file: &str| {
        read_json::<Value>(&dir.join(file)).map_err(|_| {
            vec!["Your documents could not be read. Prepare the application again.".to_owned()]
        })
    };
    let (mut cv, mut letter_doc) = (read("cv.json")?, read("letter.json")?);
    let value = if letter { &mut letter_doc } else { &mut cv };
    if text.is_empty() {
        remove_statements(value, &[path])
            .map_err(|what| vec![format!("You cannot leave {what} empty.")])?;
    } else {
        set_text(value, path, text).ok_or_else(|| {
            vec!["This line is no longer in the document. Close it and open it again.".to_owned()]
        })?;
    }
    let parse = |e: serde_json::Error| {
        eprintln!("documents of {job_id} do not read: {e}");
        vec!["Your documents could not be read. Prepare the application again.".to_owned()]
    };
    let (cv, letter_doc): (CvDoc, LetterDoc) = (
        serde_json::from_value(cv).map_err(parse)?,
        serde_json::from_value(letter_doc).map_err(parse)?,
    );
    complete(&cv, &letter_doc)
        .map_err(|_| vec!["That would leave the document empty.".to_owned()])?;
    let job = job_names(paths, job_id).map_err(|e| vec![e])?;
    let sources = sources(paths, &job)
        .map_err(|_| vec!["Your CV or answers could not be read.".to_owned()])?;
    let claims: Vec<Claim> = if letter {
        letter_doc.claims()
    } else {
        cv.claims()
    }
    .into_iter()
    .filter(|c| c.path == path && !text.is_empty())
    .collect();
    let mut problems: Vec<String> = check_claims(&claims, &sources)
        .iter()
        .map(|f| plain(f, true))
        .collect();
    problems.extend(
        check_voice(&claims, &voice_reference(paths, &job))
            .iter()
            .filter(|f| hard(f))
            .map(|f| plain(f, false)),
    );
    problems.dedup();
    if problems.is_empty() {
        Ok((cv, letter_doc))
    } else {
        Err(problems)
    }
}

/// Sets the words of the statement at `path` (`sections[0].lines[1]`, `greeting`).
fn set_text(doc: &mut Value, path: &str, text: &str) -> Option<()> {
    let pointer: String = path
        .split(['.', '['])
        .filter(|p| !p.is_empty())
        .map(|p| format!("/{}", p.trim_end_matches(']')))
        .collect();
    match doc.pointer_mut(&pointer)? {
        Value::String(s) => *s = text.to_owned(),
        Value::Object(o) if o.contains_key("text") => {
            drop(o.insert("text".into(), Value::String(text.to_owned())))
        }
        _ => return None,
    }
    Some(())
}

/// A check's finding, for the person rather than the writer: what in the line is not backed up,
/// or cannot be printed.
fn plain(f: &Finding, claim: bool) -> String {
    let quoted = f
        .problem
        .split('"')
        .nth(1)
        .filter(|q| !q.trim().is_empty() && !f.problem.starts_with("source"));
    match (claim, quoted) {
        (true, Some(q)) => format!("\u{201C}{q}\u{201D} is not in your CV or your answers."),
        (true, None) => "This line no longer matches your CV or your answers.".into(),
        (false, _) if f.problem.contains("hidden") => {
            "The line has a hidden character in it. Type it again.".into()
        }
        (false, Some(q)) => {
            format!("\u{201C}{q}\u{201D} cannot go into a CV or letter. Take it out.")
        }
        (false, None) => "Something in this line cannot go into a CV or letter.".into(),
    }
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
        remove_statements(
            &mut cv,
            &[
                "sections[0].entries[0].bullets[0]",
                "sections[0].entries[0].bullets[2]",
                "summary[1]",
                "sections[1].lines[0]",
            ],
        )
        .unwrap();
        assert_eq!(
            cv["sections"][0]["entries"][0]["bullets"],
            json!([{ "text": "b" }])
        );
        assert_eq!(cv["summary"], json!([{ "text": "One", "sources": [] }]));
        assert_eq!(
            cv["sections"].as_array().unwrap().len(),
            1,
            "the emptied Skills section goes"
        );

        let before = cv.clone();
        assert_eq!(
            remove_statements(&mut cv, &["summary[0]", "name"]),
            Err("your name".into())
        );
        assert_eq!(
            remove_statements(&mut cv, &["sections[0].entries[0]"]),
            Err("a job or course heading".into())
        );
        assert_eq!(
            cv, before,
            "nothing changes when one path cannot be removed"
        );
        // A section title nothing backs is emptied; what is under it stays.
        remove_statements(&mut cv, &["sections[0].title"]).unwrap();
        assert_eq!(cv["sections"][0]["title"], "");
        assert_eq!(
            cv["sections"][0]["entries"][0]["bullets"],
            json!([{ "text": "b" }])
        );

        let mut letter = json!({ "greeting": "Dear Acme hiring team,", "paragraphs": [[{ "text": "x" }], [{ "text": "y" }, { "text": "z" }]] });
        remove_statements(&mut letter, &["paragraphs[0][0]", "paragraphs[1][1]"]).unwrap();
        assert_eq!(
            letter["paragraphs"],
            json!([[{ "text": "y" }]]),
            "the empty paragraph goes too"
        );
        assert_eq!(
            remove_statements(&mut letter, &["greeting"]),
            Err("a line".into())
        );
        assert_eq!(
            remove_statements(&mut letter, &["paragraphs[5][0]"]),
            Err("a line".into())
        );
    }

    #[test]
    fn fix_message_groups_by_document_and_path() {
        let f = |doc, path: &str, text: &str, problem: &str| Found {
            doc,
            claim: true,
            finding: Finding {
                path: path.into(),
                text: text.into(),
                problem: problem.into(),
            },
        };
        let found = [
            f(
                Doc::Letter,
                "paragraphs[0][1]",
                "I led a team.",
                "cv:10 does not say led.",
            ),
            f(
                Doc::Cv,
                "sections[0].entries[0].bullets[1]",
                "Led 14 teachers",
                "cv:10 says used by 14 teachers.",
            ),
            f(Doc::Cv, "summary[0]", "Ten years", "No source says ten."),
            f(
                Doc::Cv,
                "sections[0].entries[0].bullets[1]",
                "Led 14 teachers",
                "Uses \"led\", the person writes \"built\".",
            ),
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

    fn sourced(text: &str, sources: &[&str]) -> Sourced {
        Sourced {
            text: text.into(),
            sources: sources.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn cv() -> CvDoc {
        CvDoc {
            name: sourced("Amara Okafor", &["cv:1"]),
            summary: vec![sourced("Maths teacher.", &[])],
            sections: vec![jsa_doc::Section {
                title: "Experience".into(),
                entries: vec![jsa_doc::Entry {
                    title: "Teacher".into(),
                    org: "Lagos High".into(),
                    dates: "2018 to 2024".into(),
                    sources: vec!["cv:2".into()],
                    bullets: vec![sourced("Built a tracker used by 14 teachers", &["cv:3"])],
                }],
                lines: vec![],
            }],
            ..CvDoc::default()
        }
    }

    fn letter() -> LetterDoc {
        LetterDoc {
            greeting: "Dear Acme hiring team,".into(),
            paragraphs: vec![vec![
                sourced("I taught maths for six years.", &["cv:2"]),
                sourced("I built a tracker.", &["cv:3"]),
            ]],
            closing: "Kind regards,".into(),
            signature: "Amara Okafor".into(),
        }
    }

    #[test]
    fn second_reading_must_have_its_shape() {
        let parse = |text: &str| serde_json::from_str::<Verify>(text);
        assert!(parse(r#"{ "cv": [], "letter": [] }"#).is_ok());
        assert!(
            parse(r#"{ "cv": [] }"#).is_err(),
            "a missing list is not an empty one"
        );
        assert!(parse(r#"{ "cv": [], "cover_letter": [{ "path": "paragraphs[0][0]", "text": "x", "problem": "y" }] }"#).is_err());
        assert!(
            parse(r#"{ "cv": [], "letter": [], "findings": [] }"#).is_err(),
            "an unknown key is not ignored"
        );
        assert!(parse(r#"{ "findings": [] }"#).is_err());
    }

    #[test]
    fn second_reading_paths() {
        let claims = cv().claims();
        let at = |path: &str, text: &str| claim_for(&claims, path, text).map(|c| c.path.clone());
        assert_eq!(
            at("summary[0].text", "whatever").as_deref(),
            Some("summary[0]")
        );
        assert_eq!(at("cv.summary[0]", "").as_deref(), Some("summary[0]"));
        assert_eq!(
            at("sections[0].entries[0].organization", "").as_deref(),
            Some("sections[0].entries[0]")
        );
        assert_eq!(
            at("sections[0].entries[0].org", "").as_deref(),
            Some("sections[0].entries[0]")
        );
        assert_eq!(
            at("sections[0].entries[0].dates", "").as_deref(),
            Some("sections[0].entries[0]")
        );
        assert_eq!(
            at("sections[0].entries[0].sources[0]", "").as_deref(),
            Some("sections[0].entries[0]")
        );
        assert_eq!(
            at("sections[0].entries[0].bullets[0].sources[1]", "").as_deref(),
            Some("sections[0].entries[0].bullets[0]")
        );
        assert_eq!(
            at("summary[9]", " Maths teacher. ").as_deref(),
            Some("summary[0]")
        );
        assert_eq!(at("summary[9]", "Nothing like it"), None);
        assert_eq!(
            at("summary[9]", "  "),
            None,
            "an empty text matches nothing"
        );

        let letter_claims = letter().claims();
        let at = |path: &str| claim_for(&letter_claims, path, "").map(|c| c.path.clone());
        assert_eq!(
            at("letter.paragraphs[0].sentences[1]").as_deref(),
            Some("paragraphs[0][1]")
        );
        assert_eq!(
            at("paragraphs[0][1].text").as_deref(),
            Some("paragraphs[0][1]")
        );
        assert_eq!(at("paragraph[0][0]").as_deref(), Some("paragraphs[0][0]"));
    }

    #[test]
    fn second_reading_fails_closed() {
        let item = |path: &str, text: &str| VerifyItem {
            path: path.into(),
            text: text.into(),
            problem: "Not in the CV.".into(),
        };
        let found = second_reading(
            &cv(),
            &letter(),
            Verify {
                cv: vec![item(
                    "cv.sections[0].entries[0].bullets[0].text",
                    "Led 14 teachers",
                )],
                letter: vec![],
            },
        )
        .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].finding.path, "sections[0].entries[0].bullets[0]");
        assert_eq!(
            found[0].finding.text, "Built a tracker used by 14 teachers",
            "the statement as the document has it"
        );

        let unmapped = Verify {
            cv: vec![item("sections[0].entries[0].bullets[0]", "")],
            letter: vec![item("paragraphs[4][0]", "Something else")],
        };
        assert!(
            second_reading(&cv(), &letter(), unmapped).is_err(),
            "a finding that points nowhere is never dropped"
        );
    }

    #[test]
    fn empty_documents_are_refused() {
        assert!(complete(&cv(), &letter()).is_ok());
        let no_name = CvDoc {
            name: sourced(" ", &[]),
            ..cv()
        };
        assert!(complete(&no_name, &letter()).is_err());
        let empty = CvDoc {
            sections: vec![jsa_doc::Section {
                title: "Experience".into(),
                ..Default::default()
            }],
            ..cv()
        };
        assert!(complete(&empty, &letter()).is_err());
        let blank = LetterDoc {
            paragraphs: vec![vec![sourced("  ", &[])], vec![]],
            ..letter()
        };
        assert!(complete(&cv(), &blank).is_err());

        // Taking statements out can empty a document: that is caught too.
        let mut value = serde_json::to_value(letter()).unwrap();
        remove_statements(&mut value, &["paragraphs[0][0]", "paragraphs[0][1]"]).unwrap();
        let emptied: LetterDoc = serde_json::from_value(value).unwrap();
        assert!(complete(&cv(), &emptied).is_err());
    }

    #[test]
    fn hard_wording_is_taken_out_or_blocks() {
        // `hard` reads check_voice's wording: these hold the two together.
        let claim = |text: &str| Claim {
            path: "summary[0]".into(),
            text: text.into(),
            sources: vec![],
            kind: jsa_doc::ClaimKind::Bullet,
        };
        for text in [
            "Raised scores by [your metric]",
            "Raised scores by {{metric}}",
            "Here is the revised CV",
            "I hope this helps",
            "Raised\u{200B} scores",
        ] {
            let found = check_voice(&[claim(text)], "");
            assert!(found.iter().any(hard), "{text}: {found:?}");
        }
        assert!(
            !check_voice(&[claim("Spearheaded a project")], "")
                .iter()
                .any(hard),
            "stock wording is soft"
        );

        let dir =
            std::env::temp_dir().join(format!("jsa-prepare-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut doc = cv();
        doc.summary.push(sourced("I hope this helps", &[]));
        std::fs::write(dir.join("cv.json"), serde_json::to_string(&doc).unwrap()).unwrap();
        let voice = |path: &str, text: &str, problem: &str| Found {
            doc: Doc::Cv,
            claim: false,
            finding: Finding {
                path: path.into(),
                text: text.into(),
                problem: problem.into(),
            },
        };
        let found = [
            voice(
                "summary[1]",
                "I hope this helps",
                "\"i hope this helps\" is chat-assistant wording, not part of a CV or letter. Delete it.",
            ),
            voice(
                "summary[0]",
                "Maths teacher.",
                "\"x\" is stock wording the person does not use.",
            ),
        ];
        let left = take_out(&dir, &found).unwrap();
        assert_eq!(
            left.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
            ["I hope this helps"]
        );
        let after: CvDoc = read_json(&dir.join("cv.json")).unwrap();
        assert_eq!(
            after.summary,
            vec![sourced("Maths teacher.", &[])],
            "only the hard one goes"
        );

        let in_name = [voice(
            "name",
            "Amara [surname]",
            "\"[surname]\" is a leftover placeholder. Replace it.",
        )];
        assert!(
            take_out(&dir, &in_name).is_err(),
            "a placeholder that cannot be taken out stops the PDFs"
        );

        // The last gate looks again, whatever the rounds before found.
        let lines = [
            "Amara Okafor",
            "Teacher, Lagos High, 2018 to 2024. Taught maths for six years.",
            "Built a tracker used by 14 teachers",
        ];
        let sources = Sources {
            cv_lines: lines.iter().map(|l| l.to_string()).collect(),
            answers: vec![],
            job_company: "Acme".into(),
            job_title: "Analyst".into(),
            job_posting: String::new(),
        };
        let own = lines.join("\n");
        let clean = CvDoc {
            summary: vec![],
            ..cv()
        };
        assert_eq!(final_check(&clean, &letter(), &sources, &own), Ok(()));
        let mut placeholder = clean.clone();
        placeholder.sections[0].entries[0].bullets[0].text =
            "Built a tracker used by 14 teachers \u{200B}".into();
        let gate = final_check(&placeholder, &letter(), &sources, &own).unwrap_err();
        assert!(gate.contains("cannot go into a PDF"), "{gate}");
        let mut chat = letter();
        chat.paragraphs[0].push(sourced("I hope this helps.", &[]));
        let gate = final_check(&clean, &chat, &sources, &own).unwrap_err();
        assert!(
            gate.contains("cannot go into a PDF") || gate.contains("could not be matched"),
            "{gate}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn failed_run_puts_the_last_documents_back() {
        let dir =
            std::env::temp_dir().join(format!("jsa-prepare-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("job.json"), "{}").unwrap();
        for f in [
            "cv.json",
            "letter.json",
            "left_out.json",
            "cv.pdf",
            "letter.pdf",
        ] {
            std::fs::write(dir.join(f), format!("checked {f}")).unwrap();
        }
        let before = Snapshot::take(&dir);
        // A redo writes unchecked files, then fails.
        std::fs::write(dir.join("cv.json"), "unchecked").unwrap();
        std::fs::write(dir.join("letter.json"), "unchecked").unwrap();
        std::fs::write(dir.join("documents.json"), "unchecked").unwrap();
        before.restore(&dir);
        for f in [
            "cv.json",
            "letter.json",
            "left_out.json",
            "cv.pdf",
            "letter.pdf",
        ] {
            assert_eq!(
                std::fs::read_to_string(dir.join(f)).unwrap(),
                format!("checked {f}")
            );
        }
        assert!(
            !dir.join("documents.json").exists(),
            "a file the last good run did not leave goes"
        );
        assert!(has_documents(&dir));

        // A first run that fails leaves nothing to show.
        let first = dir.join("first");
        std::fs::create_dir_all(&first).unwrap();
        std::fs::write(first.join("job.json"), "{}").unwrap();
        let before = Snapshot::take(&first);
        std::fs::write(first.join("cv.json"), "unchecked").unwrap();
        before.restore(&first);
        assert!(!first.join("cv.json").exists() && !has_documents(&first));

        // A job deleted meanwhile is not made again.
        let gone = dir.join("gone");
        std::fs::create_dir_all(&gone).unwrap();
        let before = Snapshot::take(&gone);
        std::fs::remove_dir_all(&gone).unwrap();
        before.restore(&gone);
        assert!(!gone.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_run_the_app_did_not_finish_is_undone_at_start() {
        let root =
            std::env::temp_dir().join(format!("jsa-prepare-{}", uuid::Uuid::new_v4().simple()));
        let paths = Paths {
            data: root.join("data"),
            oc_config: root.join("c"),
            oc_home: root.join("h"),
            logins: root.join("deadbolt"),
            logs: root.join("l"),
        };
        paths.ensure().unwrap();
        let job = Job {
            id: "Acme-Analyst-1a2b".into(),
            ..Job::default()
        };
        paths.save_job(&job).unwrap();
        let dir = paths.job_dir(&job.id);
        for f in ["cv.json", "letter.json", "cv.pdf", "letter.pdf"] {
            std::fs::write(dir.join(f), format!("checked {f}")).unwrap();
        }
        // A redo starts as `run` does, writes half a CV, and the app quits.
        write_json_in_place(&dir.join(UNFINISHED), &Snapshot::take(&dir)).unwrap();
        std::fs::write(dir.join("cv.json"), "unchecked").unwrap();
        std::fs::write(dir.join("left_out.json"), "unchecked").unwrap();

        undo_unfinished(&paths);
        for f in ["cv.json", "letter.json", "cv.pdf", "letter.pdf"] {
            assert_eq!(
                std::fs::read_to_string(dir.join(f)).unwrap(),
                format!("checked {f}")
            );
        }
        assert!(!dir.join("left_out.json").exists());
        assert!(!dir.join(UNFINISHED).exists(), "undone once");
        assert!(has_documents(&dir));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn pdf_names_never_leave_the_job_folder() {
        let dir =
            std::env::temp_dir().join(format!("jsa-prepare-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let named = |cv: &str, letter: &str| {
            let made = json!({ "paper": "a4", "date": "", "cv_pdf": cv, "letter_pdf": letter });
            std::fs::write(dir.join("documents.json"), made.to_string()).unwrap();
            pdfs(&dir)
        };
        assert_eq!(
            named("Amara Okafor CV.pdf", "Amara Okafor Cover Letter.pdf"),
            (
                dir.join("Amara Okafor CV.pdf"),
                dir.join("Amara Okafor Cover Letter.pdf")
            )
        );
        for bad in [
            "../other/cv.pdf",
            "..",
            "/etc/cv.pdf",
            "sub/cv.pdf",
            "sub\\cv.pdf",
            "C:cv.pdf",
            "cv.json",
            "",
        ] {
            assert_eq!(
                named(bad, bad),
                (dir.join("cv.pdf"), dir.join("letter.pdf")),
                "{bad:?}"
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn paper_follows_where_the_person_looks() {
        let profile = |l: &[&str]| Profile {
            locations: l.iter().map(|s| s.to_string()).collect(),
            ..Profile::default()
        };
        let letter = |l: &[&str]| matches!(paper(&profile(l)), Paper::Letter);
        assert!(!letter(&["Lagos", "London"]));
        assert!(letter(&["Remote, USA"]));
        assert!(letter(&["Remote, US"]));
        assert!(letter(&["Austin, U.S."]));
        assert!(letter(&["U.S.A."]));
        assert!(letter(&["New York, United States"]));
        assert!(letter(&["Toronto, Canada"]));
        assert!(!letter(&["Jerusalem"]));
        assert!(
            !letter(&["Brussels"]),
            "a word that only holds \"us\" is not the US"
        );
        assert!(!letter(&["Remote, Australia"]));
    }

    #[test]
    fn pdfs_are_named_for_the_person() {
        assert_eq!(
            pdf_names("Amara Okafor"),
            (
                "Amara Okafor CV.pdf".into(),
                "Amara Okafor Cover Letter.pdf".into()
            )
        );
        assert_eq!(
            pdf_names(" Zoë  O'Neil-Smith, PhD "),
            (
                "Zoë O'Neil-Smith PhD CV.pdf".into(),
                "Zoë O'Neil-Smith PhD Cover Letter.pdf".into()
            )
        );
        assert_eq!(
            pdf_names("a/b:c*?"),
            ("a b c CV.pdf".into(), "a b c Cover Letter.pdf".into())
        );
        assert_eq!(
            pdf_names(" .. "),
            ("CV.pdf".into(), "Cover Letter.pdf".into())
        );

        let dir =
            std::env::temp_dir().join(format!("jsa-prepare-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("job.json"), "{}").unwrap();
        // A job made before the PDFs were named for the person still opens.
        for f in ["cv.pdf", "letter.pdf"] {
            std::fs::write(dir.join(f), "old").unwrap();
        }
        assert_eq!(pdfs(&dir), (dir.join("cv.pdf"), dir.join("letter.pdf")));

        // Made again: the new names, and the old files go.
        let before = Snapshot::take(&dir);
        let made = Made {
            paper: "a4".into(),
            date: "7 December 2026".into(),
            cv_pdf: "Amara Okafor CV.pdf".into(),
            letter_pdf: "Amara Okafor Cover Letter.pdf".into(),
        };
        make_pdfs(&dir, &cv(), &letter(), &made).unwrap();
        assert_eq!(
            pdfs(&dir),
            (
                dir.join("Amara Okafor CV.pdf"),
                dir.join("Amara Okafor Cover Letter.pdf")
            )
        );
        assert!(
            std::fs::read(dir.join("Amara Okafor CV.pdf"))
                .unwrap()
                .starts_with(b"%PDF")
        );
        assert!(!dir.join("cv.pdf").exists() && !dir.join("letter.pdf").exists());

        // A failed run puts the old ones back and leaves no new ones behind.
        before.restore(&dir);
        assert_eq!(std::fs::read_to_string(dir.join("cv.pdf")).unwrap(), "old");
        assert!(!dir.join("Amara Okafor CV.pdf").exists() && !dir.join("documents.json").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_line_corrected_by_hand_is_checked() {
        let root =
            std::env::temp_dir().join(format!("jsa-prepare-{}", uuid::Uuid::new_v4().simple()));
        let paths = Paths {
            data: root.join("data"),
            oc_config: root.join("c"),
            oc_home: root.join("h"),
            logins: root.join("deadbolt"),
            logs: root.join("l"),
        };
        paths.ensure().unwrap();
        paths.save_cv("Amara Okafor\nTeacher, Lagos High, 2018 to 2024. Taught maths for six years.\nBuilt a tracker used by 14 teachers\n").unwrap();
        paths
            .save_job(&Job {
                id: "Acme-Analyst".into(),
                company: "Acme".into(),
                title: "Analyst".into(),
                ..Job::default()
            })
            .unwrap();
        let dir = paths.job_dir("Acme-Analyst");
        std::fs::write(dir.join("cv.json"), serde_json::to_string(&cv()).unwrap()).unwrap();
        std::fs::write(
            dir.join("letter.json"),
            serde_json::to_string(&letter()).unwrap(),
        )
        .unwrap();
        let bullet = "sections[0].entries[0].bullets[0]";

        let (cv, _) = changed(
            &paths,
            "Acme-Analyst",
            false,
            bullet,
            "Built a tracker for 14 teachers",
        )
        .unwrap();
        assert_eq!(
            cv.sections[0].entries[0].bullets[0].text,
            "Built a tracker for 14 teachers"
        );
        assert_eq!(
            cv.sections[0].entries[0].bullets[0].sources,
            ["cv:3"],
            "the line keeps its sources"
        );

        let problems = changed(
            &paths,
            "Acme-Analyst",
            false,
            bullet,
            "Built a tracker used by 40 teachers",
        )
        .unwrap_err();
        assert!(problems.iter().any(|p| p.contains("40")), "{problems:?}");
        let problems = changed(
            &paths,
            "Acme-Analyst",
            true,
            "paragraphs[0][1]",
            "I built a\u{200B} tracker.",
        )
        .unwrap_err();
        assert!(
            problems.iter().any(|p| p.contains("hidden character")),
            "{problems:?}"
        );

        let (_, letter) = changed(&paths, "Acme-Analyst", true, "paragraphs[0][1]", "").unwrap();
        assert_eq!(letter.paragraphs[0].len(), 1, "an empty line is taken out");
        assert!(
            changed(&paths, "Acme-Analyst", false, "name", "").is_err(),
            "the name cannot go"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A whole run on a model, for timing it and reading what it writes:
    /// `JSA_DATA_DIR=<scratch> JSA_POSTING=<posting.txt> cargo test real_prepare -- --ignored --nocapture`.
    #[test]
    #[ignore = "spends model tokens"]
    fn real_prepare() {
        assert!(
            std::env::var_os("JSA_DATA_DIR").is_some(),
            "set JSA_DATA_DIR to a scratch folder"
        );
        let posting =
            std::fs::read_to_string(std::env::var("JSA_POSTING").expect("JSA_POSTING")).unwrap();
        let paths = Paths::new();
        paths.ensure().unwrap();
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        std::fs::copy(repo.join("tests/fixtures/cv.md"), paths.data.join("cv.md")).unwrap();
        std::fs::copy(
            repo.join("tests/fixtures/profile.json"),
            paths.data.join("profile.json"),
        )
        .unwrap();
        let id =
            std::env::var("JSA_JOB").unwrap_or_else(|_| "Brightline-Junior-Data-Analyst".into());
        let server = crate::opencode::start(&paths).unwrap();
        let client = server.client.clone();
        let model = client.model().unwrap();
        if !paths.job_dir(&id).join("score.json").is_file() {
            paths
                .save_job(&Job {
                    id: id.clone(),
                    company: "Brightline Retail".into(),
                    title: "Junior Data Analyst, Customer Insights".into(),
                    location: "Lagos, hybrid".into(),
                    url: "https://example.com/jobs/1".into(),
                    description: posting,
                    status: Status::New,
                    ..Job::default()
                })
                .unwrap();
            let t = std::time::Instant::now();
            let score = crate::state::run_score(&client, &paths, &model, &id, |s| {
                println!("score session {s}")
            })
            .unwrap();
            println!("scored {} in {}s", score.score, t.elapsed().as_secs());
        }
        // Answers whatever is asked with its first suggestion.
        let (c, p, j) = (client.clone(), paths.clone(), id.clone());
        std::thread::spawn(move || {
            loop {
                for form in c.pending_forms().unwrap_or_default() {
                    let mut answer = serde_json::Map::new();
                    for f in form["fields"].as_array().cloned().unwrap_or_default() {
                        let first = f["options"][0]["value"]
                            .as_str()
                            .or(f["options"][0]["label"].as_str())
                            .unwrap_or("No")
                            .to_owned();
                        // As the app does: every answer is saved.
                        let title = [&f["description"], &f["title"]]
                            .into_iter()
                            .filter_map(|v| v.as_str())
                            .find(|t| !t.trim().is_empty())
                            .unwrap_or_default();
                        p.add_answer(title, &first, Some(j.clone())).unwrap();
                        answer.insert(
                            f["key"].as_str().unwrap_or_default().to_owned(),
                            json!(first),
                        );
                    }
                    println!("answered {answer:?}");
                    let _ = c.reply_form(
                        form["sessionID"].as_str().unwrap_or_default(),
                        form["id"].as_str().unwrap_or_default(),
                        Value::Object(answer),
                    );
                }
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
        });
        let app = rune::App::new(rune::AppSpec::new(
            "test",
            (100.0, 100.0),
            || State::open(Paths::new(), None),
            |_: &State, _| rune::el(),
        ));
        let work = Work {
            client: client.clone(),
            paths: paths.clone(),
            model,
            id: id.clone(),
            handle: app.handle(),
            sessions: Default::default(),
        };
        let t = std::time::Instant::now();
        let result = run(&work, None);
        println!("RESULT {result:?} in {}s", t.elapsed().as_secs());
        for session in work.sessions.borrow().iter() {
            if result.is_err() {
                let v = client
                    .get(&format!(
                        "/api/session/{session}/message?order=asc&limit=200"
                    ))
                    .unwrap_or_default();
                let items = v
                    .as_array()
                    .or_else(|| v["items"].as_array())
                    .cloned()
                    .unwrap_or_default();
                for m in items {
                    let s = m.to_string();
                    println!("  {}", &s[..s.len().min(700)]);
                }
            }
            let _ = client.delete_session(session);
        }
        let dir = paths.job_dir(&id);
        println!(
            "left_out: {}",
            std::fs::read_to_string(dir.join("left_out.json")).unwrap_or_default()
        );
        let cv: CvDoc = read_json(&dir.join("cv.json")).unwrap();
        let letter: LetterDoc = read_json(&dir.join("letter.json")).unwrap();
        for c in cv.claims().iter().chain(letter.claims().iter()) {
            println!("  {} | {}", c.path, c.text);
        }
        drop(server);
    }
}

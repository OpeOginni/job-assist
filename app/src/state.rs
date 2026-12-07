//! App state and the work that changes it. Anything slow runs on a thread and comes back
//! through `AppHandle::update`, because Rune draws and handles input on one thread.

use std::path::Path;
use std::time::Duration;

use rune::{AppHandle, TextEdit, Tx};
use serde_json::{Value, json};

use crate::opencode::{self, Client, Server};
use crate::paths::Paths;
use crate::prepare;
use crate::store::{self, HistoryEntry, Job, Profile, Score, SearchHit};

pub enum Phase {
    Starting,
    Ready,
    Failed(String),
}

#[derive(PartialEq)]
pub enum SignIn {
    Idle,
    Waiting,
    Failed(String),
}

/// A task the assistant is working on for one job.
pub struct Run {
    pub job_id: String,
    pub session: String,
    pub status: String,
}

/// A question from the assistant, waiting for the person.
pub struct Question {
    pub session: String,
    pub form: String,
    pub fields: Vec<QuestionField>,
}

pub struct QuestionField {
    pub key: String,
    pub title: String,
    pub options: Vec<String>,
    pub answer: TextEdit,
}

/// The screens behind the sidebar. Setup is not one of them: it replaces the whole window.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Screen {
    #[default]
    Jobs,
    Applications,
    Profile,
}

pub struct State {
    pub handle: Option<AppHandle<State>>,
    pub paths: Paths,
    pub server: Option<Server>,
    pub phase: Phase,
    pub signed_in: bool,
    pub sign_in: SignIn,
    pub model: Option<String>,
    pub screen: Screen,
    /// The first-run steps fill the window until the person presses "Start finding jobs".
    pub setup_open: bool,
    /// Whether the browser extension is connected. `None` until the app can check.
    pub extension: Option<bool>,
    pub jobs: Vec<(Job, Option<Score>)>,
    pub selected: Option<String>,
    pub url: TextEdit,
    pub cv: TextEdit,
    pub roles: TextEdit,
    pub locations: TextEdit,
    pub seniority: TextEdit,
    pub companies: TextEdit,
    pub avoid: TextEdit,
    /// The CV and targets as last saved, in the order of [`State::profile_texts`].
    pub saved: [String; 6],
    /// Why the last save failed.
    pub profile_note: Option<String>,
    pub runs: Vec<Run>,
    pub questions: Vec<Question>,
    pub error: Option<String>,
    /// What the person is searching their applications for, and the jobs found.
    #[allow(dead_code, reason = "for the interface, not wired yet")]
    pub search_query: TextEdit,
    #[allow(dead_code, reason = "for the interface, not wired yet")]
    pub search_hits: Vec<SearchHit>,
    // Preparing applications (prepare.rs).
    /// The step each job's preparation is on, shown instead of what the assistant is doing.
    pub steps: Vec<(String, &'static str)>,
    /// Why preparing a job's documents did not finish, by job.
    pub prepare_failed: Vec<(String, String)>,
    /// The selected job's documents as page images.
    pub preview: Option<prepare::Preview>,
    /// Whether the letter, not the CV, is on screen.
    pub showing_letter: bool,
    /// The person's "Change something" text.
    pub direction: TextEdit,
}

impl State {
    pub fn new(handle: Option<AppHandle<State>>) -> State {
        let paths = Paths::new();
        let _ = paths.ensure();
        let profile = paths.load_profile();
        let jobs = paths.load_jobs();
        let cv = paths.load_cv();
        let mut s = State {
            handle,
            server: None,
            phase: Phase::Starting,
            signed_in: false,
            sign_in: SignIn::Idle,
            model: None,
            screen: Screen::Jobs,
            setup_open: cv.trim().is_empty(),
            extension: None,
            selected: jobs.first().map(|(job, _)| job.id.clone()),
            jobs,
            url: TextEdit::default(),
            cv: TextEdit::new(&cv),
            roles: TextEdit::new(profile.target_roles.join(", ")),
            locations: TextEdit::new(profile.locations.join(", ")),
            seniority: TextEdit::new(&profile.seniority),
            companies: TextEdit::new(profile.companies.join(", ")),
            avoid: TextEdit::new(profile.avoid.join(", ")),
            saved: Default::default(),
            profile_note: None,
            runs: Vec::new(),
            questions: Vec::new(),
            error: None,
            search_query: TextEdit::default(),
            search_hits: Vec::new(),
            steps: Vec::new(),
            prepare_failed: Vec::new(),
            preview: None,
            showing_letter: false,
            direction: TextEdit::default(),
            paths,
        };
        s.saved = s.profile_texts();
        if let Some(id) = s.selected.clone() {
            prepare::show(&mut s, &id);
        }
        s
    }

    /// The profile form's texts: CV, roles, locations, level, companies, things to avoid.
    pub fn profile_texts(&self) -> [String; 6] {
        [&self.cv, &self.roles, &self.locations, &self.seniority, &self.companies, &self.avoid].map(|e| e.text.clone())
    }

    pub fn profile_changed(&self) -> bool {
        self.profile_texts() != self.saved
    }

    /// A CV is saved, so jobs can be scored against it.
    pub fn cv_saved(&self) -> bool {
        !self.saved[0].trim().is_empty()
    }

    /// The two steps that are working today are done. The browser extension is not wired yet.
    pub fn setup_complete(&self) -> bool {
        self.signed_in && self.cv_saved()
    }

    pub fn finish_setup(&mut self) {
        self.setup_open = false;
        self.screen = Screen::Jobs;
    }

    pub fn open_job(&mut self, job_id: &str) {
        self.selected = Some(job_id.to_owned());
        self.screen = Screen::Jobs;
        prepare::show(self, job_id);
    }

    pub fn selected_job(&self) -> Option<&(Job, Option<Score>)> {
        let id = self.selected.as_deref()?;
        self.jobs.iter().find(|(job, _)| job.id == id)
    }

    /// The job a question is about, when it comes from a task the app started.
    pub fn job_for_session(&self, session: &str) -> Option<&Job> {
        let run = self.runs.iter().find(|r| r.session == session)?;
        self.jobs.iter().map(|(job, _)| job).find(|job| job.id == run.job_id)
    }

    pub(crate) fn client(&self) -> Option<Client> {
        self.server.as_ref().map(|s| s.client.clone())
    }

    pub fn has_cv(&self) -> bool {
        !self.cv.text.trim().is_empty()
    }

    pub fn run_for(&self, job_id: &str) -> Option<&Run> {
        self.runs.iter().find(|r| r.job_id == job_id)
    }

    pub(crate) fn reload_jobs(&mut self) {
        self.jobs = self.paths.load_jobs();
    }
}

/// Start OpenCode and find out whether the person is signed in. Called once the window is up.
pub fn boot(handle: AppHandle<State>) {
    let paths = Paths::new();
    std::thread::spawn(move || match opencode::start(&paths) {
        Err(e) => handle.update(move |s, _| s.phase = Phase::Failed(e)),
        Ok(server) => {
            let client = server.client.clone();
            // Before anything can start a new conversation, so none is mistaken for a stray.
            if let Err(e) = sweep_sessions(&client, &paths) {
                eprintln!("Could not clear old conversations: {e}");
            }
            handle.update(move |s, _| {
                s.server = Some(server);
                s.phase = Phase::Ready;
            });
            refresh_sign_in(&client, &handle);
            follow_events(client, handle);
        }
    });
}

/// Deletes every conversation in the app's data folder that no job folder refers to, such as
/// those of a job folder the person deleted by hand. Returns the ids it deleted.
pub fn sweep_sessions(client: &Client, paths: &Paths) -> Result<Vec<String>, String> {
    let keep = paths.job_sessions();
    let stray: Vec<String> = client.list_sessions()?.into_iter().filter(|id| !keep.contains(id)).collect();
    for id in &stray {
        client.delete_session(id)?;
    }
    Ok(stray)
}

fn refresh_sign_in(client: &Client, handle: &AppHandle<State>) {
    let signed_in = client.signed_in();
    let model = if matches!(signed_in, Ok(true)) { client.model().ok() } else { None };
    handle.update(move |s, _| match signed_in {
        Ok(yes) => {
            s.signed_in = yes;
            // Signed out: the first-run steps show again, with the sign-in step to do.
            s.setup_open |= !yes;
            s.model = model;
        }
        Err(e) => s.error = Some(e),
    });
}

/// Keep reading the event stream for as long as the app runs. The stream can drop events while
/// reconnecting, so open questions are fetched again on every connect.
fn follow_events(client: Client, handle: AppHandle<State>) {
    loop {
        if let Ok(forms) = client.pending_forms() {
            handle.update(move |s, _| forms.iter().for_each(|form| { s.add_question(form); }));
        }
        let events = handle.clone();
        let _ = client.events(move |event| {
            events.update_if(move |s, _| s.on_event(&event));
        });
        std::thread::sleep(Duration::from_secs(1));
    }
}

impl State {
    /// Returns true when the screen needs to change.
    fn on_event(&mut self, event: &Value) -> bool {
        let data = &event["data"];
        match event["type"].as_str().unwrap_or_default() {
            "session.tool.called" => {
                let Some(run) = self.runs.iter_mut().find(|r| data["sessionID"] == r.session.as_str()) else { return false };
                let name = data["name"].as_str().unwrap_or_default();
                // While preparing documents, the step says more than the tool does.
                let step = self.steps.iter().find(|(id, _)| *id == run.job_id).map(|(_, step)| *step).filter(|_| name != "question");
                run.status = step.unwrap_or(describe_tool(name)).to_owned();
                true
            }
            "form.created" => self.add_question(&data["form"]),
            "form.replied" | "form.cancelled" | "form.deleted" => {
                let before = self.questions.len();
                self.questions.retain(|q| data["id"] != q.form.as_str());
                before != self.questions.len()
            }
            _ => false,
        }
    }

    fn add_question(&mut self, form: &Value) -> bool {
        let (Some(id), Some(session)) = (form["id"].as_str(), form["sessionID"].as_str()) else { return false };
        if self.questions.iter().any(|q| q.form == id) {
            return false;
        }
        let fields = form["fields"]
            .as_array()
            .map(|fields| {
                fields
                    .iter()
                    .map(|f| QuestionField {
                        key: f["key"].as_str().unwrap_or_default().to_owned(),
                        // The full question is the description; the title is a short heading.
                        title: [&f["description"], &f["title"]].into_iter().filter_map(|v| v.as_str()).find(|t| !t.trim().is_empty()).unwrap_or_default().to_owned(),
                        options: f["options"]
                            .as_array()
                            .map(|o| o.iter().filter_map(|x| x["label"].as_str().or(x["value"].as_str()).map(str::to_owned)).filter(|o| !free_text_prompt(o)).collect())
                            .unwrap_or_default(),
                        answer: TextEdit::default(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.questions.push(Question { session: session.to_owned(), form: id.to_owned(), fields });
        true
    }
}

/// An offered answer that only invites the person to type their own, such as "Type your answer".
fn free_text_prompt(option: &str) -> bool {
    let o = option.to_lowercase();
    o.starts_with("type ") || o.starts_with("write ") || o.contains("your own")
}

/// What the assistant is doing, in words for the person.
fn describe_tool(name: &str) -> &'static str {
    match name {
        "webfetch" => "Reading the job posting",
        "read" | "glob" | "grep" | "list" => "Reading your CV and profile",
        "edit" | "write" | "patch" => "Writing up the result",
        "question" => "Waiting for your answer",
        "execute" => "Working in your browser",
        _ => "Working",
    }
}

pub fn sign_in(s: &mut State) {
    let (Some(client), Some(handle)) = (s.client(), s.handle.clone()) else { return };
    s.sign_in = SignIn::Waiting;
    std::thread::spawn(move || {
        let outcome = (|| -> Result<(), String> {
            let (attempt, url) = client.sign_in_start()?;
            handle.update(move |_, tx: &mut Tx| {
                let _ = tx.open_url(&url);
            });
            // The sign-in page is valid for ten minutes.
            for _ in 0..300 {
                std::thread::sleep(Duration::from_secs(2));
                match client.sign_in_status(&attempt)?.as_str() {
                    "complete" => return Ok(()),
                    "failed" => return Err("The sign-in did not go through. Please try again.".into()),
                    "expired" => break,
                    _ => {}
                }
            }
            Err("The sign-in page timed out. Please try again.".into())
        })();
        refresh_sign_in(&client, &handle);
        handle.update(move |s, _| {
            s.sign_in = match outcome {
                Ok(()) => SignIn::Idle,
                Err(e) => SignIn::Failed(e),
            }
        });
    });
}

pub fn save_profile(s: &mut State) {
    let profile = Profile {
        target_roles: store::split_list(&s.roles.text),
        locations: store::split_list(&s.locations.text),
        seniority: s.seniority.text.trim().to_owned(),
        companies: store::split_list(&s.companies.text),
        avoid: store::split_list(&s.avoid.text),
    };
    match s.paths.save_cv(&s.cv.text).and_then(|_| s.paths.save_profile(&profile)) {
        Ok(()) => {
            s.saved = s.profile_texts();
            s.profile_note = None;
        }
        Err(e) => s.profile_note = Some(format!("Your changes could not be saved: {e}")),
    }
}

/// The person pasted a job link: keep it, then score it.
pub fn add_job(s: &mut State) {
    let url = s.url.text.trim().to_owned();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        s.error = Some("Paste the full link to the job, starting with https://".into());
        return;
    }
    // A pasted link is taken even when it was seen before, unless its job is still here.
    let key = jsa_feeds::dedupe_key(&url);
    if let Some((existing, _)) = s.jobs.iter().find(|(job, _)| jsa_feeds::dedupe_key(&job.url) == key) {
        s.selected = Some(existing.id.clone());
        s.url = TextEdit::default();
        return;
    }
    let id = s.paths.new_job_id("", "");
    let job = Job { id: id.clone(), url, source: "pasted".into(), status: "new".into(), added: store::today(), ..Job::default() };
    if let Err(e) = s.paths.save_job(&job).and_then(|_| s.paths.mark_seen(&job.url)).and_then(|_| s.paths.write_posting(&job)) {
        s.error = Some(e);
        return;
    }
    s.url = TextEdit::default();
    s.error = None;
    s.reload_jobs();
    s.selected = Some(id.clone());
    score_job(s, &id);
}

pub fn score_job(s: &mut State, job_id: &str) {
    let (Some(client), Some(handle), Some(model)) = (s.client(), s.handle.clone(), s.model.clone()) else {
        s.error = Some("The assistant is not ready yet. Sign in with ChatGPT first.".into());
        return;
    };
    if s.run_for(job_id).is_some() {
        return;
    }
    s.runs.push(Run { job_id: job_id.to_owned(), session: String::new(), status: "Starting".into() });
    let paths = s.paths.clone();
    let job_id = job_id.to_owned();
    std::thread::spawn(move || {
        let created = std::cell::RefCell::new(None);
        let result = run_score(&client, &paths, &model, &job_id, |session| {
            *created.borrow_mut() = Some(session.to_owned());
            let (id, sid) = (job_id.clone(), session.to_owned());
            handle.update(move |s, _| {
                if let Some(run) = s.runs.iter_mut().find(|r| r.job_id == id) {
                    run.session = sid;
                }
            });
        });
        // The job was deleted while the assistant worked: its conversation goes too.
        if let Some(session) = created.into_inner().filter(|_| paths.load_job(&job_id).is_err()) {
            let _ = client.delete_session(&session);
        }
        handle.update(move |s, _| s.finish_score(&job_id, result));
    });
}

/// Runs the scoring skill and checks what it wrote. The file is the result, so a file that does
/// not parse is sent back to the assistant once before giving up.
/// `on_session` hears the conversation's id once it is recorded in the job's folder.
fn run_score(client: &Client, paths: &Paths, model: &str, job_id: &str, on_session: impl Fn(&str)) -> Result<Score, String> {
    let _ = std::fs::remove_file(paths.job_dir(job_id).join("score.json"));
    let session = client.create_session(&format!("Score {job_id}"), model, json!({ "jobID": job_id, "kind": "score" }))?;
    if let Err(e) = paths.add_session(job_id, &session) {
        let _ = client.delete_session(&session);
        return Err(format!("The job is gone: {e}"));
    }
    on_session(&session);
    let mut request = format!("Score the job in jobs/{job_id}/.");
    let mut last = String::new();
    for _ in 0..2 {
        client.prompt(&session, &request, "ja-score")?;
        client.wait(&session)?;
        if client.outcome(&session)? != "succeeded" {
            return Err("The assistant stopped before it finished. Please try again.".into());
        }
        match paths.load_score(job_id).and_then(|score| score.check().map(|_| score)) {
            Ok(score) => return Ok(score),
            Err(e) => {
                request = format!("jobs/{job_id}/score.json is not usable: {e}. Write the file again, following the skill exactly.");
                last = e;
            }
        }
    }
    Err(format!("The assistant's result could not be read ({last})."))
}

impl State {
    fn finish_score(&mut self, job_id: &str, result: Result<Score, String>) {
        self.runs.retain(|r| r.job_id != job_id);
        // From the folder, which holds the conversations recorded since the list was read.
        let Ok(mut job) = self.paths.load_job(job_id) else {
            self.reload_jobs();
            return;
        };
        let note = match &result {
            Ok(score) => match &score.error {
                Some(problem) => {
                    job.status = "unreadable".into();
                    problem.clone()
                }
                None => {
                    job.status = "scored".into();
                    if job.company.is_empty() {
                        job.company = score.company.clone();
                    }
                    if job.title.is_empty() {
                        job.title = score.title.clone();
                    }
                    if job.location.is_empty() {
                        job.location = score.location.clone();
                    }
                    format!("Scored {:.1}", score.score)
                }
            },
            Err(e) => {
                job.status = "failed".into();
                e.clone()
            }
        };
        job.history.push(HistoryEntry { date: store::today(), status: job.status.clone(), note });
        if let Err(e) = self.paths.save_job(&job).and_then(|_| self.paths.write_posting(&job)) {
            self.error = Some(e);
        }
        if self.run_for(job_id).is_none() {
            match self.paths.rename_job(&mut job) {
                Ok(Some(new)) if self.selected.as_deref() == Some(job_id) => self.selected = Some(new),
                Ok(_) => {}
                Err(e) => self.error = Some(format!("The job's folder could not be renamed: {e}")),
            }
        }
        self.reload_jobs();
    }
}

/// Removes a job completely: stops the assistant's work on it, deletes its conversations, then
/// its folder. A conversation that cannot be deleted now is cleared on the next start.
#[allow(dead_code, reason = "for the interface, not wired yet")]
pub fn delete_job(s: &mut State, job_id: &str) {
    let mut sessions = s.paths.load_job(job_id).map(|job| job.sessions).unwrap_or_default();
    for run in s.runs.iter().filter(|r| r.job_id == job_id && !r.session.is_empty()) {
        if !sessions.contains(&run.session) {
            sessions.push(run.session.clone());
        }
    }
    s.runs.retain(|r| r.job_id != job_id);
    s.questions.retain(|q| !sessions.contains(&q.session));
    s.jobs.retain(|(job, _)| job.id != job_id);
    s.search_hits.retain(|hit| hit.job_id != job_id);
    if s.selected.as_deref() == Some(job_id) {
        s.selected = s.jobs.first().map(|(job, _)| job.id.clone());
    }
    let (client, handle, dir) = (s.client(), s.handle.clone(), s.paths.job_dir(job_id));
    std::thread::spawn(move || {
        if let Some(client) = client {
            for session in &sessions {
                let _ = client.interrupt(session);
                let _ = client.delete_session(session);
            }
        }
        if let (Err(e), Some(handle)) = (std::fs::remove_dir_all(&dir), handle) {
            handle.update(move |s, _| {
                s.error = Some(format!("The job's folder could not be deleted: {e}"));
                s.reload_jobs();
            });
        }
    });
}

/// Finds the jobs whose files hold every word of `search_query`.
#[allow(dead_code, reason = "for the interface, not wired yet")]
pub fn search(s: &mut State) {
    s.search_hits = s.paths.search(&s.search_query.text);
}

/// Shows the job's folder in Finder or Explorer.
#[allow(dead_code, reason = "for the interface, not wired yet")]
pub fn reveal_job(s: &mut State, job_id: &str) {
    reveal(s, &s.paths.job_dir(job_id));
}

/// Shows the folder holding all of the person's data in Finder or Explorer.
#[allow(dead_code, reason = "for the interface, not wired yet")]
pub fn reveal_data(s: &mut State) {
    reveal(s, &s.paths.data.clone());
}

fn reveal(s: &mut State, path: &Path) {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    match std::process::Command::new(program).arg(path).spawn() {
        // Waited for on a thread so it leaves no zombie process behind.
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => s.error = Some(format!("Could not open {}: {e}", path.display())),
    }
}

/// Send the person's answers back to the assistant and keep them for next time.
pub fn answer_question(s: &mut State, form: &str) {
    let Some(index) = s.questions.iter().position(|q| q.form == form) else { return };
    if s.questions[index].fields.iter().any(|f| f.answer.text.trim().is_empty()) {
        return;
    }
    let question = s.questions.remove(index);
    // While preparing documents, the step shows again once the person has answered.
    if let Some(run) = s.runs.iter_mut().find(|r| r.session == question.session)
        && let Some((_, step)) = s.steps.iter().find(|(id, _)| *id == run.job_id)
    {
        run.status = (*step).to_owned();
    }
    let Some(client) = s.client() else { return };
    let job_id = s.runs.iter().find(|r| r.session == question.session).map(|r| r.job_id.clone());
    let mut answer = serde_json::Map::new();
    for field in &question.fields {
        let text = field.answer.text.trim();
        answer.insert(field.key.clone(), Value::String(text.to_owned()));
        if let Err(e) = s.paths.add_answer(&field.title, text, job_id.clone()) {
            s.error = Some(e);
        }
    }
    let handle = s.handle.clone();
    std::thread::spawn(move || {
        if let (Err(e), Some(handle)) = (client.reply_form(&question.session, &question.form, Value::Object(answer)), handle) {
            handle.update(move |s, _| s.error = Some(e));
        }
    });
}

/// The real thing, against the bundled engine and a real posting. Run by hand:
/// `JSA_DATA_DIR=<scratch> JSA_MODEL=<cheap model> JSA_VARIANT=low JSA_SHARED_LOGIN=1
/// cargo test -p job-search-assistant real_run -- --ignored --nocapture`
#[cfg(test)]
mod real_run {
    use super::*;

    const POSTING: &str = "https://job-boards.greenhouse.io/discord/jobs/8945798002";

    fn exists(client: &Client, session: &str) -> bool {
        client.get(&format!("/api/session/{session}")).is_ok()
    }

    /// Sessions the server holds for folders other than the app's.
    fn others(client: &Client, paths: &Paths) -> Vec<String> {
        let mine = paths.data.to_string_lossy();
        let list = client.get("/api/session?limit=50&parentID=null").unwrap();
        list.as_array()
            .unwrap()
            .iter()
            .filter(|s| s["location"]["directory"] != mine.as_ref())
            .filter_map(|s| s["id"].as_str().map(str::to_owned))
            .collect()
    }

    #[test]
    #[ignore = "starts the engine and spends model tokens"]
    fn rename_delete_and_sweep() {
        assert!(std::env::var_os("JSA_DATA_DIR").is_some(), "set JSA_DATA_DIR to a scratch folder");
        let paths = Paths::new();
        paths.ensure().unwrap();
        let cv: Vec<&str> = include_str!("../../tests/fixtures/cv.md").lines().map(|l| l.split_once("] ").map_or("", |(_, t)| t)).collect();
        paths.save_cv(&cv.join("\n")).unwrap();
        std::fs::copy("../tests/fixtures/profile.json", paths.data.join("profile.json")).unwrap();

        let server = opencode::start(&paths).unwrap();
        let client = server.client.clone();
        println!("swept at start: {:?}", sweep_sessions(&client, &paths).unwrap());
        let other = others(&client, &paths);
        println!("sessions of other folders before: {}", other.len());
        let model = client.model().unwrap();

        let mut s = State::new(None);
        s.server = Some(server);
        s.model = Some(model.clone());
        s.url = TextEdit::new(POSTING);
        add_job(&mut s); // keeps the job; scoring needs the window, so it is run below
        let id = s.selected.clone().unwrap();
        println!("added as {id}");
        assert!(id.starts_with("Job-"));
        assert!(paths.seen(POSTING));

        let result = run_score(&client, &paths, &model, &id, |sid| println!("session {sid}"));
        println!("score: {:?}", result.as_ref().map(|r| r.score));
        s.finish_score(&id, result);
        let new = s.selected.clone().unwrap();
        let job = paths.load_job(&new).unwrap();
        println!("renamed to {new}; job.json sessions {:?}", job.sessions);
        assert!(!new.starts_with("Job-") && !paths.job_dir(&id).exists());
        assert_eq!(job.sessions.len(), 1);
        let session = job.sessions[0].clone();
        assert!(exists(&client, &session));
        println!("search 'discord': {:?}", s.paths.search("discord").iter().map(|h| (&h.job_id, h.file)).collect::<Vec<_>>());

        delete_job(&mut s, &new);
        for _ in 0..100 {
            if !paths.job_dir(&new).exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        println!("after delete: folder exists {}, session {session} exists {}", paths.job_dir(&new).exists(), exists(&client, &session));
        assert!(!paths.job_dir(&new).exists() && !exists(&client, &session));
        assert!(s.jobs.is_empty());

        let stray = client.create_session("Stray", &model, json!({})).unwrap();
        println!("stray session {stray} exists {}", exists(&client, &stray));
        drop(s); // stops the engine

        let server = opencode::start(&paths).unwrap();
        let client = server.client.clone();
        let swept = sweep_sessions(&client, &paths).unwrap();
        println!("swept on restart: {swept:?}; stray exists {}", exists(&client, &stray));
        assert_eq!(swept, vec![stray.clone()]);
        assert!(!exists(&client, &stray));
        let survived = other.iter().filter(|id| exists(&client, id)).count();
        println!("sessions of other folders still there: {survived} of {}", other.len());
        assert_eq!(survived, other.len());
    }
}

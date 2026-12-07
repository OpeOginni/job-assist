//! App state and the work that changes it. Anything slow runs on a thread and comes back
//! through `AppHandle::update`, because Rune draws and handles input on one thread.

use std::time::Duration;

use rune::{AppHandle, TextEdit, Tx};
use serde_json::{Value, json};

use crate::opencode::{self, Client, Server};
use crate::paths::Paths;
use crate::store::{self, HistoryEntry, Job, Profile, Score};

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

pub struct State {
    pub handle: Option<AppHandle<State>>,
    pub paths: Paths,
    pub server: Option<Server>,
    pub phase: Phase,
    pub signed_in: bool,
    pub sign_in: SignIn,
    pub model: Option<String>,
    pub tab: usize,
    pub jobs: Vec<(Job, Option<Score>)>,
    pub selected: Option<String>,
    pub url: TextEdit,
    pub cv: TextEdit,
    pub roles: TextEdit,
    pub locations: TextEdit,
    pub seniority: TextEdit,
    pub companies: TextEdit,
    pub avoid: TextEdit,
    pub profile_note: Option<String>,
    pub runs: Vec<Run>,
    pub questions: Vec<Question>,
    pub error: Option<String>,
}

impl State {
    pub fn new(handle: Option<AppHandle<State>>) -> State {
        let paths = Paths::new();
        let _ = paths.ensure();
        let profile = paths.load_profile();
        let jobs = paths.load_jobs();
        State {
            handle,
            server: None,
            phase: Phase::Starting,
            signed_in: false,
            sign_in: SignIn::Idle,
            model: None,
            tab: 0,
            selected: jobs.first().map(|(job, _)| job.id.clone()),
            jobs,
            url: TextEdit::default(),
            cv: TextEdit::new(&paths.load_cv()),
            roles: TextEdit::new(&profile.target_roles.join(", ")),
            locations: TextEdit::new(&profile.locations.join(", ")),
            seniority: TextEdit::new(&profile.seniority),
            companies: TextEdit::new(&profile.companies.join(", ")),
            avoid: TextEdit::new(&profile.avoid.join(", ")),
            profile_note: None,
            runs: Vec::new(),
            questions: Vec::new(),
            error: None,
            paths,
        }
    }

    fn client(&self) -> Option<Client> {
        self.server.as_ref().map(|s| s.client.clone())
    }

    pub fn has_cv(&self) -> bool {
        !self.cv.text.trim().is_empty()
    }

    pub fn run_for(&self, job_id: &str) -> Option<&Run> {
        self.runs.iter().find(|r| r.job_id == job_id)
    }

    fn reload_jobs(&mut self) {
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
            handle.update(move |s, _| {
                s.server = Some(server);
                s.phase = Phase::Ready;
            });
            refresh_sign_in(&client, &handle);
            follow_events(client, handle);
        }
    });
}

fn refresh_sign_in(client: &Client, handle: &AppHandle<State>) {
    let signed_in = client.signed_in();
    let model = if matches!(signed_in, Ok(true)) { client.model().ok() } else { None };
    handle.update(move |s, _| match signed_in {
        Ok(yes) => {
            s.signed_in = yes;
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
                run.status = describe_tool(data["name"].as_str().unwrap_or_default()).to_owned();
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
                        title: f["title"].as_str().or(f["description"].as_str()).unwrap_or_default().to_owned(),
                        options: f["options"]
                            .as_array()
                            .map(|o| o.iter().filter_map(|x| x["label"].as_str().or(x["value"].as_str()).map(str::to_owned)).collect())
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
    let saved = s.paths.save_cv(&s.cv.text).and_then(|_| s.paths.save_profile(&profile));
    s.profile_note = Some(match saved {
        Ok(()) => "Saved.".into(),
        Err(e) => format!("Could not save: {e}"),
    });
}

/// The person pasted a job link: keep it, then score it.
pub fn add_job(s: &mut State) {
    let url = s.url.text.trim().to_owned();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        s.error = Some("Paste the full link to the job, starting with https://".into());
        return;
    }
    if let Some((existing, _)) = s.jobs.iter().find(|(job, _)| job.url == url) {
        s.selected = Some(existing.id.clone());
        s.url = TextEdit::default();
        return;
    }
    let id = uuid::Uuid::new_v4().simple().to_string()[..10].to_owned();
    let job = Job { id: id.clone(), url, source: "pasted".into(), status: "new".into(), added: store::today(), ..Job::default() };
    if let Err(e) = s.paths.save_job(&job) {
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
        let result = run_score(&client, &handle, &paths, &model, &job_id);
        handle.update(move |s, _| s.finish_score(&job_id, result));
    });
}

/// Runs the scoring skill and checks what it wrote. The file is the result, so a file that does
/// not parse is sent back to the assistant once before giving up.
fn run_score(client: &Client, handle: &AppHandle<State>, paths: &Paths, model: &str, job_id: &str) -> Result<Score, String> {
    let _ = std::fs::remove_file(paths.job_dir(job_id).join("score.json"));
    let session = client.create_session(&format!("Score {job_id}"), model, json!({ "jobID": job_id, "kind": "score" }))?;
    let (id, sid) = (job_id.to_owned(), session.clone());
    handle.update(move |s, _| {
        if let Some(run) = s.runs.iter_mut().find(|r| r.job_id == id) {
            run.session = sid;
        }
    });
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
        let Some((job, _)) = self.jobs.iter().find(|(job, _)| job.id == job_id) else { return };
        let mut job = job.clone();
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
        if let Err(e) = self.paths.save_job(&job) {
            self.error = Some(e);
        }
        self.reload_jobs();
    }
}

/// Send the person's answers back to the assistant and keep them for next time.
pub fn answer_question(s: &mut State, form: &str) {
    let Some(index) = s.questions.iter().position(|q| q.form == form) else { return };
    if s.questions[index].fields.iter().any(|f| f.answer.text.trim().is_empty()) {
        return;
    }
    let question = s.questions.remove(index);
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

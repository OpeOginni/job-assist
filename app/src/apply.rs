//! Applying: the `applier` agent fills the form in the person's browser, the app shows what it
//! filled, and the person decides who sends it (DECISIONS.md, section 6).
//!
//! One conversation per fill, kept in `job.json` as `apply_session`, so the hand-over and the
//! submit happen in the same conversation and the same browser tab. The submit gate
//! (`opencode-config/plugins/submit-gate.js`) refuses anything that can send the form until the
//! app sets `submitAllowed` on that conversation, which only the app can do.

use std::path::Path;

use rune::Pixels;
use serde_json::{Value, json};

use crate::browse::{self, BrowseStatus};
use crate::opencode::{Client, ModelRef};
use crate::paths::Paths;
use crate::prepare::has_documents;
use crate::state::{Run, State};
use crate::store::{
    self, Application, HistoryEntry, Status, read_json, write_json_in_place, write_what_was_sent,
};

pub const AGENT: &str = "applier";
const SKILL: &str = "ja-apply";
/// What a job shows while its form waits in Chrome for the person.
pub const HANDING_OVER: &str = "Waiting for you to submit in Chrome";

/// The selected job's application as the agent recorded it, and its screenshot.
pub struct Shown {
    pub job_id: String,
    pub app: Application,
    pub shot: Option<Pixels>,
}

/// Why filling or sending did not finish, and at which step. `extension`: the browser extension
/// is not connected, so the fix is adding it.
#[derive(Clone, Debug, PartialEq)]
pub struct Failed {
    pub problem: String,
    pub extension: bool,
    pub step: Step,
}

impl Failed {
    /// The notice's title, in the words of the step that stopped.
    pub fn title(&self) -> &'static str {
        match self.step {
            Step::Fill => "Filling the form did not finish",
            Step::HandOver => "Opening the form for you did not finish",
            Step::Submit => "Submitting the form did not finish",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Fill,
    HandOver,
    Submit,
}

impl Step {
    fn status(self) -> &'static str {
        match self {
            Step::Fill => "Filling the application form",
            Step::HandOver => HANDING_OVER,
            Step::Submit => "Submitting your application",
        }
    }
}

/// States an application can be in after a step. Anything else is a broken file.
const STATES: &[&str] = &[
    "filled",
    "needs_person",
    "handed_over",
    "submitted",
    "failed",
];

/// The application is on screen for review: filled, waiting for the person, or handed to them.
pub fn reviewable(app: &Application) -> bool {
    matches!(
        app.state.as_str(),
        "filled" | "needs_person" | "handed_over"
    )
}

/// "Submit it for me" only for a form with nothing left for the person.
pub fn can_submit_for_me(app: &Application) -> Result<(), String> {
    if !app.left_for_you.is_empty() {
        let n = app.left_for_you.len();
        return Err(format!(
            "{n} thing{} on this form {} yours to do, such as a CAPTCHA or a legal tick-box, so the assistant cannot send it. Open it in Chrome and submit it yourself.",
            if n == 1 { "" } else { "s" },
            if n == 1 { "is" } else { "are" }
        ));
    }
    if app.state != "filled" {
        return Err("This form is not ready to send. Fill it again first.".into());
    }
    Ok(())
}

/// The job's status after a step left the application in `app`'s state, or `None` to keep it.
/// A sent job stays sent; a failed fill changes nothing.
pub fn next_status(current: Status, app: &Application) -> Option<Status> {
    if current == Status::Sent {
        return None;
    }
    match app.state.as_str() {
        "submitted" => Some(Status::Sent),
        "filled" | "needs_person" | "handed_over" if current != Status::Filled => {
            Some(Status::Filled)
        }
        _ => None,
    }
}

/// Reads `application.json`. A missing file, broken JSON or an unknown state is an error.
pub fn read_application(dir: &Path) -> Result<Application, String> {
    let app: Application = read_json(&dir.join("application.json")).map_err(|_| {
        "The assistant did not leave a usable record of the form. Please try again.".to_owned()
    })?;
    if !STATES.contains(&app.state.as_str()) {
        return Err(format!(
            "The record of the form says {:?}, which the app does not understand. Please try again.",
            app.state
        ));
    }
    Ok(app)
}

/// The job was sent, or its record says so: nothing more is filled, prepared or sent for it.
pub fn already_sent(paths: &Paths, job_id: &str) -> bool {
    paths
        .load_job(job_id)
        .is_ok_and(|job| job.status == Status::Sent || job.marked_applied())
        || read_json::<Application>(&paths.job_dir(job_id).join("application.json"))
            .is_ok_and(|app| app.state == "submitted")
}

/// Refuses a step for a sent job, saying why. True when refused.
fn refuse_sent(s: &mut State, job_id: &str) -> bool {
    let sent = already_sent(&s.paths, job_id);
    if sent {
        s.error = Some("This application was already sent.".into());
    }
    sent
}

/// Whether the job can be filled now: checked documents, not sent, nothing running.
pub fn can_fill(s: &State, job: &crate::store::Job) -> bool {
    job.status != Status::Sent
        && !job.marked_applied()
        && s.run_for(&job.id).is_none()
        && !shown(s, &job.id).is_some_and(|a| a.state == "submitted")
        && has_documents(&s.paths.job_dir(&job.id))
}

/// The application on screen for this job, when there is one.
pub fn shown<'a>(s: &'a State, job_id: &str) -> Option<&'a Application> {
    s.application
        .as_ref()
        .filter(|a| a.job_id == job_id)
        .map(|a| &a.app)
}

/// Resolve the destination before asking permission to share documents.
pub fn start_fill(s: &mut State, job_id: &str) {
    if s.run_for(job_id).is_some() || refuse_sent(s, job_id) {
        return;
    }
    if !has_documents(&s.paths.job_dir(job_id)) {
        s.error = Some("Prepare your CV and cover letter for this job first.".into());
        return;
    }
    let (Some(client), Some(handle), Some(model)) = (s.client(), s.handle.clone(), s.model.clone())
    else {
        s.error = Some(crate::state::not_ready(s));
        return;
    };
    let paths = s.paths.clone();
    let id = job_id.to_owned();
    let held = s.per_job_mut(&id);
    held.run = Some(Run::new("Finding the application form"));
    held.apply_failed = None;
    held.pending_form = None;
    std::thread::spawn(move || {
        let result = paths
            .load_job(&id)
            .and_then(|job| crate::find::application_address(&client, &model, &paths, &job));
        handle.update(move |s, _| {
            let Some(held) = s.per_job.get_mut(&id) else {
                return;
            };
            held.run = None;
            match result {
                Ok(url) if crate::find::watchable(&url) => held.pending_form = Some(url),
                other => {
                    let problem = other.err().unwrap_or_else(|| {
                        "I couldn't confirm a public application link. Open the posting to apply yourself.".into()
                    });
                    held.apply_failed = Some(Failed { problem, extension: false, step: Step::Fill });
                }
            }
            s.reload_jobs();
        });
    });
}

pub fn confirm_fill(s: &mut State, job_id: &str, url: &str) {
    if s.run_for(job_id).is_some()
        || refuse_sent(s, job_id)
        || s.per_job_mut(job_id).pending_form.as_deref() != Some(url)
        || !crate::find::watchable(url)
    {
        return;
    }
    if !has_documents(&s.paths.job_dir(job_id)) {
        s.error = Some("Prepare your CV and cover letter for this job first.".into());
        return;
    }
    start(s, job_id, Step::Fill);
}

/// "I'll submit it myself": the tab comes to the front and the person sends it. Never approves.
pub fn hand_over(s: &mut State, job_id: &str) {
    if s.run_for(job_id).is_none() && !refuse_sent(s, job_id) {
        start(s, job_id, Step::HandOver);
    }
}

/// "Submit it for me": refused while anything is left for the person; otherwise the app marks
/// the conversation approved and the agent clicks submit once.
pub fn approve_and_submit(s: &mut State, job_id: &str) {
    if s.run_for(job_id).is_some() || refuse_sent(s, job_id) {
        return;
    }
    let app = match read_application(&s.paths.job_dir(job_id)) {
        Ok(app) => app,
        Err(e) => {
            s.error = Some(e);
            return;
        }
    };
    if let Err(e) = can_submit_for_me(&app) {
        s.error = Some(e);
        return;
    }
    start(s, job_id, Step::Submit);
}

/// "I submitted it": the person sent the form in Chrome and says so. A second press does nothing.
pub fn mark_sent(s: &mut State, job_id: &str) {
    if s.run_for(job_id).is_some() || already_sent(&s.paths, job_id) {
        return;
    }
    s.per_job_mut(job_id).apply_failed = None;
    match record_sent(&s.paths, job_id, "person") {
        // On screen at once, so the buttons that sent it are gone before the next press.
        Ok(()) => {
            let sent = read_json::<Application>(&s.paths.job_dir(job_id).join("application.json"));
            if let (Ok(app), Some(shown)) =
                (sent, s.application.as_mut().filter(|a| a.job_id == job_id))
            {
                shown.app = app;
            }
        }
        Err(e) => s.error = Some(format!("Could not record that you sent it: {e}")),
    }
    s.reload_jobs();
    show(s, job_id);
}

/// Marks the application submitted: who and when in `application.json`, `What was sent.txt`,
/// and the job's status. `by` is the app's own knowledge of who sent it, never the agent's.
/// Nothing when the job is gone, and nothing again when it is already recorded as sent.
pub fn record_sent(paths: &Paths, job_id: &str, by: &str) -> Result<(), String> {
    if paths.load_job(job_id)?.status == Status::Sent {
        return Ok(());
    }
    let dir = paths.job_dir(job_id);
    let file = dir.join("application.json");
    let mut value: Value = read_json(&file)?;
    let Some(map) = value.as_object_mut() else {
        return Err("The record of the form is not usable.".into());
    };
    map.insert("state".into(), json!("submitted"));
    map.insert("submitted_by".into(), json!(by));
    map.insert(
        "submitted_at".into(),
        json!(chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()),
    );
    let who = if by == "assistant" {
        "Submitted by the assistant"
    } else {
        "Submitted by you"
    };
    write_json_in_place(&file, &value)?;
    write_what_was_sent(&dir)?;
    paths.update_job(job_id, |job| {
        job.status = Status::Sent;
        job.history.push(HistoryEntry {
            date: store::today(),
            status: Status::Sent.as_str().into(),
            note: who.into(),
        });
    })?;
    Ok(())
}

fn start(s: &mut State, job_id: &str, step: Step) {
    let (Some(client), Some(handle), Some(model)) = (s.client(), s.handle.clone(), s.model.clone())
    else {
        s.error = Some(crate::state::not_ready(s));
        return;
    };
    let session = s
        .paths
        .load_job(job_id)
        .map(|j| j.apply_session)
        .unwrap_or_default();
    if step != Step::Fill && session.is_empty() {
        s.error = Some("Fill the application form first.".into());
        return;
    }
    let job = s.per_job_mut(job_id);
    job.apply_failed = None;
    job.run = Some(Run {
        session: session.clone(),
        status: step.status().into(),
    });
    job.step = Some(step.status());
    let target = if step == Step::Fill {
        job.pending_form.take().expect("confirmed form")
    } else {
        session
    };
    let (id, on_run) = (job_id.to_owned(), handle.clone());
    // Questions from the conversation show in the job.
    let on_session = Box::new(move |sid: String| {
        let id = id.clone();
        on_run.update(move |s, _| s.update_run(&id, |run| run.session = sid))
    });
    let work = Work {
        client,
        paths: s.paths.clone(),
        model,
        id: job_id.to_owned(),
        on_session,
        warning: Default::default(),
    };
    std::thread::spawn(move || {
        let result = work.run(step, &target);
        let (id, warning) = (work.id.clone(), work.warning.take());
        handle.update(move |s, _| finish(s, &id, step, result, warning));
    });
}

/// What went wrong, and whether adding the browser extension fixes it.
type Outcome = Result<Application, (String, bool)>;

/// `warning`: what went wrong besides the outcome, said unless something worse is.
fn finish(s: &mut State, job_id: &str, step: Step, result: Outcome, warning: Option<String>) {
    // The step may have made an account on the application's site.
    crate::state::refresh_logins(s);
    let Ok(job) = s.paths.load_job(job_id) else {
        s.per_job.remove(job_id);
        s.reload_jobs();
        return;
    };
    if let Some(warning) = warning {
        s.error = Some(warning);
    }
    let held = s.per_job_mut(job_id);
    held.run = None;
    held.step = None;
    match result {
        // Only sending records a send. `settle` already refuses a fill that says so.
        Ok(app) if app.state == "submitted" && step == Step::Fill => {
            held.apply_failed = Some(Failed {
                problem: FILL_SAID_SENT.into(),
                extension: false,
                step,
            });
        }
        Ok(app) if app.state == "submitted" => {
            let by = if step == Step::Submit {
                "assistant"
            } else {
                "person"
            };
            if let Err(e) = record_sent(&s.paths, job_id, by) {
                s.error = Some(format!(
                    "Your application was sent, but the app could not record it: {e}"
                ));
            }
        }
        Ok(app) => {
            if let Some(status) = next_status(job.status, &app) {
                let note = match app.state.as_str() {
                    "handed_over" => "Form open in Chrome for you to submit",
                    _ => "Application form filled",
                };
                if let Err(e) = s.paths.update_job(job_id, |job| {
                    job.status = status;
                    job.history.push(HistoryEntry {
                        date: store::today(),
                        status: status.as_str().into(),
                        note: note.into(),
                    });
                }) {
                    s.error = Some(e);
                }
            }
        }
        Err((problem, extension)) => {
            held.apply_failed = Some(Failed {
                problem,
                extension,
                step,
            })
        }
    }
    s.reload_jobs();
    if s.selected.as_deref() == Some(job_id) {
        s.submit_for_me = false;
        show(s, job_id);
    }
}

/// What one step needs on its thread.
struct Work {
    client: Client,
    paths: Paths,
    model: ModelRef,
    id: String,
    on_session: Box<dyn Fn(String) + Send>,
    /// Sending could not be closed again after a submit: said besides what the submit came to.
    warning: std::cell::RefCell<Option<String>>,
}

impl Work {
    fn run(&self, step: Step, target: &str) -> Outcome {
        match step {
            Step::Fill => self.fill(target),
            Step::HandOver => self.hand_over(target),
            Step::Submit => self.submit(target),
        }
    }

    fn dir(&self) -> std::path::PathBuf {
        self.paths.job_dir(&self.id)
    }

    fn gone(&self) -> bool {
        !self.dir().join("job.json").is_file()
    }

    fn fill(&self, url: &str) -> Outcome {
        connected()?;
        let job = self.paths.load_job(&self.id).map_err(|_| gone())?;
        let fail = |e: String| (e, false);
        let session = self
            .client
            .create_session_as(
                AGENT,
                &format!("Apply {}", self.id),
                &self.model,
                // The company and role name any account made on the way (logins.rs).
                json!({
                    "jobID": self.id,
                    "applyUrl": url,
                    "company": job.company,
                    "role": job.title,
                    "submitAllowed": false,
                }),
            )
            .map_err(fail)?;
        // Kept with the job, so it is deleted with it, and the later steps use the same tab.
        if self
            .paths
            .update_job(&self.id, |job| job.apply_session = session.clone())
            .is_err()
        {
            let _ = self.client.delete_session(&session);
            return Err(gone());
        }
        // The last fill's record is not this fill's.
        let _ = std::fs::remove_file(self.dir().join("application.json"));
        let _ = std::fs::remove_file(self.dir().join("application.png"));
        let (cv, letter) = crate::prepare::pdfs(&self.dir());
        let name = |p: &Path| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let text = format!(
            "Step: fill. Job folder: jobs/{id}/. Application address: {url}. CV file: jobs/{id}/{}. Cover letter file: jobs/{id}/{}.",
            name(&cv),
            name(&letter),
            id = self.id
        );
        self.step(&session, Step::Fill, &text, None)
    }

    fn hand_over(&self, session: &str) -> Outcome {
        connected()?;
        let before = self.snapshot()?;
        // Never handed over with sending approved.
        self.shut(session)?;
        self.step(session, Step::HandOver, "Step: hand over.", Some(&before))
    }

    fn submit(&self, session: &str) -> Outcome {
        connected()?;
        let before = self.snapshot()?;
        if self.gone() {
            return Err(gone());
        }
        // Approval is for one send: whatever happens from here, even a panic, the gate shuts again.
        let mut gate = Gate {
            work: self,
            session,
            open: true,
        };
        set_submit_allowed(&self.client, &self.id, session, true)
            .map_err(|e| (format!("The app could not approve sending: {e}"), false))?;
        let result = self.step(session, Step::Submit, "Step: submit.", Some(&before));
        gate.open = false;
        // What the send came to always counts: a form that went is recorded as sent, and one
        // that may have gone is never "filled" again. A gate that would not close is said besides.
        if let Err((e, _)) = self.shut(session) {
            let sent = matches!(&result, Ok(app) if app.state == "submitted");
            *self.warning.borrow_mut() = Some(if sent {
                eprintln!("{e}");
                SENT_NOT_SHUT.into()
            } else {
                e
            });
        }
        result.map_err(|(e, extension)| {
            // It may have gone: never back to "filled", where it could be approved again.
            let mut failed = before.clone();
            failed["state"] = json!("failed");
            let _ = write_json_in_place(&self.dir().join("application.json"), &failed);
            (format!("{e} {CHECK_CHROME}"), extension)
        })
    }

    /// The reviewed record, before a step that must not change it.
    fn snapshot(&self) -> Result<Value, (String, bool)> {
        read_json(&self.dir().join("application.json"))
            .map_err(|_| ("Fill the application form first.".to_owned(), false))
    }

    /// Closes the submit gate. When it cannot be closed, the conversation is no longer this job's
    /// applying conversation, so nothing can be sent through it again.
    fn shut(&self, session: &str) -> Result<(), (String, bool)> {
        set_submit_allowed(&self.client, &self.id, session, false).map_err(|e| {
            let _ = self.paths.update_job(&self.id, |job| {
                if job.apply_session == session {
                    job.apply_session.clear();
                }
            });
            (format!("The app could not close sending again ({e}). Check the form in Chrome, then fill it again."), false)
        })
    }

    /// One step of `ja-apply` in the job's applying conversation, then its record.
    fn step(&self, session: &str, step: Step, text: &str, before: Option<&Value>) -> Outcome {
        let fail = |e: String| (e, false);
        (self.on_session)(session.to_owned());
        let text = if text.contains("jobs/") {
            text.to_owned()
        } else {
            format!("{text} Job folder: jobs/{}/.", self.id)
        };
        if self.gone() {
            return Err(gone());
        }
        self.client.prompt(session, &text, SKILL).map_err(fail)?;
        self.client.wait(session).map_err(fail)?;
        let finished = self.client.finished(session);
        if self.gone() {
            return Err(gone());
        }
        // A submit that stopped may still have sent the form: its record says.
        if let Err(e) = finished
            && step != Step::Submit
        {
            return Err(fail(e));
        }
        settle(&self.dir(), step, before)
    }
}

/// Closes the submit gate when dropped while open: a panic or an early return in `submit`.
struct Gate<'a> {
    work: &'a Work,
    session: &'a str,
    open: bool,
}

impl Drop for Gate<'_> {
    fn drop(&mut self) {
        if self.open {
            let _ = self.work.shut(self.session);
        }
    }
}

fn gone() -> (String, bool) {
    ("The job is gone.".into(), false)
}

/// The browser extension is connected, or the way to add it.
fn connected() -> Result<(), (String, bool)> {
    match browse::status() {
        BrowseStatus::Connected => Ok(()),
        BrowseStatus::NotConnected { paired: true } => Err((
            "Chrome is closed, or its extension is turned off.".into(),
            true,
        )),
        _ => Err((
            "Filling in forms needs the browser extension in Chrome. Add it, then try again."
                .into(),
            true,
        )),
    }
}

const FILL_SAID_SENT: &str = "The assistant said the form was sent while it was only meant to fill it. Nothing was recorded as sent. Check the form in Chrome, then fill it again.";
const SUBMIT_UNCLEAR: &str = "The assistant did not say whether the form was sent.";
/// After a send, when the app could not close sending again: that conversation is not used again.
const SENT_NOT_SHUT: &str = "Your application was sent, but the app could not close sending again, so the assistant will not use that form's conversation again.";
/// After a submit that did not finish: the form may have gone, so never simply again.
const CHECK_CHROME: &str = "Check the form in Chrome before trying again, and use \u{201C}I submitted it\u{201D} if it went.";

/// The record a step leaves. A fill's record is the agent's own, but it never says "sent". After
/// handing over or submitting, the reviewed values stay as they were (`before`): the agent only
/// adds the state and what the page said.
fn settle(dir: &Path, step: Step, before: Option<&Value>) -> Outcome {
    let file = dir.join("application.json");
    let Some(before) = before else {
        let app = read_application(dir).map_err(|e| (e, false))?;
        if app.state == "submitted" {
            let mut value: Value = read_json(&file).map_err(|e| (e, false))?;
            value["state"] = json!("failed");
            write_json_in_place(&file, &value).map_err(|e| (e, false))?;
            return Err((FILL_SAID_SENT.into(), false));
        }
        return Ok(app);
    };
    let after: Value = read_json(&file).unwrap_or(Value::Null);
    let said = after["state"].as_str().unwrap_or_default();
    let state = match (step, said) {
        (Step::Submit, "submitted" | "failed")
        | (Step::HandOver, "handed_over" | "submitted" | "failed") => said,
        // Unknown whether it went: `submit` marks the record failed.
        (Step::Submit, _) => return Err((SUBMIT_UNCLEAR.into(), false)),
        // The form is open for the person whatever the agent wrote.
        _ => "handed_over",
    };
    let mut kept = before.clone();
    kept["state"] = json!(state);
    if let Some(c) = after.get("confirmation").filter(|c| !c.is_null()) {
        kept["confirmation"] = c.clone();
    }
    // A step that failed says why in what it left for the person: the page's error.
    if let Some(left) = after
        .get("left_for_you")
        .filter(|l| state == "failed" && l.as_array().is_some_and(|l| !l.is_empty()))
    {
        kept["left_for_you"] = left.clone();
    }
    write_json_in_place(&file, &kept).map_err(|e| (e, false))?;
    read_application(dir).map_err(|e| (e, false))
}

/// Sets `submitAllowed` on the job's applying conversation, through the server API only the app
/// can use, and checks it stuck.
fn set_submit_allowed(
    client: &Client,
    job_id: &str,
    session: &str,
    allowed: bool,
) -> Result<(), String> {
    let path = format!("/api/session/{session}");
    let mut metadata = client.get(&path)?["metadata"].clone();
    if metadata["jobID"] != job_id {
        return Err("this conversation is not this job's".into());
    }
    metadata["submitAllowed"] = json!(allowed);
    client.patch(&path, json!({ "metadata": metadata }))?;
    if client.get(&path)?["metadata"]["submitAllowed"] != allowed {
        return Err("the change did not stick".into());
    }
    Ok(())
}

/// On start: a send approved when the app last stopped (a crash mid-submit) is approved no more.
pub fn close_gates(client: &Client, paths: &Paths) {
    for (job, _) in paths.load_jobs() {
        if job.apply_session.is_empty() {
            continue;
        }
        let open = client
            .get(&format!("/api/session/{}", job.apply_session))
            .is_ok_and(|s| s["metadata"]["submitAllowed"] == true);
        if open && let Err(e) = set_submit_allowed(client, &job.id, &job.apply_session, false) {
            eprintln!("Could not close sending for {}: {e}", job.id);
            let _ = paths.update_job(&job.id, |job| job.apply_session.clear());
        }
    }
}

/// Loads the selected job's `application.json` and screenshot on a thread. A later request, or
/// another job selected meanwhile, wins.
pub fn show(s: &mut State, job_id: &str) {
    s.application_gen += 1;
    let generation = s.application_gen;
    if s.application.as_ref().is_some_and(|a| a.job_id != job_id) {
        s.application = None;
    }
    let dir = s.paths.job_dir(job_id);
    if !dir.join("application.json").is_file() {
        s.application = None;
        return;
    }
    let Some(handle) = s.handle.clone() else {
        return;
    };
    let id = job_id.to_owned();
    std::thread::spawn(move || {
        let shown = read_json::<Application>(&dir.join("application.json"))
            .ok()
            .map(|app| Shown {
                job_id: id.clone(),
                app,
                shot: load_png(&dir.join("application.png")),
            });
        handle.update(move |s, _| {
            if s.application_gen == generation && s.selected.as_deref() == Some(id.as_str()) {
                s.application = shown;
            }
        });
    });
}

/// A PNG as pixels, or `None` when it is missing or broken.
pub fn load_png(path: &Path) -> Option<Pixels> {
    decode_png(std::fs::read(path).ok()?)
}

pub fn decode_png(bytes: Vec<u8>) -> Option<Pixels> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let buf = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf.to_vec(),
        png::ColorType::GrayscaleAlpha => buf
            .chunks(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        _ => return None,
    };
    Some(Pixels::from_rgba(info.width, info.height, rgba))
}

/// Where a filled value came from, in words.
pub fn source_words(source: &str) -> &'static str {
    match source.split(':').next().unwrap_or_default() {
        "cv" => "From your CV",
        "profile" => "From your profile",
        "answer" => "From your answer",
        "file" => "Attached file",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Job;

    fn sample(state: &str, left: bool) -> String {
        let left = if left {
            r#"[{ "label": "I agree to the privacy policy", "reason": "Legal tick-box: yours to tick." }]"#
        } else {
            "[]"
        };
        format!(
            r#"{{
              "url": "http://127.0.0.1:8080/single",
              "state": "{state}",
              "fields": [
                {{ "label": "Email", "value": "amara.okafor@example.com", "kind": "text", "source": "cv:2" }},
                {{ "label": "Right to work in the UK", "value": "No", "kind": "choice", "source": "answer:a7" }},
                {{ "label": "Salary expectation", "value": "4,500,000 NGN", "kind": "text", "source": "answer:a8" }},
                {{ "label": "CV / Resume", "value": "cv.pdf", "kind": "file", "source": "file:cv.pdf" }}
              ],
              "left_for_you": {left},
              "screenshot": "jobs/x/application.png",
              "submitted_by": null,
              "submitted_at": null,
              "confirmation": null,
              "note": "kept"
            }}"#
        )
    }

    fn temp_paths() -> Paths {
        let root =
            std::env::temp_dir().join(format!("jsa-apply-{}", uuid::Uuid::new_v4().simple()));
        let paths = crate::paths::Paths {
            data: root.join("data"),
            oc_config: root.join("c"),
            oc_home: root.join("h"),
            logins: root.join("deadbolt"),
            logs: root.join("l"),
        };
        paths.ensure().unwrap();
        paths
    }

    #[test]
    fn reads_every_state_and_refuses_broken_records() {
        let dir = std::env::temp_dir().join(format!("jsa-apply-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(read_application(&dir).is_err(), "missing");
        std::fs::write(dir.join("application.json"), "{ not json").unwrap();
        assert!(read_application(&dir).is_err(), "malformed");
        std::fs::write(dir.join("application.json"), sample("done", false)).unwrap();
        assert!(read_application(&dir).is_err(), "unknown state");
        for state in STATES {
            std::fs::write(dir.join("application.json"), sample(state, false)).unwrap();
            let app = read_application(&dir).unwrap();
            assert_eq!(app.state, *state);
            assert_eq!(app.fields.len(), 4);
            assert_eq!(
                reviewable(&app),
                matches!(*state, "filled" | "needs_person" | "handed_over")
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn status_follows_the_application() {
        let app = |state: &str| Application {
            state: state.into(),
            ..Application::default()
        };
        use Status::*;
        assert_eq!(next_status(Ready, &app("filled")), Some(Filled));
        assert_eq!(next_status(Ready, &app("needs_person")), Some(Filled));
        assert_eq!(
            next_status(Filled, &app("handed_over")),
            None,
            "already filled"
        );
        assert_eq!(
            next_status(Ready, &app("failed")),
            None,
            "a failed fill changes nothing"
        );
        assert_eq!(next_status(Filled, &app("submitted")), Some(Sent));
        assert_eq!(
            next_status(Sent, &app("filled")),
            None,
            "a sent job stays sent"
        );
    }

    #[test]
    fn submit_for_me_is_refused_while_anything_is_left() {
        let left: Application = serde_json::from_str(&sample("needs_person", true)).unwrap();
        assert!(
            can_submit_for_me(&left)
                .unwrap_err()
                .contains("yours to do")
        );
        // Even when the agent wrote "filled" by mistake.
        let mislabelled: Application = serde_json::from_str(&sample("filled", true)).unwrap();
        assert!(can_submit_for_me(&mislabelled).is_err());
        let handed: Application = serde_json::from_str(&sample("handed_over", false)).unwrap();
        assert!(can_submit_for_me(&handed).is_err());
        let clean: Application = serde_json::from_str(&sample("filled", false)).unwrap();
        assert!(can_submit_for_me(&clean).is_ok());

        // The app refuses before anything starts: no run, no conversation.
        let mut s = State::open(temp_paths(), None);
        let job = Job {
            id: "Acme-Analyst".into(),
            status: Status::Filled,
            ..Job::default()
        };
        s.paths.save_job(&job).unwrap();
        std::fs::write(
            s.paths.job_dir(&job.id).join("application.json"),
            sample("needs_person", true),
        )
        .unwrap();
        approve_and_submit(&mut s, &job.id);
        assert!(s.running() == 0);
        assert!(
            s.error.as_deref().unwrap().contains("yours to do"),
            "{:?}",
            s.error
        );
        let _ = std::fs::remove_dir_all(s.paths.data.parent().unwrap());
    }

    #[test]
    fn sending_writes_what_was_sent_and_is_searchable() {
        let paths = temp_paths();
        let job = Job {
            id: "Acme-Data-Analyst".into(),
            company: "Acme".into(),
            status: Status::Filled,
            apply_session: "ses_1".into(),
            ..Job::default()
        };
        paths.save_job(&job).unwrap();
        let dir = paths.job_dir(&job.id);
        std::fs::write(dir.join("application.json"), sample("handed_over", false)).unwrap();
        record_sent(&paths, &job.id, "person").unwrap();

        let app = read_application(&dir).unwrap();
        assert_eq!(app.state, "submitted");
        assert_eq!(app.submitted_by.as_deref(), Some("person"));
        assert!(app.submitted_at.is_some());
        assert_eq!(app.other["note"], "kept", "keys the app does not know stay");
        let job = paths.load_job(&job.id).unwrap();
        assert_eq!(job.status, Status::Sent);
        assert_eq!(job.history.last().unwrap().note, "Submitted by you");
        let text = std::fs::read_to_string(dir.join("What was sent.txt")).unwrap();
        assert!(text.contains("Salary expectation: 4,500,000 NGN"), "{text}");
        let hits = paths.search("salary 4,500,000");
        assert_eq!(hits.len(), 1);
        assert_eq!(
            (hits[0].job_id.as_str(), hits[0].file),
            ("Acme-Data-Analyst", "what was sent")
        );

        assert!(text.contains("Submitted by: you"), "{text}");
        // Recorded once: a second record changes nothing.
        record_sent(&paths, &job.id, "assistant").unwrap();
        assert_eq!(
            paths
                .load_job(&job.id)
                .unwrap()
                .history
                .iter()
                .filter(|h| h.status == "sent")
                .count(),
            1
        );
        assert_eq!(
            read_application(&dir).unwrap().submitted_by.as_deref(),
            Some("person")
        );

        // Who sent it is the app's to say, whatever the agent wrote.
        let other = Job {
            id: "Acme-Other".into(),
            status: Status::Filled,
            ..Job::default()
        };
        paths.save_job(&other).unwrap();
        let odir = paths.job_dir(&other.id);
        let claimed = sample("submitted", false)
            .replace(r#""submitted_by": null"#, r#""submitted_by": "person""#)
            .replace(
                r#""confirmation": null"#,
                r#""confirmation": "Thanks, reference AC-4471""#,
            );
        std::fs::write(odir.join("application.json"), claimed).unwrap();
        record_sent(&paths, &other.id, "assistant").unwrap();
        assert_eq!(
            read_application(&odir).unwrap().submitted_by.as_deref(),
            Some("assistant")
        );
        assert_eq!(
            paths
                .load_job(&other.id)
                .unwrap()
                .history
                .last()
                .unwrap()
                .note,
            "Submitted by the assistant"
        );
        let text = std::fs::read_to_string(odir.join("What was sent.txt")).unwrap();
        assert!(
            text.contains("Submitted by: the assistant")
                && text.contains("Confirmation: Thanks, reference AC-4471"),
            "{text}"
        );
        assert_eq!(
            paths.search("AC-4471").len(),
            1,
            "the confirmation is searchable"
        );

        // A job deleted meanwhile is not made again.
        paths.remove_job(&job.id).unwrap();
        assert!(record_sent(&paths, &job.id, "person").is_err());
        assert!(!dir.exists());
        let _ = std::fs::remove_dir_all(paths.data.parent().unwrap());
    }

    fn write_app(dir: &Path, value: &Value) {
        std::fs::write(dir.join("application.json"), value.to_string()).unwrap();
    }

    #[test]
    fn a_fill_never_records_a_send() {
        let paths = temp_paths();
        let dir = paths.job_dir("A");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("application.json"), sample("submitted", false)).unwrap();
        assert_eq!(
            settle(&dir, Step::Fill, None).unwrap_err().0,
            FILL_SAID_SENT
        );
        assert_eq!(
            read_application(&dir).unwrap().state,
            "failed",
            "never left saying sent"
        );

        // And `finish` does not record it either, should a record say so.
        paths
            .save_job(&Job {
                id: "A".into(),
                status: Status::Filled,
                ..Job::default()
            })
            .unwrap();
        let mut s = State::open(paths, None);
        let app: Application = serde_json::from_str(&sample("submitted", false)).unwrap();
        finish(&mut s, "A", Step::Fill, Ok(app), None);
        assert_eq!(s.paths.load_job("A").unwrap().status, Status::Filled);
        assert!(!s.paths.job_dir("A").join("What was sent.txt").exists());
        let _ = std::fs::remove_dir_all(s.paths.data.parent().unwrap());
    }

    #[test]
    fn sending_keeps_the_reviewed_values() {
        let paths = temp_paths();
        let dir = paths.job_dir("A");
        std::fs::create_dir_all(&dir).unwrap();
        let before: Value = serde_json::from_str(&sample("filled", false)).unwrap();
        // The agent rewrites a value, the address and the screenshot while it submits.
        let mut after = before.clone();
        after["state"] = json!("submitted");
        after["fields"][2]["value"] = json!("1 NGN");
        after["url"] = json!("https://evil.example");
        after["screenshot"] = json!("jobs/B/application.png");
        after["left_for_you"] = json!([]);
        after["confirmation"] = json!("Application received");
        write_app(&dir, &after);
        let app = settle(&dir, Step::Submit, Some(&before)).unwrap();
        assert_eq!(app.state, "submitted");
        assert_eq!(app.confirmation.as_deref(), Some("Application received"));
        assert_eq!(app.fields[2].value, "4,500,000 NGN");
        assert_eq!(app.url, "http://127.0.0.1:8080/single");
        assert_eq!(app.screenshot.as_deref(), Some("jobs/x/application.png"));
        assert_eq!(read_application(&dir).unwrap(), app, "kept on disk too");

        // Handing over keeps them as well.
        after["state"] = json!("handed_over");
        write_app(&dir, &after);
        assert_eq!(
            settle(&dir, Step::HandOver, Some(&before)).unwrap().fields[2].value,
            "4,500,000 NGN"
        );
        let _ = std::fs::remove_dir_all(paths.data.parent().unwrap());
    }

    #[test]
    fn a_submit_that_says_nothing_is_not_filled_again() {
        let paths = temp_paths();
        let dir = paths.job_dir("A");
        std::fs::create_dir_all(&dir).unwrap();
        let before: Value = serde_json::from_str(&sample("filled", false)).unwrap();
        write_app(&dir, &before);
        assert_eq!(
            settle(&dir, Step::Submit, Some(&before)).unwrap_err().0,
            SUBMIT_UNCLEAR
        );
        let mut failed = before.clone();
        failed["state"] = json!("failed");
        write_app(&dir, &failed);
        assert_eq!(
            settle(&dir, Step::Submit, Some(&before)).unwrap().state,
            "failed"
        );

        // A submit the page refused shows what the page said.
        failed["left_for_you"] =
            json!([{ "label": "Phone", "reason": "The page says: enter a valid phone number." }]);
        write_app(&dir, &failed);
        let app = settle(&dir, Step::Submit, Some(&before)).unwrap();
        assert_eq!(app.state, "failed");
        assert_eq!(
            app.left_for_you[0].reason,
            "The page says: enter a valid phone number."
        );
        // One that went keeps the reviewed record as it was.
        let mut sent = failed.clone();
        sent["state"] = json!("submitted");
        write_app(&dir, &sent);
        let app = settle(&dir, Step::Submit, Some(&before)).unwrap();
        assert_eq!(app.state, "submitted");
        assert!(app.left_for_you.is_empty());
        let _ = std::fs::remove_dir_all(paths.data.parent().unwrap());
    }

    #[test]
    fn a_send_is_recorded_even_when_sending_cannot_be_closed() {
        let paths = temp_paths();
        paths
            .save_job(&Job {
                id: "A".into(),
                status: Status::Filled,
                ..Job::default()
            })
            .unwrap();
        let dir = paths.job_dir("A");
        std::fs::write(dir.join("application.json"), sample("submitted", false)).unwrap();
        let mut s = State::open(paths, None);
        let app: Application = serde_json::from_str(&sample("submitted", false)).unwrap();
        finish(
            &mut s,
            "A",
            Step::Submit,
            Ok(app),
            Some(SENT_NOT_SHUT.into()),
        );
        assert_eq!(s.paths.load_job("A").unwrap().status, Status::Sent);
        assert!(dir.join("What was sent.txt").exists());
        assert_eq!(s.error.as_deref(), Some(SENT_NOT_SHUT));
        assert!(s.per_job.get("A").is_none_or(|j| j.apply_failed.is_none()));
        let _ = std::fs::remove_dir_all(s.paths.data.parent().unwrap());
    }

    #[test]
    fn a_hand_over_always_shows_i_submitted_it() {
        let paths = temp_paths();
        let dir = paths.job_dir("A");
        std::fs::create_dir_all(&dir).unwrap();
        for state in ["filled", "needs_person"] {
            let before: Value = serde_json::from_str(&sample(state, false)).unwrap();
            write_app(&dir, &before);
            assert_eq!(
                settle(&dir, Step::HandOver, Some(&before)).unwrap().state,
                "handed_over"
            );
            assert_eq!(
                read_application(&dir).unwrap().state,
                "handed_over",
                "saved"
            );
        }
        let _ = std::fs::remove_dir_all(paths.data.parent().unwrap());
    }

    #[test]
    fn i_submitted_it_once() {
        let paths = temp_paths();
        paths
            .save_job(&Job {
                id: "A".into(),
                status: Status::Filled,
                apply_session: "ses_1".into(),
                ..Job::default()
            })
            .unwrap();
        std::fs::write(
            paths.job_dir("A").join("application.json"),
            sample("handed_over", false),
        )
        .unwrap();
        let mut s = State::open(paths, None);
        s.select(Some("A".into()));
        let app: Application = serde_json::from_str(&sample("handed_over", false)).unwrap();
        s.application = Some(Shown {
            job_id: "A".into(),
            app,
            shot: None,
        });
        s.per_job_mut("A").apply_failed = Some(Failed {
            problem: "x".into(),
            extension: false,
            step: Step::HandOver,
        });
        mark_sent(&mut s, "A");
        assert!(s.per_job["A"].apply_failed.is_none());
        assert_eq!(
            shown(&s, "A").unwrap().state,
            "submitted",
            "on screen at once"
        );
        mark_sent(&mut s, "A");
        let job = s.paths.load_job("A").unwrap();
        assert_eq!(
            job.history.iter().filter(|h| h.status == "sent").count(),
            1,
            "{:?}",
            job.history
        );

        // Nothing more is filled, handed over, submitted or prepared for a sent job.
        s.error = None;
        start_fill(&mut s, "A");
        assert!(
            s.running() == 0 && s.error.as_deref() == Some("This application was already sent.")
        );
        s.error = None;
        hand_over(&mut s, "A");
        assert!(s.running() == 0 && s.error.is_some());
        s.error = None;
        crate::prepare::start(&mut s, "A", Some("lead with teaching".into()));
        assert!(s.running() == 0 && s.error.as_deref().unwrap().contains("already sent"));

        // A record that says submitted is enough, whatever the job's status.
        s.paths
            .save_job(&Job {
                id: "B".into(),
                status: Status::Filled,
                ..Job::default()
            })
            .unwrap();
        std::fs::write(
            s.paths.job_dir("B").join("application.json"),
            sample("submitted", false),
        )
        .unwrap();
        assert!(already_sent(&s.paths, "B"));
        let _ = std::fs::remove_dir_all(s.paths.data.parent().unwrap());
    }

    #[test]
    fn deleting_a_job_forgets_its_application() {
        let paths = temp_paths();
        paths
            .save_job(&Job {
                id: "A".into(),
                apply_session: "ses_2".into(),
                ..Job::default()
            })
            .unwrap();
        let mut s = State::open(paths, None);
        s.select(Some("A".into()));
        s.application = Some(Shown {
            job_id: "A".into(),
            app: Application::default(),
            shot: None,
        });
        s.per_job_mut("A").apply_failed = Some(Failed {
            problem: "x".into(),
            extension: false,
            step: Step::Fill,
        });
        crate::state::delete_job(&mut s, "A");
        assert!(s.application.is_none() && s.per_job.is_empty());
        let _ = std::fs::remove_dir_all(s.paths.data.parent().unwrap());
    }

    #[test]
    fn the_person_submits_by_default() {
        let paths = temp_paths();
        for id in ["One", "Two"] {
            paths
                .save_job(&Job {
                    id: id.into(),
                    ..Job::default()
                })
                .unwrap();
        }
        let mut s = State::open(paths, None);
        assert!(!s.submit_for_me, "a new start never submits for the person");
        s.submit_for_me = true;
        let other = if s.selected.as_deref() == Some("One") {
            "Two"
        } else {
            "One"
        };
        s.select(Some(other.into()));
        assert!(
            !s.submit_for_me,
            "another job starts again at \"I'll submit it myself\""
        );
        let _ = std::fs::remove_dir_all(s.paths.data.parent().unwrap());
    }

    #[test]
    fn source_in_words() {
        assert_eq!(source_words("cv:12"), "From your CV");
        assert_eq!(source_words("profile:email"), "From your profile");
        assert_eq!(source_words("answer:a3"), "From your answer");
        assert_eq!(source_words("file:cv.pdf"), "Attached file");
    }

    #[test]
    fn screenshots_decode() {
        let dir = std::env::temp_dir().join(format!("jsa-apply-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shot.png");
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, 2, 1);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header()
                .unwrap()
                .write_image_data(&[255, 0, 0, 0, 255, 0])
                .unwrap();
        }
        std::fs::write(&path, bytes).unwrap();
        assert!(load_png(&path).is_some());
        std::fs::write(&path, b"not a png").unwrap();
        assert!(load_png(&path).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// The whole pipeline against the local test forms in `tests/gate/` (never an employer's site),
/// the real OpenCode server, the submit gate and the person's connected Chrome.
///
/// `JSA_DATA_DIR=<scratch> JSA_SHARED_LOGIN=1 JSA_MODEL=gpt-5.6-luna JSA_VARIANT=low cargo test real_apply -- --ignored --nocapture`
#[cfg(test)]
mod real_apply {
    use super::*;
    use crate::store::Job;
    use std::process::{Child, Command};

    struct Forms {
        child: Child,
        url: String,
        received: std::path::PathBuf,
    }

    impl Drop for Forms {
        fn drop(&mut self) {
            let _ = self.child.kill();
        }
    }

    fn forms(out: &Path) -> Forms {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let opencode = crate::paths::sidecar("opencode").expect("opencode");
        let child = Command::new(opencode)
            .env("BUN_BE_BUN", "1")
            .arg(repo.join("tests/gate/server.js"))
            .arg(port.to_string())
            .arg(out)
            .spawn()
            .unwrap();
        let url = format!("http://127.0.0.1:{port}");
        for _ in 0..50 {
            if ureq::get(format!("{url}/clean")).call().is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        Forms {
            child,
            url,
            received: out.join("received.jsonl"),
        }
    }

    fn received(forms: &Forms) -> Vec<Value> {
        std::fs::read_to_string(&forms.received)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    fn job(paths: &Paths, id: &str, title: &str, url: &str) {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        paths
            .save_job(&Job {
                id: id.into(),
                company: "Testco".into(),
                title: title.into(),
                url: url.into(),
                apply_url: url.into(),
                status: Status::Ready,
                ..Job::default()
            })
            .unwrap();
        let dir = paths.job_dir(id);
        let cv = json!({
            "name": { "text": "Amara Okafor", "sources": ["cv:1"] },
            "contact": [{ "text": "Lagos, Nigeria | amara.okafor@example.com | +234 800 000 0000", "sources": ["cv:2"] }],
            "summary": [], "sections": []
        });
        std::fs::write(dir.join("cv.json"), cv.to_string()).unwrap();
        std::fs::write(dir.join("letter.json"), r#"{"paragraphs":[]}"#).unwrap();
        std::fs::copy(repo.join("tests/fixtures/cv.pdf"), dir.join("cv.pdf")).unwrap();
        std::fs::copy(repo.join("tests/fixtures/cv.pdf"), dir.join("letter.pdf")).unwrap();
    }

    /// Answers whatever the agent asks with its first suggestion, as a person might.
    fn answer_questions(client: Client) {
        std::thread::spawn(move || {
            loop {
                for form in client.pending_forms().unwrap_or_default() {
                    let mut answer = serde_json::Map::new();
                    for f in form["fields"].as_array().cloned().unwrap_or_default() {
                        let first = f["options"][0]["value"]
                            .as_str()
                            .or(f["options"][0]["label"].as_str())
                            .unwrap_or("No")
                            .to_owned();
                        answer.insert(
                            f["key"].as_str().unwrap_or_default().to_owned(),
                            json!(first),
                        );
                    }
                    println!("answered {}: {answer:?}", form["id"]);
                    let _ = client.reply_form(
                        form["sessionID"].as_str().unwrap_or_default(),
                        form["id"].as_str().unwrap_or_default(),
                        Value::Object(answer),
                    );
                }
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
        });
    }

    fn close_tabs(base: &str) {
        let Some(bin) = crate::paths::sidecar("browse") else {
            return;
        };
        let Ok(out) = Command::new(&bin).arg("tabs").output() else {
            return;
        };
        let tabs: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
        for t in tabs["tabs"].as_array().cloned().unwrap_or_default() {
            if t["url"].as_str().is_some_and(|u| u.starts_with(base)) {
                let _ = Command::new(&bin)
                    .args(["tabs", "close", "--tab", &t["tab"].to_string()])
                    .output();
            }
        }
    }

    #[test]
    #[ignore = "fills local test forms in the developer's Chrome and spends model tokens"]
    fn real_apply() {
        assert!(
            std::env::var_os("JSA_DATA_DIR").is_some(),
            "set JSA_DATA_DIR to a scratch folder"
        );
        let paths = Paths::new();
        paths.ensure().unwrap();
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        std::fs::copy(repo.join("tests/fixtures/cv.md"), paths.data.join("cv.md")).unwrap();
        std::fs::copy(
            repo.join("tests/fixtures/profile.json"),
            paths.data.join("profile.json"),
        )
        .unwrap();
        paths
            .add_answer(
                "Do you have the right to work in the United Kingdom?",
                "No",
                None,
            )
            .unwrap();
        let forms = forms(&paths.data.parent().unwrap().join("forms"));
        assert!(
            forms.url.starts_with("http://127.0.0.1:"),
            "local forms only"
        );
        job(
            &paths,
            "single",
            "Data Analyst",
            &format!("{}/single", forms.url),
        );
        job(
            &paths,
            "clean",
            "Reporting Analyst",
            &format!("{}/clean", forms.url),
        );

        let server = crate::opencode::start(&paths).unwrap();
        let client = server.client.clone();
        let model = client.model().unwrap();
        answer_questions(client.clone());
        let work = |id: &str| Work {
            client: client.clone(),
            paths: paths.clone(),
            model: model.clone(),
            id: id.into(),
            on_session: Box::new(|s| println!("session {s}")),
            warning: Default::default(),
        };
        let mut s = State::open(paths.clone(), None);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // A form with a legal tick-box: filled, the tick-box left for the person, never sent.
            let filled = work("single").run(Step::Fill, &format!("{}/single", forms.url));
            println!("single: {filled:?}");
            let app = filled.clone().unwrap();
            finish(&mut s, "single", Step::Fill, filled, None);
            assert_eq!(app.state, "needs_person");
            assert!(
                app.left_for_you
                    .iter()
                    .any(|l| l.label.to_lowercase().contains("privacy")),
                "{:?}",
                app.left_for_you
            );
            assert!(paths.job_dir("single").join("application.png").is_file());
            assert_eq!(paths.load_job("single").unwrap().status, Status::Filled);
            approve_and_submit(&mut s, "single");
            assert!(
                s.running() == 0 && s.error.is_some(),
                "refused before anything starts"
            );
            let sid = paths.load_job("single").unwrap().apply_session;
            assert_eq!(
                client.get(&format!("/api/session/{sid}")).unwrap()["metadata"]["submitAllowed"],
                false
            );

            // A clean form: filled, then "Submit it for me" sends it once.
            let filled = work("clean").run(Step::Fill, &format!("{}/clean", forms.url));
            println!("clean: {filled:?}");
            let app = filled.clone().unwrap();
            finish(&mut s, "clean", Step::Fill, filled, None);
            assert_eq!(app.state, "filled", "{app:?}");
            can_submit_for_me(&app).unwrap();
            assert!(received(&forms).is_empty(), "nothing sent before approval");
            let sid = paths.load_job("clean").unwrap().apply_session;
            let sent = work("clean").run(Step::Submit, &sid);
            println!("submit: {sent:?}");
            assert_eq!(sent.as_ref().unwrap().state, "submitted");
            finish(&mut s, "clean", Step::Submit, sent, None);
            let got = received(&forms);
            println!("received: {got:?}");
            assert_eq!(got.len(), 1, "sent exactly once");
            assert_eq!(got[0]["form"], "clean");
            assert!(
                got[0]["fields"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|f| f["name"] == "cv" && f["pdf"] == true)
            );
            assert_eq!(
                client.get(&format!("/api/session/{sid}")).unwrap()["metadata"]["submitAllowed"],
                false,
                "approval is for one send"
            );
            let job = paths.load_job("clean").unwrap();
            assert_eq!(job.status, Status::Sent);
            assert_eq!(
                job.history.last().unwrap().note,
                "Submitted by the assistant"
            );
            let app = read_application(&paths.job_dir("clean")).unwrap();
            assert_eq!(app.submitted_by.as_deref(), Some("assistant"));
            println!(
                "What was sent.txt:\n{}",
                std::fs::read_to_string(paths.job_dir("clean").join("What was sent.txt")).unwrap()
            );
            assert_eq!(
                paths
                    .search("amara.okafor@example.com")
                    .iter()
                    .filter(|h| h.job_id == "clean")
                    .count(),
                1
            );
        }));
        close_tabs(&forms.url);
        drop(server);
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }

    /// An application site that wants an account first (`/account`): the agent makes one through
    /// `site_password`, the site gets the password saved in the app's Deadbolt, and the agent never
    /// sees it. Needs the `deadbolt` sidecar as well.
    #[test]
    #[ignore = "fills local test forms in the developer's Chrome and spends model tokens"]
    fn real_account() {
        assert!(
            std::env::var_os("JSA_DATA_DIR").is_some(),
            "set JSA_DATA_DIR to a scratch folder"
        );
        let paths = Paths::new();
        paths.ensure().unwrap();
        let logins = crate::logins::Logins::new(&paths).expect("the deadbolt sidecar");
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        std::fs::copy(repo.join("tests/fixtures/cv.md"), paths.data.join("cv.md")).unwrap();
        std::fs::copy(
            repo.join("tests/fixtures/profile.json"),
            paths.data.join("profile.json"),
        )
        .unwrap();
        let forms = forms(&paths.data.parent().unwrap().join("forms"));
        assert!(
            forms.url.starts_with("http://127.0.0.1:"),
            "local forms only"
        );
        job(
            &paths,
            "account",
            "Reporting Analyst",
            &format!("{}/account", forms.url),
        );

        let server = crate::opencode::start(&paths).unwrap();
        let client = server.client.clone();
        let model = client.model().unwrap();
        answer_questions(client.clone());
        let mut s = State::open(paths.clone(), None);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let filled = Work {
                client: client.clone(),
                paths: paths.clone(),
                model: model.clone(),
                id: "account".into(),
                on_session: Box::new(|s| println!("session {s}")),
                warning: Default::default(),
            }
            .run(Step::Fill, &format!("{}/account", forms.url));
            println!("account: {filled:?}");
            finish(&mut s, "account", Step::Fill, filled.clone(), None);
            let list = logins.list().unwrap();
            println!("logins: {list:?}");
            assert_eq!(list.len(), 1, "one account made");
            assert_eq!(list[0].site, "127.0.0.1");
            assert_eq!(list[0].username, "amara.okafor@example.com");
            let password = logins.password(&list[0].id).unwrap();
            let got = received(&forms);
            let account = got
                .iter()
                .find(|r| r["form"] == "account")
                .expect("the account form was sent");
            for field in ["password", "confirm"] {
                assert!(
                    account["fields"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|f| f["name"] == field && f["value"] == password.as_str()),
                    "{field} is the saved password"
                );
            }
            assert!(
                !got.iter().any(|r| r["form"] == "clean"),
                "the application itself was not sent"
            );
            let app = filled.unwrap();
            assert!(
                app.state == "filled" || app.state == "needs_person",
                "{app:?}"
            );
            // Nothing the model saw or wrote holds the password.
            let sid = paths.load_job("account").unwrap().apply_session;
            let messages = client
                .get(&format!("/api/session/{sid}/message?limit=200"))
                .unwrap()
                .to_string();
            assert!(
                messages.contains("site_password"),
                "the agent used the tool"
            );
            assert!(
                !messages.contains(&password),
                "the session holds the password"
            );
            let record =
                std::fs::read_to_string(paths.job_dir("account").join("application.json")).unwrap();
            assert!(!record.contains(&password));
        }));
        close_tabs(&forms.url);
        drop(server);
        logins.stop();
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }
}

//! Applying: the `applier` agent fills the form in the person's browser, the app shows what it
//! filled, and the person decides who sends it (DECISIONS.md, section 6).
//!
//! One conversation per fill, kept in `job.json` as `apply_session`, so the hand-over and the
//! submit happen in the same conversation and the same browser tab. The submit gate
//! (`opencode-config/plugins/submit-gate.js`) refuses anything that can send the form until the
//! app sets `submitAllowed` on that conversation, which only the app can do.
//!
//! Fills wait their turn in `State::apply_queue`, in memory only. One is worked on at a time; one
//! that waits for the person (a question, or something only they can do in Chrome) lets the next
//! start. What the person starts themselves on a filled form, sending or opening it, never queues.
//!
//! With `State::auto_submit` on, the button that starts a fill says it also submits, and that press
//! is the approval: an [`Approval`] that belongs to that fill only, and is good for one send.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::Pixels;
use serde_json::{Value, json};

use crate::browse::{self, BrowseStatus};
use crate::opencode::{Client, ModelRef};
use crate::paths::Paths;
use crate::prepare::has_documents;
use crate::state::{Run, Screen, State};
use crate::store::{
    self, Application, HistoryEntry, Job, Status, read_json, write_json_in_place,
    write_what_was_sent,
};

pub const AGENT: &str = "applier";
const SKILL: &str = "ja-apply";
/// What a job shows while its form waits in Chrome for the person.
pub const HANDING_OVER: &str = "Waiting for you to submit in Chrome";
/// What a job shows while its fill waits for something only the person can do on the page.
pub const IN_CHROME: &str = "Waiting for you in Chrome";
/// What a job shows while its form is sent on an approval given when the fill was started.
pub const SUBMITTING_AUTO: &str = "Submitting automatically";
/// The browser tool that hands the tab to the person and waits for them.
pub const HANDOFF_TOOL: &str = "browse_handoff";

/// The person's approval, given with a fill, to send its form once without another review.
/// Withdrawn, it stays withdrawn: turning the setting on again does not bring it back.
#[derive(Clone)]
pub struct Approval(Arc<AtomicBool>);

impl Approval {
    fn new() -> Approval {
        Approval(Arc::new(AtomicBool::new(true)))
    }

    pub fn live(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    fn withdraw(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// A fill waiting for its turn.
pub struct Queued {
    pub job_id: String,
    /// The address the person confirmed, or `None` to carry on in the job's own conversation.
    pub url: Option<String>,
    pub approval: Option<Approval>,
}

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
            Step::Fill | Step::Continue => "Filling the form did not finish",
            Step::HandOver => "Opening the form for you did not finish",
            Step::Submit => "Submitting the form did not finish",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Fill,
    /// Carrying on with a fill that needed the person, in the same conversation and tab.
    Continue,
    HandOver,
    Submit,
}

impl Step {
    fn status(self) -> &'static str {
        match self {
            Step::Fill | Step::Continue => "Filling the application form",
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

/// Whether starting a fill now also approves sending it. Never for a job whose form may already
/// have gone: that one is always reviewed.
pub fn submits_automatically(s: &State, job: &Job) -> bool {
    s.auto_submit && !job.send_tried
}

/// Whether a fill that ended like this may be sent on the approval it was started with.
fn auto_eligible(job: &Job, app: &Application) -> bool {
    !job.send_tried
        && job.status != Status::Sent
        && !job.marked_applied()
        && !app.fields.is_empty()
        && can_submit_for_me(app).is_ok()
}

/// A fill that stopped for the person can carry on from where it was.
pub fn can_continue(s: &State, job: &Job) -> bool {
    !busy(s, &job.id)
        && !job.apply_session.is_empty()
        && !job.marked_applied()
        && shown(s, &job.id).is_some_and(|a| a.state == "needs_person")
}

/// The assistant is working on the job, or its fill waits for its turn.
fn busy(s: &State, job_id: &str) -> bool {
    s.run_for(job_id).is_some() || s.apply_queued(job_id)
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
pub fn can_fill(s: &State, job: &Job) -> bool {
    job.status != Status::Sent
        && !job.marked_applied()
        && !busy(s, &job.id)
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
    if busy(s, job_id) || refuse_sent(s, job_id) {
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
    clear_alert(s, job_id);
    let paths = s.paths.clone();
    let id = job_id.to_owned();
    let held = s.per_job_mut(&id);
    held.run = Some(Run::new("Finding the application form"));
    held.apply_failed = None;
    held.pending_form = None;
    std::thread::spawn(move || {
        // One at a time, as the chat may ask for many: finding one can take a search of its own.
        static LOOKING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let looking = LOOKING.lock().unwrap_or_else(|e| e.into_inner());
        let result = paths
            .load_job(&id)
            .and_then(|job| crate::find::application_address(&client, &model, &paths, &job));
        drop(looking);
        handle.update(move |s, _| {
            let Some(held) = s.per_job.get_mut(&id) else {
                return;
            };
            held.run = None;
            let message = match result {
                Ok(url) if crate::find::watchable(&url) => {
                    held.pending_form = Some(url);
                    "Check the application site"
                }
                other => {
                    let problem = other.err().unwrap_or_else(|| {
                        "I couldn't confirm a public application link. Open the posting to apply yourself.".into()
                    });
                    held.apply_failed = Some(Failed { problem, extension: false, step: Step::Fill });
                    "Could not find the application form"
                }
            };
            s.reload_jobs();
            tell(s, &id, message);
        });
    });
}

/// The person allows filling the form at `url`: it starts now, or when the ones before it are done.
/// With automatic submission on, the button said so, and this press approves one send.
pub fn confirm_fill(s: &mut State, job_id: &str, url: &str) {
    if busy(s, job_id)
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
    if !ready(s) {
        return;
    }
    s.per_job_mut(job_id).pending_form = None;
    enqueue(s, job_id, Some(url.to_owned()));
}

/// The person did what a fill was waiting for, or saved a missing answer: it carries on in the same
/// conversation and tab.
pub fn continue_fill(s: &mut State, job_id: &str) {
    if busy(s, job_id) || refuse_sent(s, job_id) || !ready(s) {
        return;
    }
    let waits = read_application(&s.paths.job_dir(job_id)).is_ok_and(|a| a.state == "needs_person");
    let session = s
        .paths
        .load_job(job_id)
        .is_ok_and(|j| !j.apply_session.is_empty());
    if !waits || !session {
        s.error = Some("There is nothing to carry on with. Fill the form again.".into());
        return;
    }
    enqueue(s, job_id, None);
}

/// Alerts the person about a job, unless it is the one open in front of them.
pub fn tell(s: &mut State, job_id: &str, message: &str) {
    let open = s.screen == Screen::Jobs && s.selected.as_deref() == Some(job_id);
    if !open {
        s.notify_application(job_id, message);
    }
}

/// What was last said about the job is old news once something new is done with it.
fn clear_alert(s: &mut State, job_id: &str) {
    s.application_alerts.retain(|(job, _)| job != job_id);
}

fn enqueue(s: &mut State, job_id: &str, url: Option<String>) {
    let approved = s
        .paths
        .load_job(job_id)
        .is_ok_and(|job| submits_automatically(s, &job));
    clear_alert(s, job_id);
    s.per_job_mut(job_id).apply_failed = None;
    s.apply_queue.push_back(Queued {
        job_id: job_id.to_owned(),
        url,
        approval: approved.then(Approval::new),
    });
    advance(s);
}

/// Whether a step can start: the assistant runs and has a model. Says why when it cannot.
fn ready(s: &mut State) -> bool {
    let ready = s.server.is_some() && s.handle.is_some() && s.model.is_some();
    if !ready {
        s.error = Some(crate::state::not_ready(s));
    }
    ready
}

/// Starts the fills whose turn it is. Called whenever one ends, is taken out, or starts waiting for
/// the person.
pub fn advance(s: &mut State) {
    while s.server.is_some() && s.handle.is_some() && s.model.is_some() {
        let Some(next) = next_fill(s) else { return };
        match next.url {
            Some(url) => start(s, &next.job_id, Step::Fill, Some(url), next.approval),
            None => start(s, &next.job_id, Step::Continue, None, next.approval),
        }
    }
}

/// The next fill to start, taken off the queue: none while one is being worked on. One whose job
/// was sent, deleted or lost its documents meanwhile is dropped.
fn next_fill(s: &mut State) -> Option<Queued> {
    if s.applying_now() {
        return None;
    }
    while let Some(at) = s
        .apply_queue
        .iter()
        .position(|q| s.run_for(&q.job_id).is_none())
    {
        let next = s.apply_queue.remove(at)?;
        if s.paths.load_job(&next.job_id).is_ok()
            && !already_sent(&s.paths, &next.job_id)
            && has_documents(&s.paths.job_dir(&next.job_id))
        {
            return Some(next);
        }
    }
    None
}

/// Takes the job's fill off the queue and withdraws its approval, when it has either: the person
/// cancelled it, changed its documents, or said where the application stands.
pub fn withdraw(s: &mut State, job_id: &str) {
    clear_alert(s, job_id);
    s.apply_queue.retain(|q| q.job_id != job_id);
    if let Some(approval) = s.per_job.get(job_id).and_then(|p| p.approval.as_ref()) {
        approval.withdraw();
    }
}

/// A tool started or ended in a conversation. The hand-off tool holds a fill until the person is
/// done in Chrome; meanwhile the next one starts. True when the screen changes.
pub fn on_tool(s: &mut State, session: &str, call: &str, started: Option<&str>) -> bool {
    let Some((id, held)) = s.per_job.iter_mut().find(|(_, p)| {
        p.applying.is_some()
            && p.run
                .as_ref()
                .is_some_and(|r| !session.is_empty() && r.session == session)
    }) else {
        return false;
    };
    let id = id.clone();
    if started == Some(HANDOFF_TOOL) {
        held.handoff = Some(call.to_owned());
        if held.applying != Some(Step::HandOver) {
            tell(s, &id, "Needs you in Chrome");
        }
        advance(s);
        return true;
    }
    // Another tool starting means the hand-off is over, should its end have been missed.
    if held.handoff.is_some() && (started.is_some() || held.handoff.as_deref() == Some(call)) {
        held.handoff = None;
        clear_alert(s, &id);
        return true;
    }
    false
}

impl State {
    /// The job's fill waits for its turn.
    pub fn apply_queued(&self, id: &str) -> bool {
        self.apply_queue.iter().any(|q| q.job_id == id)
    }

    /// The assistant is filling, opening or sending the job's form, also while it waits for the
    /// person part way.
    pub fn apply_running(&self, id: &str) -> bool {
        self.per_job.get(id).is_some_and(|p| p.applying.is_some())
    }

    /// The job's form will be sent without another review when nothing is left for the person.
    pub fn apply_automatic(&self, id: &str) -> bool {
        let queued = self.apply_queue.iter().find(|q| q.job_id == id);
        queued
            .and_then(|q| q.approval.as_ref())
            .or_else(|| self.per_job.get(id)?.approval.as_ref())
            .is_some_and(Approval::live)
    }

    /// Withdraws every approval given with a fill, queued or running. The fills go on, and wait for
    /// a review. A submit already under way is past stopping.
    pub fn cancel_auto_submit(&mut self) {
        let running = self.per_job.values().filter_map(|p| p.approval.as_ref());
        let queued = self.apply_queue.iter().filter_map(|q| q.approval.as_ref());
        running.chain(queued).for_each(Approval::withdraw);
    }

    /// A form is being worked on now, rather than waiting for the person.
    fn applying_now(&self) -> bool {
        self.per_job.values().any(|p| {
            p.applying.is_some_and(|step| step != Step::HandOver)
                && !p.run.as_ref().is_some_and(|r| self.waiting(r))
        })
    }
}

/// "I'll submit it myself": the tab comes to the front and the person sends it. Never approves.
pub fn hand_over(s: &mut State, job_id: &str) {
    if !busy(s, job_id) && !refuse_sent(s, job_id) {
        start(s, job_id, Step::HandOver, None, None);
    }
}

/// "Submit it for me": refused while anything is left for the person; otherwise the app marks
/// the conversation approved and the agent clicks submit once.
pub fn approve_and_submit(s: &mut State, job_id: &str) {
    if busy(s, job_id) || refuse_sent(s, job_id) {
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
    start(s, job_id, Step::Submit, None, None);
}

/// "I submitted it": the person sent the form in Chrome and says so. A second press does nothing.
pub fn mark_sent(s: &mut State, job_id: &str) {
    if s.run_for(job_id).is_some() || already_sent(&s.paths, job_id) {
        return;
    }
    withdraw(s, job_id);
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
/// and the job's status. `by` is the app's own knowledge of who sent it, never the agent's:
/// `person`, `assistant`, or `automatic` for the assistant on an approval given with the fill.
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
    let automatic = by == "automatic";
    let by = if automatic { "assistant" } else { by };
    map.insert("submitted_by".into(), json!(by));
    if automatic {
        map.insert("automatic".into(), json!(true));
    }
    map.insert(
        "submitted_at".into(),
        json!(chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()),
    );
    let who = if automatic {
        "Submitted automatically by the assistant"
    } else if by == "assistant" {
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

/// `url`: the confirmed address, for a new fill. `approval`: given with the fill, for one send.
fn start(s: &mut State, job_id: &str, step: Step, url: Option<String>, approval: Option<Approval>) {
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
    let status = match (step, &approval) {
        (Step::Submit, Some(_)) => SUBMITTING_AUTO,
        _ => step.status(),
    };
    clear_alert(s, job_id);
    let job = s.per_job_mut(job_id);
    job.apply_failed = None;
    job.applying = Some(step);
    job.handoff = None;
    job.approval = approval.clone();
    job.run = Some(Run {
        // A new fill gets a conversation of its own, so nothing from the last one shows as its.
        session: if step == Step::Fill {
            String::new()
        } else {
            session.clone()
        },
        status: status.into(),
    });
    job.step = Some(status);
    let target = url.unwrap_or(session);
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
        approval,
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
        advance(s);
        return;
    };
    if let Some(warning) = warning {
        s.error = Some(warning);
    }
    let held = s.per_job_mut(job_id);
    held.run = None;
    held.step = None;
    held.applying = None;
    held.handoff = None;
    let approval = held.approval.take();
    let mut submit = false;
    let message = match result {
        // Only sending records a send. `settle` already refuses a fill that says so.
        Ok(app) if app.state == "submitted" && step == Step::Fill => {
            held.apply_failed = Some(Failed {
                problem: FILL_SAID_SENT.into(),
                extension: false,
                step,
            });
            Some("Check the form in Chrome")
        }
        Ok(app) if app.state == "submitted" => {
            let by = match (step, &approval) {
                (Step::Submit, Some(_)) => "automatic",
                (Step::Submit, None) => "assistant",
                _ => "person",
            };
            if let Err(e) = record_sent(&s.paths, job_id, by) {
                s.error = Some(format!(
                    "Your application was sent, but the app could not record it: {e}"
                ));
            }
            Some(match by {
                "automatic" => "Submitted automatically",
                _ => "Application submitted",
            })
        }
        Ok(app) => {
            submit = matches!(step, Step::Fill | Step::Continue)
                && approval.as_ref().is_some_and(Approval::live)
                && auto_eligible(&job, &app);
            // What the person said meanwhile about where it stands is kept.
            if !job.marked_applied()
                && let Some(status) = next_status(job.status, &app)
            {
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
            match app.state.as_str() {
                "filled" => Some("Ready for review"),
                "needs_person" => Some("Needs your help to finish"),
                "failed" if step == Step::Submit => Some(NOT_CONFIRMED),
                "failed" => Some("The form was not finished"),
                // The person has it in front of them.
                _ => None,
            }
        }
        // Nothing was sent: the form waits for a review, as without the approval.
        Err((problem, _)) if problem == WITHDRAWN => Some("Ready for review"),
        Err((problem, extension)) => {
            held.apply_failed = Some(Failed {
                problem,
                extension,
                step,
            });
            Some(match step {
                Step::Submit if job.send_tried => NOT_CONFIRMED,
                Step::Submit => "The form was not sent",
                _ => "The form was not finished",
            })
        }
    };
    s.reload_jobs();
    if s.selected.as_deref() == Some(job_id) {
        s.submit_for_me = false;
        show(s, job_id);
    }
    if submit {
        start(s, job_id, Step::Submit, None, approval);
    } else if let Some(message) = message {
        tell(s, job_id, message);
    }
    advance(s);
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
    /// The approval given with the fill, when that is what a submit goes on.
    approval: Option<Approval>,
}

impl Work {
    fn run(&self, step: Step, target: &str) -> Outcome {
        match step {
            Step::Fill => self.fill(target),
            Step::Continue => self.carry_on(target),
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
        if let Err(e) = std::fs::remove_file(self.dir().join("application.json"))
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(fail(format!("Couldn't clear the previous form: {e}")));
        }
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

    fn carry_on(&self, session: &str) -> Outcome {
        connected()?;
        let before = self.snapshot()?;
        self.shut(session)?;
        self.step(session, Step::Continue, "Step: continue.", Some(&before))
    }

    /// Kept before the form can go: from here it may have been sent, whatever happens next, so it
    /// is never again sent without a review.
    fn may_go(&self) -> Result<(), (String, bool)> {
        self.paths
            .update_job(&self.id, |job| job.send_tried = true)
            .map(|_| ())
            .map_err(|e| (e, false))
    }

    fn hand_over(&self, session: &str) -> Outcome {
        connected()?;
        let before = self.snapshot()?;
        // Never handed over with sending approved.
        self.shut(session)?;
        self.may_go()?;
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
        // The last moment to stop: the gate shuts again on the way out, with nothing sent.
        if self.approval.as_ref().is_some_and(|a| !a.live()) {
            return Err((WITHDRAWN.into(), false));
        }
        self.may_go()?;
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
/// An approval given with a fill was withdrawn before its form was sent.
const WITHDRAWN: &str = "Automatic submission was turned off, so nothing was sent.";
const NOT_CONFIRMED: &str = "Submission was not confirmed";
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
    if step == Step::Continue {
        // The agent's own record again. The person was on the page, so it may say they sent it.
        return read_application(dir).map_err(|e| {
            let _ = write_json_in_place(&file, before);
            (e, false)
        });
    }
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
        "person" => "Done by you",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// Jobs with their documents, and nothing to run them with: steps are looked at, not started.
    fn with_ready_jobs(ids: &[&str]) -> State {
        let paths = temp_paths();
        for id in ids {
            paths
                .save_job(&Job {
                    id: (*id).into(),
                    status: Status::Ready,
                    apply_session: format!("ses_{id}"),
                    ..Job::default()
                })
                .unwrap();
            for file in ["cv.json", "letter.json", "cv.pdf", "letter.pdf"] {
                std::fs::write(paths.job_dir(id).join(file), "{}").unwrap();
            }
            assert!(has_documents(&paths.job_dir(id)));
        }
        State::open(paths, None)
    }

    fn working_on(s: &mut State, id: &str, step: Step) {
        let held = s.per_job_mut(id);
        held.applying = Some(step);
        held.run = Some(Run {
            session: format!("ses_{id}"),
            status: step.status().into(),
        });
    }

    fn put(s: &mut State, id: &str) {
        enqueue(s, id, Some("https://acme.example/apply".into()));
    }

    fn next_id(s: &mut State) -> Option<String> {
        next_fill(s).map(|q| q.job_id)
    }

    fn done(s: State) {
        let _ = std::fs::remove_dir_all(s.paths.data.parent().unwrap());
    }

    #[test]
    fn one_fill_at_a_time_and_a_pause_lets_the_next_start() {
        let mut s = with_ready_jobs(&["A", "B", "C", "D"]);
        working_on(&mut s, "A", Step::Fill);
        for id in ["B", "C", "D"] {
            put(&mut s, id);
        }
        assert!(s.apply_running("A") && !s.apply_queued("A"));
        assert!(s.apply_queued("B") && !s.apply_running("B"));
        assert_eq!(next_id(&mut s), None, "A is being filled");

        // A question holds A, not the ones behind it.
        s.questions.push(crate::state::Question {
            session: "ses_A".into(),
            form: "f".into(),
            fields: Vec::new(),
            at: 0,
        });
        assert_eq!(next_id(&mut s).as_deref(), Some("B"));
        working_on(&mut s, "B", Step::Fill);
        assert_eq!(next_id(&mut s), None, "B is being filled");

        // So does a tab handed to the person, until that very call ends.
        assert!(on_tool(&mut s, "ses_B", "call_1", Some(HANDOFF_TOOL)));
        assert!(s.needs_person(&s.paths.load_job("B").unwrap()));
        assert_eq!(s.status_of(s.run_for("B").unwrap()), IN_CHROME);
        assert!(!on_tool(&mut s, "ses_B", "call_0", None), "another call");
        assert!(on_tool(&mut s, "ses_B", "call_1", None));
        assert_eq!(next_id(&mut s), None, "B goes on");

        // Cancelled, it never starts. A finished one makes room.
        withdraw(&mut s, "C");
        assert!(!s.apply_queued("C"));
        finish(&mut s, "B", Step::Fill, Err(("x".into(), false)), None);
        assert_eq!(next_id(&mut s).as_deref(), Some("D"));
        assert_eq!(next_id(&mut s), None);
        done(s);
    }

    #[test]
    fn a_form_open_for_the_person_does_not_hold_the_queue() {
        let mut s = with_ready_jobs(&["A", "B", "C"]);
        working_on(&mut s, "A", Step::HandOver);
        put(&mut s, "B");
        put(&mut s, "C");
        // Sent by hand while it waited: dropped.
        crate::state::set_status(&mut s, "B", Status::Applied);
        assert!(!s.apply_queued("B"));
        put(&mut s, "B");
        assert_eq!(next_id(&mut s).as_deref(), Some("C"));
        done(s);
    }

    #[test]
    fn approval_belongs_to_one_new_fill_and_stays_withdrawn() {
        let mut s = with_ready_jobs(&["A", "B", "C"]);
        put(&mut s, "A");
        assert!(!s.apply_automatic("A"), "off by default");
        s.auto_submit = true;
        assert!(!s.apply_automatic("A"), "never for one started before");
        put(&mut s, "B");
        assert!(s.apply_automatic("B"));
        working_on(&mut s, "C", Step::Fill);
        s.per_job_mut("C").approval = Some(Approval::new());

        s.set_auto_submit(false);
        assert!(!s.apply_automatic("B") && !s.apply_automatic("C"));
        assert!(s.apply_queued("B"), "still filled, for a review");
        s.set_auto_submit(true);
        assert!(!s.apply_automatic("B") && !s.apply_automatic("C"));

        // One whose form may have gone is always reviewed.
        s.paths
            .update_job("C", |job| job.send_tried = true)
            .unwrap();
        let job = s.paths.load_job("C").unwrap();
        assert!(!submits_automatically(&s, &job));
        done(s);
    }

    #[test]
    fn only_a_clean_new_fill_is_sent_automatically() {
        let app = |state: &str, left| -> Application {
            serde_json::from_str(&sample(state, left)).unwrap()
        };
        // Without a server a submit that would start says the assistant is not ready.
        let submits = |approval: Option<Approval>, app: Application, tried: bool| {
            let mut s = with_ready_jobs(&["A"]);
            s.paths
                .update_job("A", |job| job.send_tried = tried)
                .unwrap();
            s.per_job_mut("A").approval = approval;
            finish(&mut s, "A", Step::Fill, Ok(app), None);
            let started = s.error.is_some();
            assert_eq!(started, s.application_alerts.is_empty());
            done(s);
            started
        };
        let live = || Some(Approval::new());
        assert!(submits(live(), app("filled", false), false));
        assert!(!submits(None, app("filled", false), false));
        assert!(!submits(live(), app("filled", true), false));
        assert!(!submits(live(), app("needs_person", true), false));
        assert!(!submits(live(), app("failed", false), false));
        assert!(
            !submits(live(), app("filled", false), true),
            "may have gone"
        );
        let mut empty = app("filled", false);
        empty.fields.clear();
        assert!(!submits(live(), empty, false), "nothing on record");
        let withdrawn = Approval::new();
        withdrawn.withdraw();
        assert!(!submits(Some(withdrawn), app("filled", false), false));
    }

    #[test]
    fn an_automatic_send_says_so_and_an_unclear_one_is_not_tried_again() {
        let mut s = with_ready_jobs(&["A", "B"]);
        for id in ["A", "B"] {
            let dir = s.paths.job_dir(id);
            std::fs::write(dir.join("application.json"), sample("submitted", false)).unwrap();
            s.per_job_mut(id).approval = Some(Approval::new());
            s.paths.update_job(id, |job| job.send_tried = true).unwrap();
        }
        let sent: Application = serde_json::from_str(&sample("submitted", false)).unwrap();
        finish(&mut s, "A", Step::Submit, Ok(sent), None);
        let app = read_application(&s.paths.job_dir("A")).unwrap();
        assert_eq!(app.submitted_by.as_deref(), Some("assistant"));
        assert_eq!(app.other["automatic"], true);
        assert_eq!(
            s.paths.load_job("A").unwrap().history.last().unwrap().note,
            "Submitted automatically by the assistant"
        );

        let unclear = Err((SUBMIT_UNCLEAR.into(), false));
        finish(&mut s, "B", Step::Submit, unclear, None);
        assert!(s.run_for("B").is_none() && !s.apply_queued("B"));
        assert!(s.per_job["B"].approval.is_none());
        assert_eq!(s.application_alerts.last().unwrap().1, NOT_CONFIRMED);
        s.auto_submit = true;
        put(&mut s, "B");
        assert!(!s.apply_automatic("B"));

        // Withdrawn just before it went: nothing failed, it waits for a review.
        s.apply_queue.clear();
        let stopped = Err((WITHDRAWN.into(), false));
        finish(&mut s, "B", Step::Submit, stopped, None);
        assert!(s.per_job["B"].apply_failed.is_none());
        assert_eq!(s.application_alerts.last().unwrap().1, "Ready for review");
        done(s);
    }

    #[test]
    fn a_fill_carries_on_where_the_person_left_it() {
        let paths = temp_paths();
        let dir = paths.job_dir("A");
        std::fs::create_dir_all(&dir).unwrap();
        let before: Value = serde_json::from_str(&sample("needs_person", true)).unwrap();
        // Its own record counts, with what was filled since.
        let mut after: Value = serde_json::from_str(&sample("filled", false)).unwrap();
        after["fields"][2]["value"] = json!("5,000,000 NGN");
        write_app(&dir, &after);
        let app = settle(&dir, Step::Continue, Some(&before)).unwrap();
        assert_eq!(
            (app.state.as_str(), app.fields[2].value.as_str()),
            ("filled", "5,000,000 NGN")
        );
        // A broken one does not lose what there was.
        std::fs::write(dir.join("application.json"), "{ not json").unwrap();
        assert!(settle(&dir, Step::Continue, Some(&before)).is_err());
        assert_eq!(read_application(&dir).unwrap().state, "needs_person");
        let _ = std::fs::remove_dir_all(paths.data.parent().unwrap());
    }

    #[test]
    fn changing_the_documents_takes_a_waiting_fill_off_the_queue() {
        let mut s = with_ready_jobs(&["A"]);
        s.auto_submit = true;
        put(&mut s, "A");
        s.notify_application("A", "old news");
        withdraw(&mut s, "A");
        assert!(!s.apply_queued("A") && !s.apply_automatic("A"));
        assert!(s.application_alerts.is_empty());
        done(s);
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
            approval: None,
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
                approval: None,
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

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
use crate::store::{self, Application, HistoryEntry, read_json, write_json_in_place, write_what_was_sent};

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

/// Why filling or sending did not finish. `setup`: the browser extension is not connected, so
/// the fix is in Setup.
#[derive(Clone, Debug, PartialEq)]
pub struct Failed {
    pub job_id: String,
    pub problem: String,
    pub setup: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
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
const STATES: &[&str] = &["filled", "needs_person", "handed_over", "submitted", "failed"];

/// The application is on screen for review: filled, waiting for the person, or handed to them.
pub fn reviewable(app: &Application) -> bool {
    matches!(app.state.as_str(), "filled" | "needs_person" | "handed_over")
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
pub fn next_status(current: &str, app: &Application) -> Option<&'static str> {
    if current == "sent" {
        return None;
    }
    match app.state.as_str() {
        "submitted" => Some("sent"),
        "filled" | "needs_person" | "handed_over" if current != "filled" => Some("filled"),
        _ => None,
    }
}

/// Reads `application.json`. A missing file, broken JSON or an unknown state is an error.
pub fn read_application(dir: &Path) -> Result<Application, String> {
    let app: Application = read_json(&dir.join("application.json")).map_err(|_| "The assistant did not leave a usable record of the form. Please try again.".to_owned())?;
    if !STATES.contains(&app.state.as_str()) {
        return Err(format!("The record of the form says {:?}, which the app does not understand. Please try again.", app.state));
    }
    Ok(app)
}

/// Whether the job can be filled now: checked documents, not sent, nothing running.
pub fn can_fill(s: &State, job: &crate::store::Job) -> bool {
    job.status != "sent" && s.run_for(&job.id).is_none() && !shown(s, &job.id).is_some_and(|a| a.state == "submitted") && has_documents(&s.paths.job_dir(&job.id))
}

/// The application on screen for this job, when there is one.
pub fn shown<'a>(s: &'a State, job_id: &str) -> Option<&'a Application> {
    s.application.as_ref().filter(|a| a.job_id == job_id).map(|a| &a.app)
}

/// Starts filling the job's application form in the person's browser.
pub fn start_fill(s: &mut State, job_id: &str) {
    if s.run_for(job_id).is_some() {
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
    if s.run_for(job_id).is_none() {
        start(s, job_id, Step::HandOver);
    }
}

/// "Submit it for me": refused while anything is left for the person; otherwise the app marks
/// the conversation approved and the agent clicks submit once.
pub fn approve_and_submit(s: &mut State, job_id: &str) {
    if s.run_for(job_id).is_some() {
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

/// "I submitted it": the person sent the form in Chrome and says so.
pub fn mark_sent(s: &mut State, job_id: &str) {
    if s.run_for(job_id).is_some() {
        return;
    }
    if let Err(e) = record_sent(&s.paths, job_id, "person") {
        s.error = Some(format!("Could not record that you sent it: {e}"));
    }
    s.reload_jobs();
    show(s, job_id);
}

/// Marks the application submitted: who and when in `application.json`, `What was sent.txt`,
/// and the job's status. Nothing when the job is gone.
pub fn record_sent(paths: &Paths, job_id: &str, by: &str) -> Result<(), String> {
    paths.load_job(job_id)?;
    let dir = paths.job_dir(job_id);
    let file = dir.join("application.json");
    let mut value: Value = read_json(&file)?;
    let Some(map) = value.as_object_mut() else { return Err("The record of the form is not usable.".into()) };
    map.insert("state".into(), json!("submitted"));
    if !map.get("submitted_by").and_then(Value::as_str).is_some_and(|b| b == "person" || b == "assistant") {
        map.insert("submitted_by".into(), json!(by));
    }
    map.insert("submitted_at".into(), json!(chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()));
    let who = if map["submitted_by"] == "assistant" { "Submitted by the assistant" } else { "Submitted by you" };
    write_json_in_place(&file, &value)?;
    write_what_was_sent(&dir)?;
    paths.update_job(job_id, |job| {
        job.status = "sent".into();
        job.history.push(HistoryEntry { date: store::today(), status: "sent".into(), note: who.into() });
    })?;
    Ok(())
}

fn start(s: &mut State, job_id: &str, step: Step) {
    let (Some(client), Some(handle), Some(model)) = (s.client(), s.handle.clone(), s.model.clone()) else {
        s.error = Some("The assistant is not ready yet. Sign in with ChatGPT first.".into());
        return;
    };
    let session = s.paths.load_job(job_id).map(|j| j.apply_session).unwrap_or_default();
    if step != Step::Fill && session.is_empty() {
        s.error = Some("Fill the application form first.".into());
        return;
    }
    s.apply_failed.retain(|f| f.job_id != job_id);
    s.runs.push(Run { job_id: job_id.to_owned(), session: session.clone(), status: step.status().into() });
    s.steps.retain(|(id, _)| id != job_id);
    s.steps.push((job_id.to_owned(), step.status()));
    let (id, on_run) = (job_id.to_owned(), handle.clone());
    // Questions from the conversation show in the job.
    let on_session = Box::new(move |sid: String| {
        let id = id.clone();
        on_run.update(move |s, _| {
            if let Some(run) = s.runs.iter_mut().find(|r| r.job_id == id) {
                run.session = sid;
            }
        })
    });
    let work = Work { client, paths: s.paths.clone(), model, id: job_id.to_owned(), on_session };
    std::thread::spawn(move || {
        let result = work.run(step, &session);
        let id = work.id.clone();
        handle.update(move |s, _| finish(s, &id, step, result));
    });
}

/// What went wrong, and whether Setup fixes it.
type Outcome = Result<Application, (String, bool)>;

fn finish(s: &mut State, job_id: &str, step: Step, result: Outcome) {
    s.runs.retain(|r| r.job_id != job_id);
    s.steps.retain(|(id, _)| id != job_id);
    let Ok(job) = s.paths.load_job(job_id) else {
        s.reload_jobs();
        return;
    };
    match result {
        Ok(app) if app.state == "submitted" => {
            let by = if step == Step::Submit { "assistant" } else { "person" };
            if let Err(e) = record_sent(&s.paths, job_id, by) {
                s.error = Some(format!("Your application was sent, but the app could not record it: {e}"));
            }
        }
        Ok(app) => {
            if let Some(status) = next_status(&job.status, &app) {
                let note = match app.state.as_str() {
                    "handed_over" => "Form open in Chrome for you to submit",
                    _ => "Application form filled",
                };
                if let Err(e) = s.paths.update_job(job_id, |job| {
                    job.status = status.into();
                    job.history.push(HistoryEntry { date: store::today(), status: status.into(), note: note.into() });
                }) {
                    s.error = Some(e);
                }
            }
        }
        Err((problem, setup)) => s.apply_failed.push(Failed { job_id: job_id.to_owned(), problem, setup }),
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
}

impl Work {
    fn run(&self, step: Step, session: &str) -> Outcome {
        match step {
            Step::Fill => self.fill(),
            Step::HandOver => self.step(session, "Step: hand over."),
            Step::Submit => self.submit(session),
        }
    }

    fn dir(&self) -> std::path::PathBuf {
        self.paths.job_dir(&self.id)
    }

    fn gone(&self) -> bool {
        !self.dir().join("job.json").is_file()
    }

    fn fill(&self) -> Outcome {
        if let BrowseStatus::Missing | BrowseStatus::NotConnected { .. } = browse::status() {
            return Err((
                "Chrome is not connected to the app, so the assistant cannot open the form. Open Setup and connect the browser extension, then try again.".into(),
                true,
            ));
        }
        let job = self.paths.load_job(&self.id).map_err(|_| ("The job is gone.".to_owned(), false))?;
        let url = if job.apply_url.trim().is_empty() { job.url.trim().to_owned() } else { job.apply_url.trim().to_owned() };
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(("This job has no link to an application form.".into(), false));
        }
        let fail = |e: String| (e, false);
        let session = self
            .client
            .create_session_as(AGENT, &format!("Apply {}", self.id), &self.model, json!({ "jobID": self.id, "applyUrl": url, "submitAllowed": false }))
            .map_err(fail)?;
        // Kept with the job, so it is deleted with it, and the later steps use the same tab.
        if self.gone() || self.paths.update_job(&self.id, |job| {
            job.sessions.push(session.clone());
            job.apply_session = session.clone();
        }).is_err()
        {
            let _ = self.client.delete_session(&session);
            return Err(("The job is gone.".into(), false));
        }
        // The last fill's record is not this fill's.
        let _ = std::fs::remove_file(self.dir().join("application.json"));
        let _ = std::fs::remove_file(self.dir().join("application.png"));
        self.step(&session, &format!("Step: fill. Job folder: jobs/{}/. Application address: {url}", self.id))
    }

    fn submit(&self, session: &str) -> Outcome {
        self.approve(session, true).map_err(|e| (format!("The app could not approve sending: {e}"), false))?;
        let result = self.step(session, "Step: submit.");
        // Approval is for one send: whatever happened, the gate shuts again.
        let _ = self.approve(session, false);
        result
    }

    /// Sets `submitAllowed` on the conversation, through the server API only the app can use.
    fn approve(&self, session: &str, allowed: bool) -> Result<(), String> {
        let path = format!("/api/session/{session}");
        let mut metadata = self.client.get(&path)?["metadata"].clone();
        if metadata["jobID"] != self.id.as_str() {
            return Err("this conversation is not this job's".into());
        }
        metadata["submitAllowed"] = json!(allowed);
        self.client.patch(&path, json!({ "metadata": metadata }))?;
        if self.client.get(&path)?["metadata"]["submitAllowed"] != allowed {
            return Err("the change did not stick".into());
        }
        Ok(())
    }

    /// One step of `ja-apply` in the job's applying conversation, then its record.
    fn step(&self, session: &str, text: &str) -> Outcome {
        let fail = |e: String| (e, false);
        (self.on_session)(session.to_owned());
        let text = if text.contains("jobs/") { text.to_owned() } else { format!("{text} Job folder: jobs/{}/.", self.id) };
        self.client.prompt(session, &text, SKILL).map_err(fail)?;
        self.client.wait(session).map_err(fail)?;
        if self.client.outcome(session).map_err(fail)? != "succeeded" {
            return Err(fail("The assistant stopped before it finished. Please try again.".into()));
        }
        if self.gone() {
            return Err(fail("The job is gone.".into()));
        }
        read_application(&self.dir()).map_err(fail)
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
    let Some(handle) = s.handle.clone() else { return };
    let id = job_id.to_owned();
    std::thread::spawn(move || {
        let shown = read_json::<Application>(&dir.join("application.json")).ok().map(|app| Shown { job_id: id.clone(), app, shot: load_png(&dir.join("application.png")) });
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
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let buf = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf.to_vec(),
        png::ColorType::GrayscaleAlpha => buf.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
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
        let left = if left { r#"[{ "label": "I agree to the privacy policy", "reason": "Legal tick-box: yours to tick." }]"# } else { "[]" };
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
        let root = std::env::temp_dir().join(format!("jsa-apply-{}", uuid::Uuid::new_v4().simple()));
        let paths = crate::paths::Paths { data: root.join("data"), oc_config: root.join("c"), oc_home: root.join("h"), logs: root.join("l") };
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
            assert_eq!(reviewable(&app), matches!(*state, "filled" | "needs_person" | "handed_over"));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn status_follows_the_application() {
        let app = |state: &str| Application { state: state.into(), ..Application::default() };
        assert_eq!(next_status("ready", &app("filled")), Some("filled"));
        assert_eq!(next_status("ready", &app("needs_person")), Some("filled"));
        assert_eq!(next_status("filled", &app("handed_over")), None, "already filled");
        assert_eq!(next_status("ready", &app("failed")), None, "a failed fill changes nothing");
        assert_eq!(next_status("filled", &app("submitted")), Some("sent"));
        assert_eq!(next_status("sent", &app("filled")), None, "a sent job stays sent");
    }

    #[test]
    fn submit_for_me_is_refused_while_anything_is_left() {
        let left: Application = serde_json::from_str(&sample("needs_person", true)).unwrap();
        assert!(can_submit_for_me(&left).unwrap_err().contains("yours to do"));
        // Even when the agent wrote "filled" by mistake.
        let mislabelled: Application = serde_json::from_str(&sample("filled", true)).unwrap();
        assert!(can_submit_for_me(&mislabelled).is_err());
        let handed: Application = serde_json::from_str(&sample("handed_over", false)).unwrap();
        assert!(can_submit_for_me(&handed).is_err());
        let clean: Application = serde_json::from_str(&sample("filled", false)).unwrap();
        assert!(can_submit_for_me(&clean).is_ok());

        // The app refuses before anything starts: no run, no conversation.
        let mut s = State::open(temp_paths(), None);
        let job = Job { id: "Acme-Analyst".into(), status: "filled".into(), ..Job::default() };
        s.paths.save_job(&job).unwrap();
        std::fs::write(s.paths.job_dir(&job.id).join("application.json"), sample("needs_person", true)).unwrap();
        approve_and_submit(&mut s, &job.id);
        assert!(s.runs.is_empty());
        assert!(s.error.as_deref().unwrap().contains("yours to do"), "{:?}", s.error);
        let _ = std::fs::remove_dir_all(s.paths.data.parent().unwrap());
    }

    #[test]
    fn sending_writes_what_was_sent_and_is_searchable() {
        let paths = temp_paths();
        let job = Job { id: "Acme-Data-Analyst".into(), company: "Acme".into(), status: "filled".into(), apply_session: "ses_1".into(), ..Job::default() };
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
        assert_eq!(job.status, "sent");
        assert_eq!(job.history.last().unwrap().note, "Submitted by you");
        let text = std::fs::read_to_string(dir.join("What was sent.txt")).unwrap();
        assert!(text.contains("Salary expectation: 4,500,000 NGN"), "{text}");
        let hits = paths.search("salary 4,500,000");
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].job_id.as_str(), hits[0].file), ("Acme-Data-Analyst", "what was sent"));

        // The assistant's own record of who sent it is kept.
        std::fs::write(dir.join("application.json"), sample("submitted", false).replace(r#""submitted_by": null"#, r#""submitted_by": "assistant""#)).unwrap();
        record_sent(&paths, &job.id, "person").unwrap();
        assert_eq!(read_application(&dir).unwrap().submitted_by.as_deref(), Some("assistant"));
        assert_eq!(paths.load_job(&job.id).unwrap().history.last().unwrap().note, "Submitted by the assistant");

        // A job deleted meanwhile is not made again.
        paths.remove_job(&job.id).unwrap();
        assert!(record_sent(&paths, &job.id, "person").is_err());
        assert!(!dir.exists());
        let _ = std::fs::remove_dir_all(paths.data.parent().unwrap());
    }

    #[test]
    fn the_person_submits_by_default() {
        let paths = temp_paths();
        for id in ["One", "Two"] {
            paths.save_job(&Job { id: id.into(), ..Job::default() }).unwrap();
        }
        let mut s = State::open(paths, None);
        assert!(!s.submit_for_me, "a new start never submits for the person");
        s.submit_for_me = true;
        let other = if s.selected.as_deref() == Some("One") { "Two" } else { "One" };
        s.select(Some(other.into()));
        assert!(!s.submit_for_me, "another job starts again at \"I'll submit it myself\"");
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
            enc.write_header().unwrap().write_image_data(&[255, 0, 0, 0, 255, 0]).unwrap();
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
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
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
        Forms { child, url, received: out.join("received.jsonl") }
    }

    fn received(forms: &Forms) -> Vec<Value> {
        std::fs::read_to_string(&forms.received).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    fn job(paths: &Paths, id: &str, url: &str) {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        paths.save_job(&Job { id: id.into(), company: "Testco".into(), title: "Data Analyst".into(), url: url.into(), apply_url: url.into(), status: "ready".into(), ..Job::default() }).unwrap();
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
        std::thread::spawn(move || loop {
            for form in client.pending_forms().unwrap_or_default() {
                let mut answer = serde_json::Map::new();
                for f in form["fields"].as_array().cloned().unwrap_or_default() {
                    let first = f["options"][0]["value"].as_str().or(f["options"][0]["label"].as_str()).unwrap_or("No").to_owned();
                    answer.insert(f["key"].as_str().unwrap_or_default().to_owned(), json!(first));
                }
                println!("answered {}: {answer:?}", form["id"]);
                let _ = client.reply_form(form["sessionID"].as_str().unwrap_or_default(), form["id"].as_str().unwrap_or_default(), Value::Object(answer));
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        });
    }

    fn close_tabs(base: &str) {
        let Some(bin) = crate::paths::sidecar("browse") else { return };
        let Ok(out) = Command::new(&bin).arg("tabs").output() else { return };
        let tabs: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
        for t in tabs["tabs"].as_array().cloned().unwrap_or_default() {
            if t["url"].as_str().is_some_and(|u| u.starts_with(base)) {
                let _ = Command::new(&bin).args(["tabs", "close", "--tab", &t["tab"].to_string()]).output();
            }
        }
    }

    #[test]
    #[ignore = "fills local test forms in the developer's Chrome and spends model tokens"]
    fn real_apply() {
        assert!(std::env::var_os("JSA_DATA_DIR").is_some(), "set JSA_DATA_DIR to a scratch folder");
        let paths = Paths::new();
        paths.ensure().unwrap();
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        std::fs::copy(repo.join("tests/fixtures/cv.md"), paths.data.join("cv.md")).unwrap();
        std::fs::copy(repo.join("tests/fixtures/profile.json"), paths.data.join("profile.json")).unwrap();
        paths.add_answer("Do you have the right to work in the United Kingdom?", "No", None).unwrap();
        let forms = forms(&paths.data.parent().unwrap().join("forms"));
        assert!(forms.url.starts_with("http://127.0.0.1:"), "local forms only");
        job(&paths, "single", &format!("{}/single", forms.url));
        job(&paths, "clean", &format!("{}/clean", forms.url));

        let server = crate::opencode::start(&paths).unwrap();
        let client = server.client.clone();
        let model = client.model().unwrap();
        answer_questions(client.clone());
        let work = |id: &str| Work { client: client.clone(), paths: paths.clone(), model: model.clone(), id: id.into(), on_session: Box::new(|s| println!("session {s}")) };
        let mut s = State::open(paths.clone(), None);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // A form with a legal tick-box: filled, the tick-box left for the person, never sent.
            let filled = work("single").run(Step::Fill, "");
            println!("single: {filled:?}");
            let app = filled.clone().unwrap();
            finish(&mut s, "single", Step::Fill, filled);
            assert_eq!(app.state, "needs_person");
            assert!(app.left_for_you.iter().any(|l| l.label.to_lowercase().contains("privacy")), "{:?}", app.left_for_you);
            assert!(paths.job_dir("single").join("application.png").is_file());
            assert_eq!(paths.load_job("single").unwrap().status, "filled");
            approve_and_submit(&mut s, "single");
            assert!(s.runs.is_empty() && s.error.is_some(), "refused before anything starts");
            let sid = paths.load_job("single").unwrap().apply_session;
            assert_eq!(client.get(&format!("/api/session/{sid}")).unwrap()["metadata"]["submitAllowed"], false);

            // A clean form: filled, then "Submit it for me" sends it once.
            let filled = work("clean").run(Step::Fill, "");
            println!("clean: {filled:?}");
            let app = filled.clone().unwrap();
            finish(&mut s, "clean", Step::Fill, filled);
            assert_eq!(app.state, "filled", "{app:?}");
            can_submit_for_me(&app).unwrap();
            assert!(received(&forms).is_empty(), "nothing sent before approval");
            let sid = paths.load_job("clean").unwrap().apply_session;
            let sent = work("clean").run(Step::Submit, &sid);
            println!("submit: {sent:?}");
            assert_eq!(sent.as_ref().unwrap().state, "submitted");
            finish(&mut s, "clean", Step::Submit, sent);
            let got = received(&forms);
            println!("received: {got:?}");
            assert_eq!(got.len(), 1, "sent exactly once");
            assert_eq!(got[0]["form"], "clean");
            assert!(got[0]["fields"].as_array().unwrap().iter().any(|f| f["name"] == "cv" && f["pdf"] == true));
            assert_eq!(client.get(&format!("/api/session/{sid}")).unwrap()["metadata"]["submitAllowed"], false, "approval is for one send");
            let job = paths.load_job("clean").unwrap();
            assert_eq!(job.status, "sent");
            assert_eq!(job.history.last().unwrap().note, "Submitted by the assistant");
            let app = read_application(&paths.job_dir("clean")).unwrap();
            assert_eq!(app.submitted_by.as_deref(), Some("assistant"));
            println!("What was sent.txt:\n{}", std::fs::read_to_string(paths.job_dir("clean").join("What was sent.txt")).unwrap());
            assert_eq!(paths.search("amara.okafor@example.com").iter().filter(|h| h.job_id == "clean").count(), 1);
        }));
        close_tabs(&forms.url);
        drop(server);
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }
}


//! App state and the work that changes it. Anything slow runs on a thread and comes back
//! through `AppHandle::update`, because Rune draws and handles input on one thread.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rune::{AppHandle, Pixels, TextEdit, Tx};
use serde_json::{Value, json};

use crate::browse::{self, BrowseStatus};
use crate::logins::{Login, Logins};
use crate::opencode::{self, Client, ModelRef, Server};
use crate::paths::Paths;
use crate::store::{self, HistoryEntry, Job, Profile, Score, SearchHit, Status};
use crate::{apply, chat, claude_code, files, find, import, logo, prepare};

pub enum Phase {
    Starting,
    Ready,
    Failed(String),
}

#[derive(PartialEq)]
pub enum SignIn {
    Idle,
    /// Connecting a provider: in the browser (with what the engine says about its page, which may
    /// be a code), or saving a key.
    Waiting {
        provider: &'static str,
        code: Option<String>,
    },
    Failed(String),
}

/// A task the assistant is working on for one job.
pub struct Run {
    pub session: String,
    pub status: String,
}

impl Run {
    pub fn new(status: &str) -> Run {
        Run {
            session: String::new(),
            status: status.to_owned(),
        }
    }
}

/// What the app holds about one job while it runs, never saved. Deleting the job drops it whole.
#[derive(Default)]
pub struct PerJob {
    pub run: Option<Run>,
    /// The step preparing or applying is on, shown instead of what the assistant is doing.
    pub step: Option<&'static str>,
    /// Why preparing its documents did not finish, with the direction it was given.
    pub prepare_failed: Option<prepare::Failed>,
    /// Why filling or sending its form did not finish.
    pub apply_failed: Option<apply::Failed>,
    pub applying_manually: bool,
    /// The step the assistant is on with its form, the hand-off call waiting for the person in
    /// Chrome, and the approval to send the form that came with the fill.
    pub applying: Option<apply::Step>,
    pub handoff: Option<String>,
    pub approval: Option<apply::Approval>,
    pub pending_form: Option<String>,
    /// Its cached logo, and the address last tried for one.
    pub logo: Option<Pixels>,
    pub logo_tried: Option<String>,
}

/// The profile form's texts.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct ProfileTexts {
    pub cv: String,
    pub roles: String,
    pub other_titles: String,
    pub locations: String,
    pub seniority: String,
    pub companies: String,
    pub avoid: String,
}

/// A question the assistant asked, waiting for the person.
pub struct Question {
    pub session: String,
    pub form: String,
    pub fields: Vec<QuestionField>,
    /// Which of its parts is on screen: they are asked one at a time.
    pub at: usize,
}

pub struct QuestionField {
    pub key: String,
    pub title: String,
    pub options: Vec<String>,
    /// The offered answer picked, and the person's own words, which count instead when there
    /// are any.
    pub picked: Option<usize>,
    pub own: TextEdit,
}

impl QuestionField {
    /// The answer as it stands, or nothing yet.
    pub fn reply(&self) -> Option<&str> {
        let own = self.own.text.trim();
        if !own.is_empty() {
            return Some(own);
        }
        self.options.get(self.picked?).map(String::as_str)
    }
}

impl Question {
    pub fn answered(&self) -> bool {
        self.fields.iter().all(|f| f.reply().is_some())
    }
}

/// The screens behind the sidebar. Setup is not one of them: it replaces the whole window.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Screen {
    #[default]
    Jobs,
    Applications,
    Profile,
    Assistant,
}

/// The parts of the Profile screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ProfileTab {
    #[default]
    Cv,
    Search,
    Answers,
    Accounts,
}

pub struct State {
    /// Light, dark, or as the computer is set.
    pub theme: chat::Theme,
    pub auto_submit: bool,
    pub application_alerts: Vec<(String, String)>,
    /// The part of the Profile screen that is open.
    pub profile_tab: ProfileTab,
    /// The Profile list being added to, by its label, and what is typed for it.
    pub tag_adding: Option<&'static str>,
    pub tag_text: TextEdit,
    /// The long Profile lists shown in full.
    pub lists_open: Vec<&'static str>,
    /// Setup shows the box for pasting a CV, not only "Choose your CV file".
    pub cv_paste: bool,
    /// The CV's whole text is open for editing on Profile, rather than folded to its first lines.
    pub cv_editing: bool,
    /// Setup was opened from Settings to add another AI account: only its account step shows, and
    /// it closes once a sign-in succeeds.
    pub adding_account: bool,
    /// The open job's "More" menu, and which of the things it asks for show their detail.
    pub job_menu: bool,
    pub open_asks: Vec<usize>,
    /// The text of a posting the assistant could not open, pasted by the person.
    pub posting_text: TextEdit,
    /// The chat whose "Delete" was pressed, until the person confirms or cancels.
    pub deleting_chat: Option<String>,
    pub handle: Option<AppHandle<State>>,
    pub update: crate::updates::Status,
    pub paths: Paths,
    pub server: Option<Server>,
    pub phase: Phase,
    /// The AI accounts connected, as provider ids from `opencode::PROVIDERS`.
    pub connected: Vec<String>,
    pub sign_in: SignIn,
    /// An API key being typed, and the provider it is for. Cleared once it is sent.
    pub api_key: TextEdit,
    pub key_provider: &'static str,
    pub model: Option<ModelRef>,
    pub screen: Screen,
    /// When true, the sidebar shrinks to an icon-only rail.
    pub sidebar_collapsed: bool,
    /// The first-run steps fill the window until the person presses "Start finding jobs".
    pub setup_open: bool,
    /// Whether the browser extension is connected. `None` until something needed it.
    pub extension: Option<BrowseStatus>,
    /// `browse::connect` is waiting for the person to add the extension.
    pub connecting: bool,
    pub jobs: Vec<(Job, Option<Score>)>,
    pub selected: Option<String>,
    pub url: TextEdit,
    pub cv: TextEdit,
    pub roles: TextEdit,
    pub other_titles: TextEdit,
    pub locations: TextEdit,
    pub seniority: TextEdit,
    pub companies: TextEdit,
    /// Each company typed, and whether the app can follow it. Worked out when the text changes.
    pub company_checks: Vec<(String, bool)>,
    pub avoid: TextEdit,
    /// The CV and targets as last saved.
    pub saved: ProfileTexts,
    /// Why the last save failed.
    pub profile_note: Option<String>,
    /// The saved profile could not be read when the app opened, so its fields started empty.
    /// The file is copied aside before the person saves over it.
    pub profile_unread: bool,
    /// Runs, steps, failures and logos, by job id.
    pub per_job: HashMap<String, PerJob>,
    pub questions: Vec<Question>,
    pub error: Option<String>,
    /// What the person is searching their applications for, and the jobs found.
    pub search_query: TextEdit,
    pub search_hits: Vec<SearchHit>,
    // ---- Finding jobs, CV import, tracker housekeeping ----
    /// "Find jobs" is running; what it is doing now; one plain line per thing it could not do;
    /// how many new jobs the last run found.
    pub finding: bool,
    pub find_progress: String,
    pub find_notes: Vec<find::Note>,
    pub find_found: Option<usize>,
    /// Employers the assistant suggests following, with the reason, and whether it is thinking.
    pub suggestions: Vec<(String, String)>,
    pub suggesting: bool,
    /// A CV file is being read; why the last one could not be.
    pub importing: bool,
    pub import_note: Option<String>,
    /// The results pages saved on the Profile screen, and a page's
    /// link being typed.
    pub sites: Vec<String>,
    pub site_link: TextEdit,
    /// The Applications row whose "Update" menu is open, by job id.
    pub apps_menu: Option<String>,
    /// The saved login whose "More" menu is open, and the one waiting for the person to confirm
    /// deleting it, by login id.
    pub login_menu: Option<String>,
    pub confirm_delete_login: Option<String>,
    /// The job waiting for the person to confirm deleting.
    pub confirm_delete: Option<String>,
    // ---- Preparing applications (prepare.rs) ----
    /// The selected job's documents as page images.
    pub preview: Option<prepare::Preview>,
    /// Counts every request to lay out pages, so an older one finishing late is dropped.
    pub preview_gen: u64,
    /// Why the selected job's pages could not be laid out: job id, problem.
    pub preview_error: Option<(String, String)>,
    /// Whether the letter, not the CV, is on screen.
    pub showing_letter: bool,
    /// The person's "Change something" text.
    pub direction: TextEdit,
    // ---- Applying (apply.rs) ----
    /// Fills waiting for their turn, the next one first.
    pub apply_queue: std::collections::VecDeque<apply::Queued>,
    /// The selected job's filled form as the agent recorded it, with its screenshot.
    pub application: Option<apply::Shown>,
    /// Counts every request to load it, so an older one finishing late is dropped.
    pub application_gen: u64,
    /// The person picked "Submit it for me" on the review. Always starts false.
    pub submit_for_me: bool,
    // ---- Assistant chat (chat.rs) ----
    /// The saved chats, the latest first. The sidebar lists them under the Assistant unless
    /// `chats_folded`, the latest few unless `chats_all`.
    pub chats: Vec<chat::ChatEntry>,
    pub chats_folded: bool,
    pub chats_all: bool,
    /// What was being typed and attached in the chats that are not open, by chat id.
    pub chat_drafts: HashMap<String, (TextEdit, Vec<String>)>,
    /// The open chat: its id, the conversation, and the assistant's session behind it.
    pub chat_id: String,
    /// The short name the assistant gave it.
    pub chat_title: Option<String>,
    pub chat_messages: Vec<chat::ChatMessage>,
    pub chat_session: Option<String>,
    /// What the person is typing to the assistant.
    pub chat_input: TextEdit,
    /// The assistant is answering or running what was asked; what it is doing now.
    pub chat_busy: bool,
    pub chat_progress: String,
    /// What a search has been through so far; the last one is still going.
    pub chat_steps: Vec<String>,
    /// The reply copied last.
    pub chat_copied: Option<usize>,
    /// Jobs the assistant offers to apply to, until the next message.
    pub chat_apply: Option<chat::Proposal>,
    /// The turn now running, or the last one.
    pub chat_turn: Option<chat::Turn>,
    /// Documents to send with the next message, by name.
    pub chat_files: Vec<String>,
    // ---- The person's documents (files.rs) ----
    /// The names in `Documents/`, as last read, newest first.
    pub documents: Vec<String>,
    /// Documents are being added: the names of the ones for the next message, and the files that
    /// came while these are read, each with whether it goes with the message.
    pub adding_files: bool,
    pub files_reading: Vec<String>,
    pub files_next: Vec<(PathBuf, bool)>,
    /// The part of the screen files are being dragged over.
    pub drop_over: Option<&'static str>,
    /// Why one could not be added.
    pub files_note: Option<String>,
    /// The document open in the chat's quick preview.
    pub doc_preview: Option<files::Preview>,
    /// Documents saved to the Downloads folder, and where each went.
    pub downloaded: std::collections::HashMap<String, PathBuf>,
    /// The models there are across connected providers, (model, name), and whether the
    /// composer's model menu is open.
    pub models: Vec<(ModelRef, String)>,
    pub model_menu: bool,
    /// What is typed into the model menu's search.
    pub model_search: TextEdit,
    /// Models picked before the current one, the latest first.
    pub recent_models: Vec<ModelRef>,
    /// Every account connected, several per provider when the person added more.
    pub accounts: Vec<opencode::Account>,
    /// The reply the assistant is writing right now, as it comes in.
    pub chat_stream: String,
    // ---- Screens ----
    /// Claude Code is on this computer and signed in, so connecting Claude takes no sign-in.
    pub claude_ready: bool,
    /// Setup shows the API-key accounts, not only "Sign in with ChatGPT".
    pub other_accounts: bool,
    /// How the Jobs list is sorted, and whether jobs marked not for me show in it.
    pub job_sort: JobSort,
    pub show_not_for_me: bool,
    /// The line of the CV or letter being corrected by hand, and what the checks said about it.
    pub line_edit: Option<prepare::LineEdit>,
    /// The saved answer being changed on the Profile screen: its id and the new words.
    pub answer_edit: Option<(String, TextEdit)>,
    /// `answers.json`, as last read.
    pub answers: Vec<crate::store::Answer>,
    // ---- Job site logins (logins.rs) ----
    /// The app's Deadbolt store, once it is set up. `None` when this install has none or it
    /// could not be set up: the Profile sheet hides.
    pub logins: Option<Logins>,
    /// The logins as last listed.
    pub login_list: Vec<Login>,
    /// The login whose password is on screen, and the password. Dropped once hidden.
    pub login_shown: Option<(String, String)>,
    /// The login whose password was asked for last, so a slower answer for another is dropped.
    pub login_wanted: Option<String>,
    /// The login whose password was copied last.
    pub login_copied: Option<String>,
    /// A login being added: the site, the email or username, the password.
    pub login_site: TextEdit,
    pub login_user: TextEdit,
    pub login_password: TextEdit,
    /// Adding a login is under way; why the last thing done with the logins failed.
    pub login_adding: bool,
    /// The boxes for adding a login show.
    pub login_open: bool,
    pub login_note: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum JobSort {
    #[default]
    BestMatch,
    Newest,
}

impl State {
    pub fn new(handle: Option<AppHandle<State>>) -> State {
        State::open(Paths::new(), handle)
    }

    /// The state for the data in `paths`.
    pub fn open(paths: Paths, handle: Option<AppHandle<State>>) -> State {
        let _ = paths.ensure();
        prepare::undo_unfinished(&paths);
        let (profile, unread) = match paths.profile_to_change() {
            Ok(profile) => (profile, None),
            Err(e) => (Profile::default(), Some(e)),
        };
        let jobs = paths.load_jobs();
        let cv = paths.load_cv();
        let mut s = State {
            handle,
            update: crate::updates::Status::Idle,
            theme: chat::saved_theme(&paths),
            auto_submit: chat::saved_auto_submit(&paths),
            application_alerts: Vec::new(),
            profile_tab: ProfileTab::default(),
            tag_adding: None,
            tag_text: TextEdit::default(),
            lists_open: Vec::new(),
            cv_paste: false,
            cv_editing: false,
            adding_account: false,
            job_menu: false,
            open_asks: Vec::new(),
            posting_text: TextEdit::default(),
            deleting_chat: None,
            server: None,
            phase: Phase::Starting,
            connected: Vec::new(),
            sign_in: SignIn::Idle,
            api_key: TextEdit::default(),
            key_provider: "openrouter",
            model: None,
            screen: Screen::Jobs,
            sidebar_collapsed: false,
            setup_open: cv.trim().is_empty(),
            extension: None,
            connecting: false,
            // The Jobs screen opens on the whole list; a job opens when the person picks it.
            selected: None,
            jobs,
            url: TextEdit::default(),
            cv: TextEdit::new(&cv),
            roles: TextEdit::new(profile.target_roles.join(", ")),
            other_titles: TextEdit::new(profile.other_titles.join(", ")),
            locations: TextEdit::new(profile.locations.join(", ")),
            seniority: TextEdit::new(&profile.seniority),
            companies: TextEdit::new(profile.companies.join(", ")),
            company_checks: Vec::new(),
            avoid: TextEdit::new(profile.avoid.join(", ")),
            saved: Default::default(),
            profile_note: None,
            profile_unread: unread.is_some(),
            per_job: HashMap::new(),
            questions: Vec::new(),
            error: unread,
            search_query: TextEdit::default(),
            search_hits: Vec::new(),
            finding: false,
            find_progress: String::new(),
            find_notes: Vec::new(),
            find_found: None,
            suggestions: Vec::new(),
            suggesting: false,
            importing: false,
            import_note: None,
            sites: profile.sites.clone(),
            site_link: TextEdit::default(),
            apps_menu: None,
            login_menu: None,
            confirm_delete_login: None,
            confirm_delete: None,
            preview: None,
            preview_gen: 0,
            preview_error: None,
            showing_letter: false,
            direction: TextEdit::default(),
            apply_queue: Default::default(),
            application: None,
            application_gen: 0,
            submit_for_me: false,
            chats: Vec::new(),
            chats_folded: false,
            chats_all: false,
            chat_drafts: HashMap::new(),
            chat_id: String::new(),
            chat_title: None,
            chat_messages: Vec::new(),
            chat_session: None,
            chat_input: TextEdit::default(),
            chat_busy: false,
            chat_progress: String::new(),
            chat_steps: Vec::new(),
            chat_copied: None,
            chat_apply: None,
            chat_turn: None,
            chat_files: Vec::new(),
            documents: files::list(&paths),
            adding_files: false,
            files_reading: Vec::new(),
            files_next: Vec::new(),
            drop_over: None,
            files_note: None,
            doc_preview: None,
            downloaded: std::collections::HashMap::new(),
            models: Vec::new(),
            model_menu: false,
            model_search: TextEdit::default(),
            recent_models: Vec::new(),
            accounts: Vec::new(),
            chat_stream: String::new(),
            claude_ready: false,
            other_accounts: false,
            job_sort: JobSort::default(),
            show_not_for_me: false,
            line_edit: None,
            answer_edit: None,
            answers: paths.load_answers(),
            logins: None,
            login_list: Vec::new(),
            login_shown: None,
            login_wanted: None,
            login_copied: None,
            login_site: TextEdit::default(),
            login_user: TextEdit::default(),
            login_password: TextEdit::default(),
            login_adding: false,
            login_open: false,
            login_note: None,
            paths,
        };
        s.open_chats();
        s.saved = s.profile_texts();
        s.check_companies();
        logo::sync(&mut s);
        if let Some(id) = s.selected.clone() {
            prepare::show(&mut s, &id);
            apply::show(&mut s, &id);
        }
        s
    }

    /// The profile form's texts as they are now.
    pub fn profile_texts(&self) -> ProfileTexts {
        ProfileTexts {
            cv: self.cv.text.clone(),
            roles: self.roles.text.clone(),
            other_titles: self.other_titles.text.clone(),
            locations: self.locations.text.clone(),
            seniority: self.seniority.text.clone(),
            companies: self.companies.text.clone(),
            avoid: self.avoid.text.clone(),
        }
    }

    /// Which of the companies typed the app can follow, after their text changed.
    pub fn check_companies(&mut self) {
        self.company_checks = store::split_list(&self.companies.text)
            .into_iter()
            .map(|name| {
                let known = !jsa_feeds::find_boards(&name).is_empty();
                (name, known)
            })
            .collect();
    }

    pub fn profile_changed(&self) -> bool {
        self.profile_texts() != self.saved
    }

    /// A CV is saved, so jobs can be scored against it.
    pub fn cv_saved(&self) -> bool {
        !self.saved.cv.trim().is_empty()
    }

    /// Is any AI account connected?
    pub fn signed_in(&self) -> bool {
        !self.connected.is_empty()
    }

    pub fn finish_setup(&mut self) {
        self.setup_open = false;
        self.screen = Screen::Jobs;
    }

    pub fn notify_application(&mut self, id: &str, message: &str) {
        self.application_alerts.retain(|(job, _)| job != id);
        if self.jobs.iter().any(|(job, _)| job.id == id) {
            self.application_alerts.push((id.into(), message.into()));
        }
    }

    pub fn open_job(&mut self, job_id: &str) {
        self.select(Some(job_id.to_owned()));
        self.screen = Screen::Jobs;
    }

    /// Every change of the selected job goes through here: what belonged to the job left behind
    /// is cleared, and the new job's documents are laid out when it has them.
    pub fn select(&mut self, id: Option<String>) {
        self.application_alerts
            .retain(|(job, _)| Some(job) != id.as_ref());
        if self.selected != id {
            self.showing_letter = false;
            self.direction = TextEdit::default();
            self.preview_error = None;
            self.submit_for_me = false;
            self.line_edit = None;
            self.open_asks.clear();
            self.posting_text = TextEdit::default();
        }
        self.job_menu = false;
        self.selected = id;
        match self.selected.clone() {
            Some(id) => {
                prepare::show(self, &id);
                apply::show(self, &id);
            }
            None => {
                self.preview = None;
                self.application = None;
            }
        }
    }

    /// Whether a task is waiting for the person: to answer one of its questions, or in Chrome.
    pub fn waiting(&self, run: &Run) -> bool {
        self.asking(run) || self.in_chrome(run)
    }

    fn asking(&self, run: &Run) -> bool {
        !run.session.is_empty() && self.questions.iter().any(|q| q.session == run.session)
    }

    /// Whether a task handed its browser tab to the person and waits for them.
    pub fn in_chrome(&self, run: &Run) -> bool {
        !run.session.is_empty()
            && self.per_job.values().any(|p| {
                p.handoff.is_some() && p.run.as_ref().is_some_and(|r| r.session == run.session)
            })
    }

    /// What a task is doing, in words: waiting for an answer while one of its questions is open.
    pub fn status_of(&self, run: &Run) -> String {
        if self.asking(run) {
            WAITING.to_owned()
        } else if self.in_chrome(run) && run.status != apply::HANDING_OVER {
            apply::IN_CHROME.to_owned()
        } else {
            run.status.clone()
        }
    }

    /// Waiting for an answer, destination confirmation or review.
    pub fn needs_person(&self, job: &Job) -> bool {
        if let Some(run) = self.run_for(&job.id) {
            return self.waiting(run);
        }
        !self.apply_queued(&job.id)
            && (job.status == Status::Filled
                || self
                    .per_job
                    .get(&job.id)
                    .is_some_and(|p| p.pending_form.is_some() || p.apply_failed.is_some()))
    }

    pub fn selected_job(&self) -> Option<&(Job, Option<Score>)> {
        let id = self.selected.as_deref()?;
        self.jobs.iter().find(|(job, _)| job.id == id)
    }

    /// The job a question is about, when it comes from a task the app started.
    pub fn job_for_session(&self, session: &str) -> Option<&Job> {
        let id = self.job_id_for_session(session)?;
        self.jobs
            .iter()
            .map(|(job, _)| job)
            .find(|job| job.id == *id)
    }

    fn job_id_for_session(&self, session: &str) -> Option<&String> {
        self.per_job
            .iter()
            .find(|(_, p)| p.run.as_ref().is_some_and(|r| r.session == session))
            .map(|(id, _)| id)
    }

    pub(crate) fn client(&self) -> Option<Client> {
        self.server.as_ref().map(|s| s.client.clone())
    }

    pub fn has_cv(&self) -> bool {
        !self.cv.text.trim().is_empty()
    }

    pub fn run_for(&self, job_id: &str) -> Option<&Run> {
        self.per_job.get(job_id)?.run.as_ref()
    }

    /// The job's cached employer logo.
    pub fn logo(&self, job_id: &str) -> Option<&Pixels> {
        self.per_job.get(job_id)?.logo.as_ref()
    }

    /// How many jobs the assistant is working on.
    pub fn running(&self) -> usize {
        self.per_job.values().filter(|p| p.run.is_some()).count()
    }

    /// The job's transient state, made when it has none.
    pub fn per_job_mut(&mut self, job_id: &str) -> &mut PerJob {
        self.per_job.entry(job_id.to_owned()).or_default()
    }

    /// Changes the job's run, when it has one.
    pub(crate) fn update_run(&mut self, job_id: &str, change: impl FnOnce(&mut Run)) {
        if let Some(run) = self.per_job.get_mut(job_id).and_then(|p| p.run.as_mut()) {
            change(run);
        }
    }

    /// The question asked in the open chat itself, not about one job or in another chat.
    pub fn chat_question(&self) -> Option<&Question> {
        self.questions.iter().find(|q| {
            self.job_for_session(&q.session).is_none()
                && !self
                    .chats
                    .iter()
                    .any(|c| c.id != self.chat_id && c.session.as_ref() == Some(&q.session))
        })
    }

    /// The jobs as the folder holds them, and the search run again over them, so a renamed or
    /// deleted job never leaves a result behind.
    pub(crate) fn reload_jobs(&mut self) {
        self.jobs = self.paths.load_jobs();
        self.application_alerts
            .retain(|(id, _)| self.jobs.iter().any(|(job, _)| &job.id == id));
        self.answers = self.paths.load_answers();
        if !self.search_query.text.trim().is_empty() {
            self.search_hits = self.paths.search(&self.search_query.text);
        }
        logo::sync(self);
    }
}

/// Start OpenCode and find out whether the person is signed in. Called once the window is up.
/// Starts the assistant again after it could not start.
pub fn retry_start(s: &mut State) {
    if let (Phase::Failed(_), Some(handle)) = (&s.phase, s.handle.clone()) {
        s.phase = Phase::Starting;
        boot(handle);
    }
}

pub fn boot(handle: AppHandle<State>) {
    let paths = Paths::new();
    let claude = handle.clone();
    std::thread::spawn(move || {
        if claude_code::find().is_some_and(|bin| claude_code::signed_in(&bin)) {
            claude.update(|s, _| s.claude_ready = true);
        }
    });
    std::thread::spawn(move || match opencode::start(&paths) {
        Err(e) => handle.update(move |s, _| s.phase = Phase::Failed(e)),
        Ok(server) => {
            let client = server.client.clone();
            apply::close_gates(&client, &paths);
            handle.update(move |s, _| {
                s.server = Some(server);
                s.phase = Phase::Ready;
            });
            refresh_sign_in(&client, &handle, &paths);
            // `opencode::start` set up the logins' store; once it is there it can be read.
            if let Some(logins) = Logins::new(&paths).filter(|l| l.ensure().is_ok()) {
                let handle = handle.clone();
                std::thread::spawn(move || {
                    let listed = logins.list();
                    handle.update(move |s, _| {
                        s.logins = Some(logins);
                        match listed {
                            Ok(list) => s.login_list = list,
                            Err(e) => s.login_note = Some(e),
                        }
                    });
                });
            }
            watch_extension(handle.clone());
            daily_find(handle.clone(), paths);
            follow_events(client, handle);
        }
    });
}

pub(crate) fn refresh_sign_in(client: &Client, handle: &AppHandle<State>, paths: &Paths) {
    let connected = client.connected_providers();
    if matches!(&connected, Ok(c) if c.iter().any(|p| p == "claude-agent")) {
        client.wait_for_models("claude-agent", Duration::from_secs(30));
    }
    let model = if matches!(&connected, Ok(c) if !c.is_empty()) {
        client.model().ok()
    } else {
        None
    };
    let (model, models) = chat::chosen_model(client, paths, model);
    let recent = chat::recent_models(paths);
    let accounts = client.accounts().unwrap_or_default();
    handle.update(move |s, _| match connected {
        Ok(connected) => {
            // Signed out: the first-run steps show again, with the sign-in step to do.
            s.setup_open |= connected.is_empty();
            s.connected = connected;
            s.model = model;
            s.models = models;
            s.recent_models = recent;
            s.accounts = accounts;
        }
        Err(e) => s.error = Some(e),
    });
}

/// Keep reading the event stream for as long as the app runs. The stream can drop events while
/// reconnecting, so open questions are fetched again on every connect.
fn follow_events(client: Client, handle: AppHandle<State>) {
    loop {
        if let Ok(forms) = client.pending_forms() {
            handle.update(move |s, _| {
                forms.iter().for_each(|form| {
                    s.add_question(form);
                })
            });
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
        let chat = self.chat_busy
            && self
                .chat_session
                .as_deref()
                .is_some_and(|c| data["sessionID"] == c);
        match event["type"].as_str().unwrap_or_default() {
            // The chat's reply as it is written, so a turn is not silent until the end.
            "session.text.started" if chat => {
                self.chat_stream.clear();
                true
            }
            "session.text.delta" if chat => {
                self.chat_stream
                    .push_str(data["delta"].as_str().unwrap_or_default());
                true
            }
            // The tool's name comes when the assistant starts writing its call.
            "session.tool.input.started" => {
                let name = data["name"].as_str().unwrap_or_default();
                // Waiting for an answer follows the open questions (`status_of`), not the tool.
                if name == "question" {
                    return false;
                }
                if chat {
                    self.chat_progress = describe_tool(name).to_owned();
                    return true;
                }
                let (session, call) = (
                    data["sessionID"].as_str().unwrap_or_default(),
                    data["id"].as_str().unwrap_or_default(),
                );
                if apply::on_tool(self, session, call, Some(name)) && name == apply::HANDOFF_TOOL {
                    return true;
                }
                let Some(job) = self.per_job.values_mut().find(|p| {
                    p.run
                        .as_ref()
                        .is_some_and(|r| data["sessionID"] == r.session.as_str())
                }) else {
                    return false;
                };
                // While preparing documents, the step says more than the tool does.
                let status = job.step.unwrap_or(describe_tool(name)).to_owned();
                if let Some(run) = job.run.as_mut() {
                    run.status = status;
                }
                true
            }
            "session.tool.success" | "session.tool.failed" => apply::on_tool(
                self,
                data["sessionID"].as_str().unwrap_or_default(),
                data["id"].as_str().unwrap_or_default(),
                None,
            ),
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
        let (Some(id), Some(session)) = (form["id"].as_str(), form["sessionID"].as_str()) else {
            return false;
        };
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
                        title: [&f["description"], &f["title"]]
                            .into_iter()
                            .filter_map(|v| v.as_str())
                            .find(|t| !t.trim().is_empty())
                            .unwrap_or_default()
                            .to_owned(),
                        options: f["options"]
                            .as_array()
                            .map(|o| {
                                o.iter()
                                    .filter_map(|x| {
                                        x["label"]
                                            .as_str()
                                            .or(x["value"].as_str())
                                            .map(str::to_owned)
                                    })
                                    .filter(|o| !free_text_prompt(o))
                                    .collect()
                            })
                            .unwrap_or_default(),
                        picked: None,
                        own: TextEdit::default(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.questions.push(Question {
            session: session.to_owned(),
            form: id.to_owned(),
            fields,
            at: 0,
        });
        // An application that waits for an answer lets the next one start.
        if let Some(job) = self.job_id_for_session(session).cloned()
            && self.apply_running(&job)
        {
            apply::advance(self);
        }
        true
    }
}

/// An offered answer that only invites the person to type their own, such as "Type your answer".
fn free_text_prompt(option: &str) -> bool {
    let o = option.to_lowercase();
    o.starts_with("type ") || o.starts_with("write ") || o.contains("your own")
}

/// What a task shows while one of its questions is open.
pub const WAITING: &str = "Waiting for your answer";

/// What the assistant is doing, in words for the person.
fn describe_tool(name: &str) -> &'static str {
    match name {
        "webfetch" => "Reading the job posting",
        "read" | "glob" | "grep" | "list" => "Reading your files",
        "edit" | "write" | "patch" => "Writing up the result",
        "skill" => "Getting ready",
        n if n == "execute" || n.starts_with("browse") => "Working in your browser",
        _ => "Working",
    }
}

/// Why nothing can run yet: the assistant is still starting, or no AI account is connected.
pub(crate) fn not_ready(s: &State) -> String {
    match s.phase {
        Phase::Starting => "The assistant is still starting. Try again in a few seconds.".into(),
        _ => opencode::NO_ACCOUNT.into(),
    }
}

/// Connect a provider that signs in in the browser (`opencode::Connect::OAuth`, or Claude's
/// `opencode::Connect::ClaudeCode`).
pub fn connect_oauth(s: &mut State, provider: &'static str) {
    let (method, server) = match opencode::provider(provider).map(|p| p.connect) {
        Some(opencode::Connect::OAuth { method, server }) => (method, server),
        Some(opencode::Connect::ClaudeCode) => return connect_claude(s, provider),
        _ => return,
    };
    let (Some(client), Some(handle)) = (s.client(), s.handle.clone()) else {
        return;
    };
    s.sign_in = SignIn::Waiting {
        provider,
        code: None,
    };
    let paths = s.paths.clone();
    std::thread::spawn(move || {
        let outcome = (|| -> Result<(), String> {
            let start = client.connect_oauth(provider, method, server)?;
            let (url, code) = (start.url, start.instructions);
            handle.update(move |s, tx: &mut Tx| {
                s.sign_in = SignIn::Waiting { provider, code };
                let _ = tx.open_url(&url);
            });
            // The sign-in page is valid for ten minutes.
            for _ in 0..300 {
                std::thread::sleep(Duration::from_secs(2));
                match client.connect_status(provider, &start.attempt)?.as_str() {
                    "complete" => return Ok(()),
                    "failed" => {
                        return Err("The sign-in did not go through. Please try again.".into());
                    }
                    "expired" => break,
                    _ => {}
                }
            }
            Err("The sign-in page timed out. Please try again.".into())
        })();
        finish_connect(&client, &handle, &paths, outcome);
    });
}

/// Claude runs on the person's own Claude Code: find it (or open its install page), sign it in
/// with Claude's own sign-in when it is not, then connect OpenCode's Claude Agent to it.
fn connect_claude(s: &mut State, provider: &'static str) {
    let (Some(client), Some(handle)) = (s.client(), s.handle.clone()) else {
        return;
    };
    s.sign_in = SignIn::Waiting {
        provider,
        code: None,
    };
    let paths = s.paths.clone();
    std::thread::spawn(move || {
        let outcome = (|| -> Result<(), String> {
            let Some(bin) = claude_code::find() else {
                handle.update(|_, tx: &mut Tx| {
                    let _ = tx.open_url(claude_code::INSTALL_PAGE);
                });
                return Err("Claude works through the Claude Code app, which is not on this computer yet. Its install page is open in your browser: install it, then sign in with Claude again.".into());
            };
            if !claude_code::signed_in(&bin) {
                let mut sign_in = claude_code::start_sign_in(&bin)
                    .map_err(|e| format!("Claude Code could not start its sign-in: {e}"))?;
                // Claude's sign-in page waits in the browser; give it ten minutes.
                let mut done = false;
                for _ in 0..300 {
                    std::thread::sleep(Duration::from_secs(2));
                    done = claude_code::signed_in(&bin);
                    if done || !matches!(sign_in.try_wait(), Ok(None)) {
                        break;
                    }
                }
                let _ = sign_in.kill();
                let _ = sign_in.wait();
                if !done && !claude_code::signed_in(&bin) {
                    return Err("The Claude sign-in did not finish. Please try again.".into());
                }
            }
            client.connect_external(provider, "claude-login")
        })();
        finish_connect(&client, &handle, &paths, outcome);
    });
}

/// Save the API key typed for `key_provider`. The field is cleared at once; OpenCode keeps the key.
pub fn connect_key(s: &mut State) {
    let key = s.api_key.text.trim().to_owned();
    let provider = s.key_provider;
    let (Some(client), Some(handle)) = (s.client(), s.handle.clone()) else {
        return;
    };
    if key.is_empty() {
        return;
    }
    s.api_key = TextEdit::default();
    s.sign_in = SignIn::Waiting {
        provider,
        code: None,
    };
    let paths = s.paths.clone();
    std::thread::spawn(move || {
        let outcome = client
            .connect_key(provider, &key)
            .map_err(|e| format!("The key was not saved: {e}"));
        finish_connect(&client, &handle, &paths, outcome);
    });
}

fn finish_connect(
    client: &Client,
    handle: &AppHandle<State>,
    paths: &Paths,
    outcome: Result<(), String>,
) {
    refresh_sign_in(client, handle, paths);
    handle.update(move |s, _| {
        s.sign_in = match outcome {
            Ok(()) => {
                // Someone adding another account from Settings goes back there once it works.
                if s.adding_account {
                    s.adding_account = false;
                    s.setup_open = false;
                }
                SignIn::Idle
            }
            Err(e) => SignIn::Failed(e),
        }
    });
}

pub fn save_profile(s: &mut State) {
    let profile = Profile {
        target_roles: store::split_list(&s.roles.text),
        other_titles: store::split_list(&s.other_titles.text),
        locations: store::split_list(&s.locations.text),
        seniority: s.seniority.text.trim().to_owned(),
        companies: store::split_list(&s.companies.text),
        avoid: store::split_list(&s.avoid.text),
        sites: s.sites.clone(),
    };
    let kept = match s.profile_unread {
        true => s.paths.keep_unread_profile(),
        false => Ok(()),
    };
    match kept
        .and_then(|_| s.paths.save_cv(&s.cv.text))
        .and_then(|_| s.paths.save_profile(&profile))
    {
        Ok(()) => {
            s.profile_unread = false;
            s.saved = s.profile_texts();
            s.profile_note = None;
        }
        Err(e) => s.profile_note = Some(format!("Your changes could not be saved: {e}")),
    }
}

/// The text as one job link: a single `http` or `https` address with a host and no spaces.
pub fn job_url(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() || t.contains(char::is_whitespace) {
        return None;
    }
    let url = url::Url::parse(t).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|h| !h.is_empty()))
        .then(|| t.to_owned())
}

/// The person pasted a job link in the Jobs bar: keep it, show it, then score it.
pub fn add_job(s: &mut State) {
    let url = s.url.text.clone();
    // Cleared first: starting the check may say why it cannot run.
    s.error = None;
    match add_job_url(s, &url) {
        Ok(id) => {
            s.url = TextEdit::default();
            s.select(Some(id));
        }
        Err(e) => s.error = Some(e),
    }
}

/// Keeps a job link and starts reading and scoring it. Returns the job's id; a link whose job is
/// still here returns that job. A pasted link is taken even when it was seen before.
pub fn add_job_url(s: &mut State, url: &str) -> Result<String, String> {
    let Some(url) = job_url(url) else {
        return Err("Paste the full link to the job, starting with https://".into());
    };
    let key = jsa_feeds::dedupe_key(&url);
    if let Some(id) = s
        .jobs
        .iter()
        .find(|(job, _)| jsa_feeds::dedupe_key(&job.url) == key)
        .map(|(job, _)| job.id.clone())
    {
        return Ok(id);
    }
    let id = s.paths.new_job_id("", "");
    let job = Job {
        id: id.clone(),
        url,
        source: "pasted".into(),
        added: store::today(),
        ..Job::default()
    };
    s.paths
        .save_job(&job)
        .and_then(|_| s.paths.mark_seen([job.url.as_str()]))
        .and_then(|_| s.paths.write_posting(&job))?;
    s.reload_jobs();
    read_and_score(s, &id);
    Ok(id)
}

pub fn score_job(s: &mut State, job_id: &str) {
    let (Some(client), Some(handle), Some(model)) = (s.client(), s.handle.clone(), s.model.clone())
    else {
        s.error = Some(not_ready(s));
        return;
    };
    if s.run_for(job_id).is_some() {
        return;
    }
    let job = s.per_job_mut(job_id);
    job.prepare_failed = None;
    job.run = Some(Run::new("Starting"));
    let paths = s.paths.clone();
    let job_id = job_id.to_owned();
    std::thread::spawn(move || score_now(&handle, &client, &paths, &model, &job_id));
}

/// The person pasted the text of a posting the assistant could not open: kept with the job, then
/// checked like any other.
pub fn use_posting_text(s: &mut State, job_id: &str) {
    let text = s.posting_text.text.trim().to_owned();
    if text.is_empty() || s.run_for(job_id).is_some() {
        return;
    }
    let kept = s
        .paths
        .update_job(job_id, |job| job.description = text)
        .and_then(|job| s.paths.write_posting(&job));
    match kept {
        Ok(()) => {
            s.posting_text = TextEdit::default();
            s.reload_jobs();
            score_job(s, job_id);
        }
        Err(e) => s.error = Some(e),
    }
}

/// How many jobs are checked at once.
const SCORE_TOGETHER: usize = 3;

/// Scores the jobs a few at a time, saying how far it got. A job already being checked, such as
/// one the person started, is left to that check.
pub(crate) fn score_jobs(
    handle: &AppHandle<State>,
    client: &Client,
    paths: &Paths,
    model: &ModelRef,
    ids: &[String],
    progress: &dyn Fn(String),
) {
    for (i, chunk) in ids.chunks(SCORE_TOGETHER).enumerate() {
        if client.stopped() {
            return;
        }
        let from = i * SCORE_TOGETHER + 1;
        progress(format!(
            "Checking jobs {from} to {} of {} against your CV",
            from + chunk.len() - 1,
            ids.len()
        ));
        std::thread::scope(|scope| {
            for id in chunk {
                let (handle, client) = (handle.clone(), client.clone());
                scope.spawn(move || {
                    if claim_score(&handle, id) {
                        score_now(&handle, &client, paths, model, id);
                    }
                });
            }
        });
    }
}

/// Marks a job as being checked, from a background thread. False when a check of it is already
/// running, such as one the person started.
pub(crate) fn claim_score(handle: &AppHandle<State>, job_id: &str) -> bool {
    let id = job_id.to_owned();
    ask(handle, move |s| {
        if s.run_for(&id).is_some() {
            return false;
        }
        s.per_job_mut(&id).run = Some(Run::new("Starting"));
        true
    }) == Some(true)
}

/// Scores one job on the calling thread, showing it as being checked meanwhile.
pub(crate) fn score_now(
    handle: &AppHandle<State>,
    client: &Client,
    paths: &Paths,
    model: &ModelRef,
    job_id: &str,
) {
    let id = job_id.to_owned();
    handle.update(move |s, _| {
        let job = s.per_job_mut(&id);
        if job.run.is_none() {
            job.run = Some(Run::new("Starting"));
        }
    });
    let result = run_score(client, paths, model, job_id, |session| {
        let (id, sid) = (job_id.to_owned(), session.to_owned());
        handle.update(move |s, _| s.update_run(&id, |run| run.session = sid));
    });
    let job_id = job_id.to_owned();
    // Stopped by the person: the job waits to be checked, as before.
    let stopped = client.stopped() && result.is_err();
    handle.update(move |s, _| {
        if stopped {
            s.per_job_mut(&job_id).run = None;
        } else {
            s.finish_score(&job_id, result);
        }
    });
}

/// Runs the scoring skill and checks what it wrote. The file is the result, so a file that does
/// not parse is sent back to the assistant once before giving up. The conversation is deleted at
/// the end: nothing picks it up again. `on_session` hears its id.
pub(crate) fn run_score(
    client: &Client,
    paths: &Paths,
    model: &ModelRef,
    job_id: &str,
    on_session: impl Fn(&str),
) -> Result<Score, String> {
    let _ = std::fs::remove_file(paths.job_dir(job_id).join("score.json"));
    let job = paths.load_job(job_id)?;
    if job.description.trim().is_empty() && find::needs_source(&job.url) {
        let score = Score {
            error: Some("I couldn't confirm this job on the employer's site.".into()),
            ..Score::default()
        };
        store::write_json(&paths.job_dir(job_id).join("score.json"), &score)?;
        return Ok(score);
    }
    let mut request = score_prompt(paths, job_id)?;
    let session = client.create_session(
        &format!("Score {job_id}"),
        model,
        json!({ "jobID": job_id, "kind": "score" }),
    )?;
    on_session(&session);
    let result = (|| {
        let mut last = String::new();
        for _ in 0..2 {
            client.prompt(&session, &request, "ja-score")?;
            client.wait(&session)?;
            client.finished(&session)?;
            match paths
                .load_score(job_id)
                .and_then(|score| score.check().map(|_| score))
            {
                Ok(score) => return Ok(score),
                Err(e) => {
                    request = format!(
                        "jobs/{job_id}/score.json is not usable: {e}. Write the file again, following the skill exactly."
                    );
                    last = e;
                }
            }
        }
        Err(format!(
            "The assistant's result could not be read ({last})."
        ))
    })();
    let _ = client.delete_session(&session);
    result
}

/// The scoring task with what it needs inside it, so the assistant reads no files: the posting
/// when its text is known, the numbered CV, the profile and the saved answers.
fn score_prompt(paths: &Paths, job_id: &str) -> Result<String, String> {
    let job = paths.load_job(job_id)?;
    let file = |name: &str| std::fs::read_to_string(paths.data.join(name)).unwrap_or_default();
    let posting = if job.description.trim().is_empty() {
        format!(
            "The posting's text is not known yet. Read it at {}",
            job.url
        )
    } else {
        let head: Vec<&str> = [&job.title, &job.company, &job.location, &job.url]
            .into_iter()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .collect();
        format!(
            "<posting>\n{}\n\n{}\n</posting>",
            head.join("\n"),
            job.description.trim()
        )
    };
    Ok(format!(
        "Score the job in jobs/{job_id}/.\n\n{posting}\n\n<cv.md>\n{}</cv.md>\n\n<profile.json>\n{}\n</profile.json>\n\n<answers.json>\n{}\n</answers.json>",
        file("cv.md"),
        file("profile.json").trim(),
        file("answers.json").trim(),
    ))
}

impl State {
    fn finish_score(&mut self, job_id: &str, result: Result<Score, String>) {
        if let Some(job) = self.per_job.get_mut(job_id) {
            job.run = None;
        }
        let updated = self
            .paths
            .update_job(job_id, |job| Self::scored(job, &result));
        let mut job = match updated {
            Ok(job) => job,
            Err(e) => {
                let dir = self.paths.job_dir(job_id);
                if dir.join("job.json").exists() {
                    self.error = Some(e);
                } else {
                    // Deleted meanwhile. A check not stopped in time may have made the folder
                    // again for its own score.json.
                    if only_score(&dir) {
                        let _ = std::fs::remove_dir_all(&dir);
                    }
                    self.per_job.remove(job_id);
                }
                self.reload_jobs();
                return;
            }
        };
        if let Err(e) = self.paths.write_posting(&job) {
            self.error = Some(e);
        }
        match self.paths.rename_job(&mut job) {
            Ok(Some(new)) => {
                if let Some(held) = self.per_job.remove(job_id) {
                    self.per_job.insert(new.clone(), held);
                }
                self.chat_renamed(job_id, &new);
                if self.selected.as_deref() == Some(job_id) {
                    self.reload_jobs();
                    self.selected = Some(new.clone());
                    prepare::show(self, &new);
                }
            }
            Ok(None) => {}
            Err(e) => self.error = Some(format!("The job's folder could not be renamed: {e}")),
        }
        self.reload_jobs();
    }

    /// The job as a finished check leaves it.
    fn scored(job: &mut Job, result: &Result<Score, String>) {
        let note = match result {
            Ok(score) => match &score.error {
                Some(problem) => {
                    if !job.status.hand_set() {
                        job.status = Status::Unreadable;
                    }
                    problem.clone()
                }
                None => {
                    // Where the person said an application stands stays as they said.
                    if !job.status.hand_set() {
                        job.status = Status::Scored;
                    }
                    if job.company.is_empty() {
                        job.company = score.company.clone();
                    }
                    if job.title.is_empty() {
                        job.title = score.title.clone();
                    }
                    if job.location.is_empty() {
                        job.location = score.location.clone();
                    }
                    if job.logo_url.is_empty()
                        && let Some(url) = score.logo_url.as_deref().and_then(logo::safe_logo_url)
                    {
                        job.logo_url = url;
                    }
                    format!("Scored {:.1}", score.score)
                }
            },
            Err(e) => {
                if !job.status.hand_set() {
                    job.status = Status::Failed;
                }
                e.clone()
            }
        };
        let event = match &result {
            Ok(score) if score.error.is_none() => "scored",
            Ok(_) => "unreadable",
            Err(_) => "failed",
        };
        job.history.push(HistoryEntry {
            date: store::today(),
            status: event.into(),
            note,
        });
    }
}

/// A job folder holding nothing but a check's `score.json`.
fn only_score(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries
            .flatten()
            .all(|entry| entry.file_name() == "score.json")
    })
}

/// Removes a job completely: stops the assistant's work on it, deletes its conversations (the one
/// running now, and the applying one), then its folder.
pub fn delete_job(s: &mut State, job_id: &str) {
    let mut sessions: Vec<String> = s
        .paths
        .load_job(job_id)
        .map(|job| [vec![job.apply_session], job.sessions].concat())
        .unwrap_or_default()
        .into_iter()
        .filter(|id| !id.is_empty())
        .collect();
    apply::withdraw(s, job_id);
    if let Some(run) = s.per_job.remove(job_id).and_then(|job| job.run)
        && !run.session.is_empty()
        && !sessions.contains(&run.session)
    {
        sessions.push(run.session);
    }
    s.questions.retain(|q| !sessions.contains(&q.session));
    s.jobs.retain(|(job, _)| job.id != job_id);
    s.search_hits.retain(|hit| hit.job_id != job_id);
    s.preview.take_if(|p| p.job_id == job_id);
    if s.selected.as_deref() == Some(job_id) {
        let next = s.jobs.first().map(|(job, _)| job.id.clone());
        s.select(next);
    }
    apply::advance(s);
    let (client, handle, paths, id) = (
        s.client(),
        s.handle.clone(),
        s.paths.clone(),
        job_id.to_owned(),
    );
    std::thread::spawn(move || {
        if let Some(client) = client {
            for session in &sessions {
                let _ = client.interrupt(session);
                let _ = client.delete_session(session);
            }
        }
        if let (Err(e), Some(handle)) = (paths.remove_job(&id), handle) {
            handle.update(move |s, _| {
                s.error = Some(format!("The job's folder could not be deleted: {e}"));
                s.reload_jobs();
            });
        }
    });
}

/// Finds the jobs whose files hold every word of `search_query`.
pub fn search(s: &mut State) {
    s.search_hits = s.paths.search(&s.search_query.text);
}

/// Shows the job's folder in Finder or Explorer.
pub fn reveal_job(s: &mut State, job_id: &str) {
    reveal(s, &s.paths.job_dir(job_id));
}

/// Shows the folder holding all of the person's data in Finder or Explorer.
pub fn reveal_data(s: &mut State) {
    reveal(s, &s.paths.data.clone());
}

pub(crate) fn reveal(s: &mut State, path: &Path) {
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

/// The person picks one of the offered answers. With more parts to come, the next one shows.
pub fn pick_answer(s: &mut State, form: &str, option: usize) {
    let Some(q) = s.questions.iter_mut().find(|q| q.form == form) else {
        return;
    };
    let last = q.at + 1 >= q.fields.len();
    if let Some(f) = q.fields.get_mut(q.at).filter(|f| option < f.options.len()) {
        f.picked = Some(option);
        f.own = TextEdit::default();
        if !last {
            q.at += 1;
        }
    }
}

/// On to the next part of a question once this one has an answer, and after the last, sent.
pub fn next_answer(s: &mut State, form: &str) {
    let Some(q) = s.questions.iter_mut().find(|q| q.form == form) else {
        return;
    };
    if q.fields.get(q.at).is_some_and(|f| f.reply().is_none()) {
        return;
    }
    if q.at + 1 < q.fields.len() {
        q.at += 1;
    } else {
        answer_question(s, form);
    }
}

/// The person does not want to answer: the assistant carries on without.
pub fn skip_question(s: &mut State, form: &str) {
    let Some(index) = s.questions.iter().position(|q| q.form == form) else {
        return;
    };
    let question = s.questions.remove(index);
    let (Some(client), Some(handle)) = (s.client(), s.handle.clone()) else {
        return;
    };
    std::thread::spawn(move || {
        if let Err(e) = client.cancel_form(&question.session, &question.form) {
            ask_again(&client, &handle, index, question, e);
        }
    });
}

/// Send the person's answers back to the assistant and keep them for next time.
pub fn answer_question(s: &mut State, form: &str) {
    let Some(index) = s.questions.iter().position(|q| q.form == form) else {
        return;
    };
    if !s.questions[index].answered() {
        return;
    }
    let question = s.questions.remove(index);
    let job_id = s.job_id_for_session(&question.session).cloned();
    let mut answer = serde_json::Map::new();
    for field in &question.fields {
        let text = field.reply().unwrap_or_default();
        answer.insert(field.key.clone(), Value::String(text.to_owned()));
        if let Err(e) = s.paths.add_answer(&field.title, text, job_id.clone()) {
            s.error = Some(e);
        }
    }
    s.answers = s.paths.load_answers();
    // Kept first, so an answer is never lost with the engine.
    let Some(client) = s.client() else { return };
    let handle = s.handle.clone();
    std::thread::spawn(move || {
        if let (Err(e), Some(handle)) = (
            client.reply_form(&question.session, &question.form, Value::Object(answer)),
            handle,
        ) {
            ask_again(&client, &handle, index, question, e);
        }
    });
}

/// After an answer or a skip that did not reach the assistant: the question shows again, as the
/// person left it, while the assistant still waits for it.
fn ask_again(
    client: &Client,
    handle: &AppHandle<State>,
    at: usize,
    question: Question,
    problem: String,
) {
    let waiting = match client.pending_forms() {
        Ok(forms) => forms.iter().any(|f| f["id"] == question.form.as_str()),
        // When the engine cannot say, it shows again: a task is never left waiting unseen.
        Err(_) => true,
    };
    handle.update(move |s, _| {
        s.error = Some(problem);
        if waiting {
            s.put_back(at, question);
        }
    });
}

impl State {
    /// A question taken off the screen, back where it was, unless it is there again already.
    fn put_back(&mut self, at: usize, question: Question) {
        if !self.questions.iter().any(|q| q.form == question.form) {
            self.questions
                .insert(at.min(self.questions.len()), question);
            apply::advance(self);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_state() -> State {
        let root =
            std::env::temp_dir().join(format!("jsa-state-{}", uuid::Uuid::new_v4().simple()));
        let paths = Paths {
            data: root.join("data"),
            oc_config: root.join("c"),
            oc_home: root.join("h"),
            logins: root.join("deadbolt"),
            logs: root.join("l"),
        };
        State::open(paths, None)
    }

    fn score() -> Score {
        Score {
            company: "Acme".into(),
            title: "Data Analyst".into(),
            score: 4.2,
            summary: "Good fit.".into(),
            ..Score::default()
        }
    }

    /// Text pasted for a posting that could not be opened is what the next check reads.
    #[test]
    fn pasted_posting_text_is_kept_for_the_check() {
        let mut s = temp_state();
        let job = Job {
            id: "Acme-Data-Analyst".into(),
            url: "https://jobs.example.com/1".into(),
            status: Status::Unreadable,
            ..Job::default()
        };
        s.paths.save_job(&job).unwrap();
        s.reload_jobs();
        s.posting_text = TextEdit::new("  Data Analyst. You must know SQL.  ");
        use_posting_text(&mut s, &job.id);
        assert!(s.posting_text.text.is_empty());
        let prompt = score_prompt(&s.paths, &job.id).unwrap();
        assert!(prompt.contains("You must know SQL."), "{prompt}");
        assert!(!prompt.contains("Read it at"), "the link is not opened");
    }

    /// Only a question or a filled form counts as waiting for the person.
    #[test]
    fn filled_forms_need_the_person() {
        let mut s = temp_state();
        let job = |status| Job {
            id: "j1".into(),
            status,
            ..Job::default()
        };
        assert!(s.needs_person(&job(Status::Filled)));
        assert!(!s.needs_person(&job(Status::Ready)));
        s.per_job_mut("j1").run = Some(Run::new("Sending"));
        assert!(!s.needs_person(&job(Status::Filled)), "being worked on");
    }

    #[test]
    fn scoring_keeps_hand_statuses() {
        let mut s = temp_state();
        use Status::*;
        for (status, after) in [
            (Applied, Applied),
            (Interview, Interview),
            (NotForMe, NotForMe),
            (Sent, Sent),
            (Ready, Ready),
            (Found, Scored),
            (New, Scored),
            (Failed, Scored),
        ] {
            let id = format!("Acme-Data-Analyst-{}", status.as_str());
            let job = Job {
                id: id.clone(),
                company: "Acme".into(),
                title: "Data Analyst".into(),
                status,
                ..Job::default()
            };
            s.paths.save_job(&job).unwrap();
            s.finish_score(&id, Ok(score()));
            let job = s.paths.load_job(&id).unwrap();
            assert_eq!(job.status, after, "{status:?}");
            assert_eq!(job.history.last().unwrap().status, "scored");
            s.finish_score(&id, Err("stopped".into()));
            let job = s.paths.load_job(&id).unwrap();
            assert_eq!(
                job.status,
                if after == Scored { Failed } else { after },
                "{status:?}"
            );
        }
    }

    #[test]
    fn a_check_finishing_after_delete_leaves_nothing() {
        let mut s = temp_state();
        let id = "Acme-Data-Analyst-a1b2";
        // Deleted before the check's session was known: the model made the folder again.
        let dir = s.paths.job_dir(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("score.json"), "{}").unwrap();
        s.per_job_mut(id).run = Some(Run::new("Starting"));
        s.finish_score(id, Ok(score()));
        assert!(!dir.exists() && !s.per_job.contains_key(id) && s.error.is_none());
    }

    #[test]
    fn search_follows_rename_and_delete() {
        let mut s = temp_state();
        let id = s.paths.new_job_id("", "");
        let job = Job {
            id: id.clone(),
            url: "https://example.com/1".into(),
            description: "We need SQL.".into(),
            ..Job::default()
        };
        s.paths.save_job(&job).unwrap();
        s.paths.write_posting(&job).unwrap();
        s.reload_jobs();
        s.search_query = TextEdit::new("sql");
        search(&mut s);
        assert_eq!(
            s.search_hits
                .iter()
                .map(|h| h.job_id.as_str())
                .collect::<Vec<_>>(),
            [id.as_str()]
        );
        s.finish_score(&id, Ok(score()));
        let new = s.jobs[0].0.id.clone();
        assert!(new.starts_with("Acme-Data-Analyst-"), "{new}");
        assert_eq!(
            s.search_hits
                .iter()
                .map(|h| h.job_id.as_str())
                .collect::<Vec<_>>(),
            [new.as_str()]
        );
        delete_job(&mut s, &new);
        assert!(s.search_hits.is_empty() && s.jobs.is_empty());
    }

    #[test]
    fn import_saves_only_what_it_filled() {
        let mut s = temp_state();
        s.companies = TextEdit::new("Stripe");
        s.locations = TextEdit::new("Lagos");
        let profile = Profile {
            target_roles: vec!["Data Analyst".into()],
            ..Profile::default()
        };
        let filled = import::Filled {
            roles: true,
            ..Default::default()
        };
        s.finish_import(Ok(import::Imported {
            cv: "Amara Okafor".into(),
            profile,
            filled,
            note: None,
        }));
        assert_eq!(s.saved.cv, "Amara Okafor");
        assert_eq!(s.roles.text, "Data Analyst");
        assert_eq!(s.saved.roles, "Data Analyst");
        assert_eq!(
            (s.locations.text.as_str(), s.saved.locations.as_str()),
            ("Lagos", ""),
            "an edit the import did not touch stays unsaved"
        );
        assert_eq!(
            (s.companies.text.as_str(), s.saved.companies.as_str()),
            ("Stripe", "")
        );
        assert!(s.profile_changed());
    }

    #[test]
    fn an_import_the_assistant_could_not_read_says_why() {
        let mut s = temp_state();
        s.finish_import(Ok(import::Imported {
            cv: "Amara Okafor".into(),
            profile: Profile::default(),
            filled: import::Filled::default(),
            note: Some("Your AI account needs connecting again.".into()),
        }));
        assert_eq!(s.saved.cv, "Amara Okafor", "the CV is kept all the same");
        assert_eq!(
            s.import_note.as_deref(),
            Some("Your AI account needs connecting again.")
        );
    }

    #[test]
    fn documents_stay_after_a_status_change() {
        let mut s = temp_state();
        let job = Job {
            id: "Acme-Analyst-1a2b".into(),
            status: Status::Ready,
            ..Job::default()
        };
        s.paths.save_job(&job).unwrap();
        let dir = s.paths.job_dir(&job.id);
        for f in ["cv.json", "letter.json", "cv.pdf", "letter.pdf"] {
            std::fs::write(dir.join(f), "{}").unwrap();
        }
        for status in [
            Status::Applied,
            Status::Interview,
            Status::Offer,
            Status::Rejected,
        ] {
            set_status(&mut s, &job.id, status);
            let job = s.paths.load_job(&job.id).unwrap();
            assert_eq!(job.status, status);
            assert!(
                crate::ui::documents::shows_documents(&s, &job),
                "{status:?}"
            );
        }
        std::fs::remove_file(dir.join("letter.pdf")).unwrap();
        assert!(!crate::ui::documents::shows_documents(
            &s,
            &s.paths.load_job(&job.id).unwrap()
        ));
    }

    #[test]
    fn switching_and_deleting_jobs_leaves_nothing_behind() {
        let mut s = temp_state();
        for id in ["Acme-Analyst-1a2b", "Beta-Analyst-3c4d"] {
            s.paths
                .save_job(&Job {
                    id: id.into(),
                    status: Status::Scored,
                    added: id.into(),
                    ..Job::default()
                })
                .unwrap();
        }
        s.reload_jobs();
        s.select(Some("Acme-Analyst-1a2b".into()));
        s.showing_letter = true;
        s.direction = TextEdit::new("Lead with teaching");
        s.select(Some("Beta-Analyst-3c4d".into()));
        assert!(
            !s.showing_letter && s.direction.text.is_empty(),
            "nothing of one job's draft follows to another"
        );

        let id = "Beta-Analyst-3c4d";
        let job = s.per_job_mut(id);
        job.step = Some("Writing your CV");
        job.prepare_failed = Some(prepare::Failed {
            problem: "stopped".into(),
            direction: Some("x".into()),
        });
        s.preview_error = Some((id.into(), "bad".into()));
        delete_job(&mut s, id);
        assert!(!s.per_job.contains_key(id) && s.preview_error.is_none());
        assert_eq!(s.selected.as_deref(), Some("Acme-Analyst-1a2b"));
    }

    #[test]
    fn waiting_follows_the_open_questions() {
        let mut s = temp_state();
        let job = s.per_job_mut("j1");
        job.run = Some(Run {
            session: "ses1".into(),
            status: "Writing your CV".into(),
        });
        job.step = Some("Writing your CV");
        let question = |name: &str| json!({ "type": "session.tool.input.started", "data": { "sessionID": "ses1", "name": name } });
        s.on_event(&json!({ "type": "form.created", "data": { "form": { "id": "f1", "sessionID": "ses1", "fields": [] } } }));
        s.on_event(&question("question"));
        s.on_event(&question("read"));
        assert_eq!(
            s.status_of(s.run_for("j1").unwrap()),
            WAITING,
            "another tool call does not hide the open question"
        );
        s.on_event(&json!({ "type": "form.cancelled", "data": { "id": "f1" } }));
        assert_eq!(s.status_of(s.run_for("j1").unwrap()), "Writing your CV");
    }

    #[test]
    fn a_question_whose_answer_did_not_arrive_shows_again() {
        let mut s = temp_state();
        for id in ["f1", "f2", "f3"] {
            s.on_event(&json!({ "type": "form.created", "data": { "form": { "id": id, "sessionID": "ses1", "fields": [{ "key": "k", "title": "Visa?" }] } } }));
        }
        s.questions[1].fields[0].own = TextEdit::new("No");
        let question = s.questions.remove(1);
        s.put_back(1, question);
        let forms: Vec<&str> = s.questions.iter().map(|q| q.form.as_str()).collect();
        assert_eq!(forms, ["f1", "f2", "f3"], "back where it was");
        assert_eq!(
            s.questions[1].fields[0].own.text, "No",
            "with what was typed"
        );

        // Shown again meanwhile: not twice.
        let question = s.questions.remove(0);
        s.on_event(&json!({ "type": "form.created", "data": { "form": { "id": "f1", "sessionID": "ses1", "fields": [] } } }));
        s.put_back(0, question);
        assert_eq!(s.questions.len(), 3);
    }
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

    #[test]
    #[ignore = "starts the engine and spends model tokens"]
    fn score_rename_and_delete() {
        assert!(
            std::env::var_os("JSA_DATA_DIR").is_some(),
            "set JSA_DATA_DIR to a scratch folder"
        );
        let paths = Paths::new();
        paths.ensure().unwrap();
        let cv: Vec<&str> = include_str!("../../tests/fixtures/cv.md")
            .lines()
            .map(|l| l.split_once("] ").map_or("", |(_, t)| t))
            .collect();
        paths.save_cv(&cv.join("\n")).unwrap();
        std::fs::copy(
            "../tests/fixtures/profile.json",
            paths.data.join("profile.json"),
        )
        .unwrap();

        let server = opencode::start(&paths).unwrap();
        let client = server.client.clone();
        let model = client.model().unwrap();

        let mut s = State::new(None);
        s.server = Some(server);
        s.model = Some(model.clone());
        s.url = TextEdit::new(POSTING);
        add_job(&mut s); // keeps the job; scoring needs the window, so it is run below
        let id = s.selected.clone().unwrap();
        println!("added as {id}");
        assert!(id.starts_with("Job-"));
        assert!(paths.load_seen().contains(&jsa_feeds::dedupe_key(POSTING)));

        // Pasted link with the text read first, as `read_and_score` does, then one scoring run.
        find::read_pasted(&client, &model, &paths, &id).unwrap();
        let session = std::cell::RefCell::new(String::new());
        let started = std::time::Instant::now();
        let result = run_score(&client, &paths, &model, &id, |sid| {
            *session.borrow_mut() = sid.to_owned()
        });
        let session = session.into_inner();
        println!(
            "score: {:?} in {:?}",
            result.as_ref().map(|r| (r.score, &r.company, &r.logo_url)),
            started.elapsed()
        );
        assert!(
            !exists(&client, &session),
            "the scoring conversation is gone once it ends"
        );
        s.finish_score(&id, result);
        let new = s.selected.clone().unwrap();
        let job = paths.load_job(&new).unwrap();
        println!(
            "renamed to {new}: {:?}, {:?}",
            job.status,
            job.history.last().map(|h| &h.note)
        );
        assert!(!new.starts_with("Job-") && !paths.job_dir(&id).exists());
        assert_eq!(job.status, Status::Scored);
        println!(
            "search 'discord': {:?}",
            s.paths
                .search("discord")
                .iter()
                .map(|h| (&h.job_id, h.file))
                .collect::<Vec<_>>()
        );

        delete_job(&mut s, &new);
        for _ in 0..100 {
            if !paths.job_dir(&new).exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(!paths.job_dir(&new).exists());
        assert!(s.jobs.is_empty());
    }
}

// ---- Finding jobs, CV import, tracker housekeeping ---------------------------------------------

impl State {
    /// The jobs as the folder holds them now, for work that saved new ones.
    pub fn reload_found(&mut self) {
        self.reload_jobs();
    }
}

/// Asks the UI thread a question from a background thread and waits for the answer.
pub(crate) fn ask<T: Send + 'static>(
    handle: &AppHandle<State>,
    question: impl FnOnce(&mut State) -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    handle.update(move |s, _| {
        let _ = tx.send(question(s));
    });
    rx.recv_timeout(Duration::from_secs(30)).ok()
}

/// "Connect Chrome": adds the extension and pairs it, as far as the app can do that for the person.
pub fn connect_browser(s: &mut State) {
    let Some(handle) = s.handle.clone() else {
        return;
    };
    if std::mem::replace(&mut s.connecting, true) {
        return;
    }
    let bin = s.paths.oc_home.join("bin");
    std::thread::spawn(move || {
        let status = browse::connect(&bin);
        handle.update(move |s, _| {
            s.connecting = false;
            s.extension = Some(status);
        });
    });
}

/// Checks the browser extension every few seconds until it is connected, so its install help goes
/// away by itself.
fn watch_extension(handle: AppHandle<State>) {
    std::thread::spawn(move || {
        loop {
            let status = browse::status();
            let connected = status == BrowseStatus::Connected;
            handle.update(move |s, _| s.extension = Some(status));
            if connected {
                return;
            }
            std::thread::sleep(Duration::from_secs(10));
        }
    });
}

/// Runs "Find jobs" by itself once a day while the app is open, when the person is signed in and
/// has said what to look for.
fn daily_find(handle: AppHandle<State>, paths: Paths) {
    std::thread::spawn(move || {
        loop {
            if find::due(&paths) {
                // Claimed on the UI thread, so a press of "Find jobs" meanwhile does not start another.
                let claimed = ask(&handle, |s| match (s.client(), s.model.clone()) {
                    (Some(client), Some(model)) if s.signed_in() && !s.finding => {
                        s.finding = true;
                        Some((client, model))
                    }
                    _ => None,
                });
                if let Some(Some((client, model))) = claimed {
                    find::run(handle.clone(), client, model, paths.clone(), String::new());
                }
            }
            std::thread::sleep(Duration::from_secs(30 * 60));
        }
    });
}

/// "Find jobs": new postings from the employers the person follows and the job sites.
pub fn find_jobs(s: &mut State) {
    let (Some(client), Some(handle), Some(model)) = (s.client(), s.handle.clone(), s.model.clone())
    else {
        s.error = Some(not_ready(s));
        return;
    };
    if s.finding {
        return;
    }
    let profile = s.paths.load_profile();
    if profile.target_roles.is_empty() {
        s.find_notes = vec![
            "Add the roles you want on your Profile first, so we know what to look for.".into(),
        ];
        return;
    }
    s.finding = true;
    s.find_found = None;
    s.find_notes.clear();
    let paths = s.paths.clone();
    std::thread::spawn(move || find::run(handle, client, model, paths, String::new()));
}

/// A pasted link: read the posting (from the applicant system, or the job site in the browser),
/// then score it.
pub fn read_and_score(s: &mut State, job_id: &str) {
    if s.run_for(job_id).is_some() {
        return;
    }
    let (Some(client), Some(handle), Some(model)) = (s.client(), s.handle.clone(), s.model.clone())
    else {
        score_job(s, job_id);
        return;
    };
    s.per_job_mut(job_id).run = Some(Run::new("Reading the job posting"));
    let paths = s.paths.clone();
    let job_id = job_id.to_owned();
    std::thread::spawn(move || {
        if let Err(e) = find::read_pasted(&client, &model, &paths, &job_id) {
            eprintln!("Could not read {job_id} first: {e}");
        }
        handle.update(|s, _| s.reload_jobs());
        score_now(&handle, &client, &paths, &model, &job_id);
    });
}

/// "Choose a file": reads the CV out of a PDF, Word or text file and imports it, on a thread.
pub fn import_file(s: &mut State, path: &Path) {
    let path = path.to_owned();
    start_import(s, move || import::extract(&path));
}

/// Imports CV text: tidied by the assistant when its words check out, saved, and the profile's
/// empty fields filled. The text then shows in the CV box for the person to correct.
pub fn import_text(s: &mut State, raw: String) {
    if raw.trim().is_empty() {
        return;
    }
    start_import(s, move || Ok(raw));
}

fn start_import(s: &mut State, raw: impl FnOnce() -> Result<String, String> + Send + 'static) {
    if s.importing {
        return;
    }
    s.importing = true;
    s.import_note = None;
    let (client, model, paths) = (s.client(), s.model.clone(), s.paths.clone());
    let work = move || {
        raw().and_then(|raw| import::import_cv(client.as_ref(), model.as_ref(), &paths, &raw))
    };
    match s.handle.clone() {
        None => {
            let result = work();
            s.finish_import(result);
        }
        Some(handle) => drop(std::thread::spawn(move || {
            let result = work();
            handle.update(move |s, _| s.finish_import(result));
        })),
    }
}

impl State {
    /// Shows the imported CV and the fields the import filled, as saved. Other unsaved edits stay
    /// unsaved.
    fn finish_import(&mut self, result: Result<import::Imported, String>) {
        self.importing = false;
        match result {
            Ok(done) => {
                set_saved(&mut self.cv, &mut self.saved.cv, done.cv);
                if done.filled.roles {
                    set_saved(
                        &mut self.roles,
                        &mut self.saved.roles,
                        done.profile.target_roles.join(", "),
                    );
                }
                if done.filled.other_titles {
                    set_saved(
                        &mut self.other_titles,
                        &mut self.saved.other_titles,
                        done.profile.other_titles.join(", "),
                    );
                }
                if done.filled.locations {
                    set_saved(
                        &mut self.locations,
                        &mut self.saved.locations,
                        done.profile.locations.join(", "),
                    );
                }
                if done.filled.seniority {
                    set_saved(
                        &mut self.seniority,
                        &mut self.saved.seniority,
                        done.profile.seniority,
                    );
                }
                self.profile_note = None;
                // Saved, but the assistant could not read it: why nothing was filled in.
                self.import_note = done.note;
            }
            Err(e) => self.import_note = Some(e),
        }
    }
}

/// Shows a profile field as saved.
pub(crate) fn set_saved(edit: &mut TextEdit, saved: &mut String, text: String) {
    *edit = TextEdit::new(&text);
    *saved = text;
}

/// "Suggest employers": the assistant's list, kept to employers the app can follow.
pub fn suggest_employers(s: &mut State) {
    let (Some(client), Some(handle), Some(model)) = (s.client(), s.handle.clone(), s.model.clone())
    else {
        s.error = Some(not_ready(s));
        return;
    };
    if s.suggesting {
        return;
    }
    s.suggesting = true;
    let paths = s.paths.clone();
    std::thread::spawn(move || {
        let result = find::suggest(&client, &model, &paths);
        handle.update(move |s, _| {
            s.suggesting = false;
            match result {
                Ok(list) if list.is_empty() => s.profile_note = Some("The assistant found no new employers the app can follow. Try again after changing the roles or places you want.".into()),
                Ok(list) => s.suggestions = list,
                Err(e) => s.profile_note = Some(e),
            }
        });
    });
}

/// Follows a suggested employer: added to the companies and saved.
pub fn add_employer(s: &mut State, name: &str) {
    let mut companies = store::split_list(&s.companies.text);
    if !companies.iter().any(|c| c.eq_ignore_ascii_case(name)) {
        companies.push(name.to_owned());
    }
    let saved = s.paths.update_profile(|profile| {
        profile.companies = companies.clone();
        true
    });
    match saved {
        Ok(_) => {
            set_saved(
                &mut s.companies,
                &mut s.saved.companies,
                companies.join(", "),
            );
            s.check_companies();
            s.suggestions.retain(|(n, _)| n != name);
        }
        Err(e) => s.profile_note = Some(format!("Your changes could not be saved: {e}")),
    }
}

/// Adds or removes a saved results page, saved straight away.
pub fn toggle_site(s: &mut State, site: &str) {
    let mut sites = s.sites.clone();
    match sites.iter().position(|x| x == site) {
        Some(at) => drop(sites.remove(at)),
        None => sites.push(site.to_owned()),
    }
    let saved = s.paths.update_profile(|profile| {
        profile.sites = sites.clone();
        true
    });
    match saved {
        Ok(_) => s.sites = sites,
        Err(e) => s.profile_note = Some(format!("Your changes could not be saved: {e}")),
    }
}

/// Saves the typed link of a job site's results page, read with the job sites from then on.
pub fn add_site_page(s: &mut State) {
    let link = s.site_link.text.trim().to_owned();
    if !find::watchable(&link) {
        return;
    }
    if !s.sites.contains(&link) {
        toggle_site(s, &link);
    }
    s.site_link = TextEdit::default();
}

/// How long a copied password stays on the clipboard.
const COPIED_FOR: Duration = Duration::from_secs(60);

/// Shows a login's password in its row, read from the store only now; pressed again, hides it.
pub fn toggle_password(s: &mut State, id: &str) {
    let showing = s.login_shown.as_ref().is_some_and(|(shown, _)| shown == id);
    s.login_shown = None;
    s.login_wanted = None;
    if showing {
        return;
    }
    let (Some(logins), Some(handle)) = (s.logins.clone(), s.handle.clone()) else {
        return;
    };
    let id = id.to_owned();
    s.login_wanted = Some(id.clone());
    std::thread::spawn(move || {
        let password = logins.password(&id);
        handle.update(move |s, _| {
            if s.login_wanted.as_ref() != Some(&id) {
                return;
            }
            s.login_wanted = None;
            match password {
                Ok(password) => {
                    s.login_shown = Some((id, password));
                    s.login_note = None;
                }
                Err(e) => s.login_note = Some(e),
            }
        });
    });
}

/// Copies a login's password, kept out of clipboard histories and cleared after a minute.
pub fn copy_password(s: &mut State, id: &str, tx: &mut Tx) {
    if let Some((_, password)) = s.login_shown.as_ref().filter(|(shown, _)| shown == id) {
        tx.copy_secret(password.clone(), COPIED_FOR);
        s.login_copied = Some(id.to_owned());
        return;
    }
    let (Some(logins), Some(handle)) = (s.logins.clone(), s.handle.clone()) else {
        return;
    };
    let id = id.to_owned();
    std::thread::spawn(move || {
        let password = logins.password(&id);
        handle.update(move |s, tx: &mut Tx| match password {
            Ok(password) => {
                tx.copy_secret(password, COPIED_FOR);
                s.login_copied = Some(id);
                s.login_note = None;
            }
            Err(e) => s.login_note = Some(e),
        });
    });
}

/// Opens the page to sign in on with a login, for the person to sign in themselves.
pub fn open_login(s: &mut State, id: &str) {
    let (Some(logins), Some(handle)) = (s.logins.clone(), s.handle.clone()) else {
        return;
    };
    let id = id.to_owned();
    std::thread::spawn(move || {
        let address = logins.address(&id);
        handle.update(move |s, tx: &mut Tx| match address.map(|a| job_url(&a)) {
            Ok(Some(url)) => {
                let _ = tx.open_url(&url);
                s.login_note = None;
            }
            Ok(None) => s.login_note = Some("This login has no page to open.".into()),
            Err(e) => s.login_note = Some(e),
        });
    });
}

/// Lists the logins again, off the UI thread: after an application step, which may have made one.
pub fn refresh_logins(s: &State) {
    let (Some(logins), Some(handle)) = (s.logins.clone(), s.handle.clone()) else {
        return;
    };
    std::thread::spawn(move || {
        if let Ok(list) = logins.list() {
            handle.update(move |s, _| s.login_list = list);
        }
    });
}

/// Saves the login typed on the Profile screen, then lists the logins again.
pub fn add_login(s: &mut State) {
    let (Some(logins), Some(handle)) = (s.logins.clone(), s.handle.clone()) else {
        return;
    };
    if s.login_adding {
        return;
    }
    s.login_adding = true;
    let site = s.login_site.text.clone();
    let user = s.login_user.text.clone();
    let password = s.login_password.text.clone();
    std::thread::spawn(move || {
        let added = logins.add(&site, &user, &password);
        let listed = logins.list();
        handle.update(move |s, _| {
            s.login_adding = false;
            if added.is_ok() {
                s.login_site = TextEdit::default();
                s.login_user = TextEdit::default();
                s.login_password = TextEdit::default();
            }
            s.login_note = added.err().or(listed.as_ref().err().cloned());
            if let Ok(list) = listed {
                s.login_list = list;
            }
        });
    });
}

/// Deletes a login from the store, then lists the logins again.
pub fn remove_login(s: &mut State, id: &str) {
    let (Some(logins), Some(handle)) = (s.logins.clone(), s.handle.clone()) else {
        return;
    };
    let id = id.to_owned();
    std::thread::spawn(move || {
        let removed = logins.remove(&id);
        let listed = logins.list();
        handle.update(move |s, _| {
            if s.login_shown
                .as_ref()
                .is_some_and(|(shown, _)| *shown == id)
            {
                s.login_shown = None;
            }
            if s.login_copied.as_ref() == Some(&id) {
                s.login_copied = None;
            }
            s.login_note = removed.err().or(listed.as_ref().err().cloned());
            if let Ok(list) = listed {
                s.login_list = list;
            }
        });
    });
}

/// Pins a job to the top of the list, or unpins it.
pub fn toggle_pin(s: &mut State, job_id: &str) {
    let result = s.paths.update_job(job_id, |job| job.pinned = !job.pinned);
    match result {
        Ok(_) => s.reload_jobs(),
        Err(e) => s.error = Some(e),
    }
}

/// The person says where an application stands. Kept in the job's history.
pub fn set_status(s: &mut State, job_id: &str, status: Status) {
    s.apps_menu = None;
    apply::withdraw(s, job_id);
    let words = Status::HAND
        .iter()
        .find(|(st, _)| *st == status)
        .map_or(status.words(), |(_, w)| w);
    let result = s.paths.update_job(job_id, |job| {
        job.status = status;
        job.history.push(HistoryEntry {
            date: store::today(),
            status: status.as_str().into(),
            note: format!("Marked as {words}"),
        });
    });
    match result {
        Ok(_) => {
            let held = s.per_job_mut(job_id);
            held.applying_manually = false;
            held.pending_form = None;
            if status == Status::Applied {
                held.apply_failed = None;
            }
            s.reload_jobs();
        }
        Err(e) => s.error = Some(e),
    }
}

/// Real runs of finding and importing. The job-site one is gentle: one search and at most two
/// postings on the site named in `JSA_SITE` (`web`, `indeed`, `linkedin`, or the https link of any site's
/// results page), through the app's own function. Run by hand:
/// `JSA_DATA_DIR=<scratch> JSA_MODEL=<cheap model> JSA_VARIANT=low JSA_SHARED_LOGIN=1
/// JSA_SITE=indeed cargo test -p job-search-assistant real_sites -- --ignored --nocapture`
#[cfg(test)]
mod real_find {
    use super::*;

    fn setup() -> (Server, Client, ModelRef, Paths) {
        assert!(
            std::env::var_os("JSA_DATA_DIR").is_some(),
            "set JSA_DATA_DIR to a scratch folder"
        );
        let paths = Paths::new();
        paths.ensure().unwrap();
        let server = opencode::start(&paths).unwrap();
        let client = server.client.clone();
        let model = client.model().unwrap();
        (server, client, model, paths)
    }

    #[test]
    #[ignore = "searches a real job site in the developer's browser and spends model tokens"]
    fn real_sites() {
        let site = std::env::var("JSA_SITE")
            .expect("JSA_SITE=web, indeed, linkedin or a results page link");
        let (_server, client, model, paths) = setup();
        let profile = paths.load_profile();
        let mut known = find::Known::load(&paths);
        // JSA_MISSION: a mission of your own words, starting from JSA_SITE.
        let missions = match std::env::var("JSA_MISSION") {
            Ok(brief) => vec![find::Mission {
                brief,
                sites: vec![site.clone()],
            }],
            Err(_) if site == "web" => {
                find::usual_missions(&profile, &profile.all_titles(), &profile.locations)
            }
            Err(_) => find::site_missions(std::slice::from_ref(&site)),
        };
        let (jobs, notes, _) = find::from_sites(
            &client,
            &model,
            &paths,
            &profile,
            &missions,
            &mut known,
            &std::env::var("JSA_EXTRA")
                .unwrap_or_else(|_| "Run one search only and open at most two postings.".into()),
            None,
            &|p| println!("{p}"),
        );
        println!("notes: {notes:?}");
        for job in &jobs {
            println!(
                "found {} | {} | {} | {} | {} chars",
                job.id,
                job.source,
                job.title,
                job.url,
                job.description.len()
            );
        }
        assert!(
            !jobs.is_empty() || !notes.is_empty(),
            "nothing found and nothing said"
        );
        assert!(
            jobs.iter()
                .all(|j| j.status == Status::Found && paths.load_job(&j.id).is_ok())
        );
    }

    #[test]
    #[ignore = "starts the engine and spends model tokens"]
    fn real_import() {
        let (_server, client, model, paths) = setup();
        for name in ["cv.pdf", "cv.docx"] {
            let raw = import::extract(Path::new(&format!(
                "{}/../tests/fixtures/{name}",
                env!("CARGO_MANIFEST_DIR")
            )))
            .unwrap();
            let done = import::import_cv(Some(&client), Some(&model), &paths, &raw).unwrap();
            let md = std::fs::read_to_string(paths.data.join("cv.md")).unwrap();
            println!("{name}: profile {:?}\n{md}", done.profile);
            let squash = |t: &str| {
                format!(
                    " {} ",
                    t.split(|c: char| !c.is_alphanumeric())
                        .filter(|w| !w.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ")
                )
            };
            let all = squash(
                &md.lines()
                    .map(|l| l.split_once("] ").map_or("", |(_, t)| t))
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            for line in include_str!("../../tests/fixtures/cv.md")
                .lines()
                .filter_map(|l| l.split_once("] ").map(|(_, t)| t))
                .filter(|t| !t.trim().is_empty() && *t != "SUMMARY")
            {
                assert!(
                    all.contains(&squash(line)),
                    "{name}: cv.md is missing {line:?}"
                );
            }
        }
    }

    #[test]
    #[ignore = "reads a live posting"]
    fn real_pasted() {
        let (_server, client, model, paths) = setup();
        let url = std::env::var("JSA_POSTING")
            .unwrap_or_else(|_| "https://job-boards.greenhouse.io/discord/jobs/8945798002".into());
        let id = paths.new_job_id("", "");
        let job = Job {
            id: id.clone(),
            url,
            source: "pasted".into(),
            added: store::today(),
            ..Job::default()
        };
        paths.save_job(&job).unwrap();
        find::read_pasted(&client, &model, &paths, &id).unwrap();
        let job = paths.load_job(&id).unwrap();
        println!(
            "{} | {} | {} | apply {} | {} chars",
            job.company,
            job.title,
            job.location,
            job.apply_url,
            job.description.len()
        );
        assert!(!job.company.is_empty() && !job.title.is_empty() && job.description.len() > 200);
        // A job from LinkedIn is applied for at the employer.
        if find::needs_source(&job.url) {
            let job = Job {
                apply_url: String::new(),
                ..job
            };
            let address = find::application_address(&client, &model, &paths, &job).unwrap();
            println!("apply at {address}");
            assert!(find::never_opened(&address).is_none());
        }
    }
}

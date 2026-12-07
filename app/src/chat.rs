//! The Assistant chat: the person writes in plain words, `ja-chat` answers and picks one action
//! (search, check links, prepare, update the profile, or nothing), and the app runs it. The
//! conversation is a plain file, `chat.json`, in the data folder.

use rune::{AppHandle, TextEdit};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::find::{self, SearchQuery};
use crate::opencode::Client;
use crate::paths::Paths;
use crate::state::{self, State};
use crate::store::{self, read_json, write_json};
use crate::prepare;

/// One message in the chat.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct ChatMessage {
    /// `user` or `assistant`.
    pub role: String,
    pub text: String,
    /// Jobs the message points at, shown as rows under it.
    pub job_ids: Vec<String>,
    /// Lines about what could not be done.
    pub notes: Vec<String>,
}

impl ChatMessage {
    pub fn user(text: impl Into<String>) -> Self {
        ChatMessage { role: "user".into(), text: text.into(), ..Self::default() }
    }
    pub fn assistant(text: impl Into<String>) -> Self {
        ChatMessage { role: "assistant".into(), text: text.into(), ..Self::default() }
    }
}

/// `chat.json`: the conversation and the assistant's session behind it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct ChatFile {
    pub session_id: Option<String>,
    pub messages: Vec<ChatMessage>,
}

fn chat_path(paths: &Paths) -> std::path::PathBuf {
    paths.data.join("chat.json")
}

pub fn load(paths: &Paths) -> ChatFile {
    read_json(&chat_path(paths)).unwrap_or_default()
}

pub fn save(paths: &Paths, chat: &ChatFile) -> Result<(), String> {
    write_json(&chat_path(paths), chat)
}

/// The chat's session, so starting the app does not sweep it away.
pub fn session(paths: &Paths) -> Option<String> {
    load(paths).session_id
}

/// `settings.json`: the model the person picked in the composer.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Settings {
    model: Option<String>,
}

/// The model to use and the ones there are: the person's pick when it is still offered, else
/// `default`. `JSA_MODEL` (test runs) always wins.
pub fn chosen_model(client: &Client, default: Option<String>) -> (Option<String>, Vec<(String, String)>) {
    let Some(default) = default else { return (None, Vec::new()) };
    let models = newest_models(client.models().unwrap_or_default());
    let picked: Option<String> = read_json::<Settings>(&Paths::new().data.join("settings.json")).ok().and_then(|s| s.model);
    let model = match picked {
        Some(m) if std::env::var_os("JSA_MODEL").is_none() && models.iter().any(|(id, _)| *id == m) => m,
        _ => default,
    };
    (Some(model), models)
}

/// Only the newest version of each model: "gpt-6.2-sol" hides "gpt-6.1-sol" and "gpt-6-sol",
/// while "gpt-6.2-sol-fast" is a model of its own. Ids that do not read as name-version-family
/// are kept as they are. Order is kept.
pub fn newest_models(models: Vec<(String, String)>) -> Vec<(String, String)> {
    fn split(id: &str) -> Option<(Vec<u32>, &str, &str)> {
        let (maker, rest) = id.split_once('-')?;
        let (version, family) = rest.split_once('-')?;
        let parts: Option<Vec<u32>> = version.split('.').map(|p| p.parse().ok()).collect();
        Some((parts?, maker, family))
    }
    let newer = |a: &[u32], b: &[u32]| a > b;
    models
        .iter()
        .filter(|(id, _)| match split(id) {
            None => true,
            Some((v, maker, family)) => !models.iter().any(|(other, _)| split(other).is_some_and(|(w, m, f)| m == maker && f == family && newer(&w, &v))),
        })
        .cloned()
        .collect()
}

/// The person picked a model: used for everything the assistant does from now on, and kept.
pub fn set_model(s: &mut State, id: &str) {
    s.model_menu = false;
    s.model = Some(id.to_owned());
    if let Err(e) = write_json(&s.paths.data.join("settings.json"), &json!({ "model": id })) {
        eprintln!("Could not save the model: {e}");
    }
}

/// A model's name for the person.
pub fn model_name(s: &State) -> String {
    let Some(id) = &s.model else { return "No model".into() };
    s.models.iter().find(|(m, _)| m == id).map_or_else(|| id.clone(), |(_, name)| name.clone())
}

/// What `ja-chat` asked the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Search(SearchQuery),
    CheckUrls(Vec<String>),
    Prepare { job_id: String, direction: Option<String> },
    UpdateProfile { roles: Vec<String>, locations: Vec<String>, companies: Vec<String>, avoid: Vec<String>, seniority: Option<String> },
    None,
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(str::trim).filter(|x| !x.is_empty()).map(str::to_owned).collect()).unwrap_or_default()
}

fn text_of(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|x| !x.is_empty()).map(str::to_owned)
}

impl Action {
    fn from_value(a: &Value) -> Action {
        match a["kind"].as_str().unwrap_or_default() {
            "search" => Action::Search(SearchQuery {
                limit: a["limit"].as_u64().map_or(10, |n| n.clamp(1, 20) as usize),
                roles: strings(&a["roles"]),
                keywords: strings(&a["keywords"]),
                locations: strings(&a["locations"]),
                companies: strings(&a["companies"]),
                seniority: text_of(&a["seniority"]).unwrap_or_default(),
                avoid: strings(&a["avoid"]),
                use_sites: a["use_sites"].as_bool().unwrap_or(true),
            }),
            "check_urls" => Action::CheckUrls(strings(&a["urls"]).into_iter().filter(|u| u.starts_with("http://") || u.starts_with("https://")).collect()),
            "prepare" => match text_of(&a["job_id"]) {
                Some(job_id) => Action::Prepare { job_id, direction: text_of(&a["direction"]) },
                None => Action::None,
            },
            "update_profile" => Action::UpdateProfile {
                roles: strings(&a["add_roles"]),
                locations: strings(&a["add_locations"]),
                companies: strings(&a["add_companies"]),
                avoid: strings(&a["add_avoid"]),
                seniority: text_of(&a["seniority"]),
            },
            _ => Action::None,
        }
    }
}

/// Reads what `ja-chat` wrote. A file that is missing or does not parse leaves the assistant's
/// own words as the reply and no action.
pub fn parse_action(file: Option<&str>, fallback: &str) -> (String, Action) {
    let fallback = || {
        let words = fallback.trim();
        let words = if words.is_empty() { "Sorry, I lost my train of thought. Could you say that again?" } else { words };
        (words.to_owned(), Action::None)
    };
    let Some(v) = file.and_then(|f| serde_json::from_str::<Value>(f).ok()) else { return fallback() };
    let reply = text_of(&v["reply"]);
    let action = Action::from_value(&v["action"]);
    match reply {
        Some(r) => (r, action),
        None if action != Action::None => (String::new(), action),
        None => fallback(),
    }
}

/// The saved jobs, small, for `ja-chat` to read.
fn write_context(paths: &Paths) -> Result<(), String> {
    let jobs: Vec<Value> = paths
        .load_jobs()
        .into_iter()
        .map(|(job, score)| {
            let ok = score.as_ref().filter(|s| s.error.is_none() && s.score > 0.0);
            json!({
                "id": job.id,
                "title": job.title,
                "company": job.company,
                "location": job.location,
                "status": job.status,
                "score": ok.map(|s| s.score),
                "band": ok.map(|s| s.band()),
                "summary": ok.map(|s| s.summary.clone()),
            })
        })
        .collect();
    write_json(&paths.data.join("chat-context.json"), &json!({ "jobs": jobs }))
}

impl State {
    fn chat_file(&self) -> ChatFile {
        ChatFile { session_id: self.chat_session.clone(), messages: self.chat_messages.clone() }
    }

    fn save_chat(&mut self) {
        if let Err(e) = save(&self.paths, &self.chat_file()) {
            eprintln!("Could not save the chat: {e}");
        }
    }

    fn chat_say(&mut self, message: ChatMessage) {
        self.chat_messages.push(message);
        self.save_chat();
    }

    /// A job's folder was renamed: the chat points at its new name.
    pub(crate) fn chat_renamed(&mut self, old: &str, new: &str) {
        let mut changed = false;
        for id in self.chat_messages.iter_mut().flat_map(|m| m.job_ids.iter_mut()).filter(|id| *id == old) {
            *id = new.to_owned();
            changed = true;
        }
        if changed {
            self.save_chat();
        }
    }
}

/// The person sent a message.
pub fn send(s: &mut State, text: String) {
    let text = text.trim().to_owned();
    if text.is_empty() || s.chat_busy {
        return;
    }
    s.chat_input = TextEdit::default();
    s.chat_say(ChatMessage::user(&text));
    let (Some(client), Some(handle), Some(model)) = (s.client(), s.handle.clone(), s.model.clone()) else {
        s.chat_say(ChatMessage::assistant("The assistant is not ready yet. Sign in with ChatGPT first, then ask again."));
        return;
    };
    if let Err(e) = write_context(&s.paths) {
        eprintln!("Could not write chat-context.json: {e}");
    }
    s.chat_busy = true;
    s.chat_progress = "Thinking…".into();
    let (paths, session) = (s.paths.clone(), s.chat_session.clone());
    std::thread::spawn(move || {
        let result = converse(&client, &model, &paths, session, &text);
        match result {
            Err(e) => handle.update(move |s, _| {
                s.chat_say(ChatMessage { notes: vec![e], ..ChatMessage::assistant("I could not finish that. Please try again.") });
                finish(s);
            }),
            Ok((session, reply, action)) => {
                handle.update(move |s, _| {
                    s.chat_session = Some(session);
                    if !reply.is_empty() {
                        s.chat_say(ChatMessage::assistant(reply));
                    } else {
                        s.save_chat();
                    }
                });
                act(&handle, &client, &model, &paths, action);
            }
        }
    });
}

fn finish(s: &mut State) {
    s.chat_busy = false;
    s.chat_progress.clear();
}

/// One turn with `ja-chat`: the session it ran in, the reply, and the action.
fn converse(client: &Client, model: &str, paths: &Paths, session: Option<String>, text: &str) -> Result<(String, String, Action), String> {
    let out = paths.data.join("chat-action.json");
    let _ = std::fs::remove_file(&out);
    let mut session = match session {
        // The model may have changed since the chat began.
        Some(id) => {
            let _ = client.set_session_model(&id, model);
            id
        }
        None => client.create_session("Assistant chat", model, json!({ "kind": "chat" }))?,
    };
    // A session gone from the engine (deleted by hand) is started again once.
    if client.prompt(&session, text, "ja-chat").is_err() {
        session = client.create_session("Assistant chat", model, json!({ "kind": "chat" }))?;
        client.prompt(&session, text, "ja-chat")?;
    }
    client.wait(&session)?;
    let file = std::fs::read_to_string(&out).ok();
    let said = if file.is_none() { last_reply(client, &session) } else { String::new() };
    let (reply, action) = parse_action(file.as_deref(), &said);
    Ok((session, reply, action))
}

/// The assistant's last words in a session, for when it wrote no file.
fn last_reply(client: &Client, session: &str) -> String {
    let Ok(v) = client.get(&format!("/api/session/{session}/message?order=desc&limit=10")) else { return String::new() };
    let items = v.as_array().or_else(|| v["items"].as_array()).cloned().unwrap_or_default();
    for m in &items {
        if m["type"] == "user" || m["role"] == "user" {
            break;
        }
        let parts = m["parts"].as_array().or_else(|| m["content"].as_array()).cloned().unwrap_or_default();
        let words: Vec<&str> = parts.iter().filter(|p| p["type"] == "text").filter_map(|p| p["text"].as_str()).collect();
        if !words.is_empty() {
            return words.join("\n");
        }
        if let Some(t) = m["text"].as_str().filter(|t| !t.trim().is_empty()) {
            return t.to_owned();
        }
    }
    String::new()
}

/// Runs the action on the app's side and says how it went.
fn act(handle: &AppHandle<State>, client: &Client, model: &str, paths: &Paths, action: Action) {
    match action {
        Action::Search(q) => {
            let q = with_profile(q, &paths.load_profile());
            if q.companies.is_empty() && !(q.use_sites && !paths.load_profile().sites.is_empty()) {
                handle.update(|s, _| {
                    s.chat_say(ChatMessage::assistant("Name a few companies, or tick LinkedIn or Indeed on your Profile, so I know where to look."));
                    finish(s);
                });
                return;
            }
            let outcome = find::run_query(handle, client, model, paths, &q);
            handle.update(move |s, _| {
                let text = match (outcome.job_ids.len(), outcome.found) {
                    (0, 0) => "I found no new jobs that fit, and none of your saved jobs match.".to_owned(),
                    (0, _) => "I found some jobs, but none could be checked against your CV. Try again in a moment.".to_owned(),
                    (1, _) => "Here is the best fit I found.".to_owned(),
                    (n, _) => format!("Here are the best {n} I found, best fit first."),
                };
                s.chat_say(ChatMessage { job_ids: outcome.job_ids, notes: outcome.notes, ..ChatMessage::assistant(text) });
                s.reload_found();
                finish(s);
            });
        }
        Action::CheckUrls(urls) => handle.update(move |s, _| {
            check_urls(s, &urls);
            finish(s);
        }),
        Action::Prepare { job_id, direction } => handle.update(move |s, _| {
            run_prepare(s, &job_id, direction);
            finish(s);
        }),
        Action::UpdateProfile { roles, locations, companies, avoid, seniority } => handle.update(move |s, _| {
            if let Err(e) = update_profile(s, &roles, &locations, &companies, &avoid, seniority.as_deref()) {
                s.chat_say(ChatMessage { notes: vec![e], ..ChatMessage::assistant("Your profile could not be saved.") });
            }
            finish(s);
        }),
        Action::None => handle.update(|s, _| finish(s)),
    }
}

/// Fills what the search left open from the profile: the level and things to avoid.
fn with_profile(mut q: SearchQuery, profile: &store::Profile) -> SearchQuery {
    if q.roles.is_empty() && q.keywords.is_empty() {
        q.roles = profile.target_roles.clone();
    }
    if q.companies.is_empty() {
        q.companies = profile.companies.clone();
    }
    if q.seniority.is_empty() {
        q.seniority = profile.seniority.clone();
    }
    for a in &profile.avoid {
        if !q.avoid.iter().any(|x| x.eq_ignore_ascii_case(a)) {
            q.avoid.push(a.clone());
        }
    }
    q
}

/// Adds each link like a pasted one and points the chat at the jobs.
fn check_urls(s: &mut State, urls: &[String]) {
    let mut ids = Vec::new();
    let mut notes = Vec::new();
    for url in urls {
        s.url = TextEdit::new(url);
        s.error = None;
        state::add_job(s);
        match s.error.take() {
            Some(e) => notes.push(format!("{url}: {e}")),
            None => ids.extend(s.selected.clone()),
        }
    }
    s.url = TextEdit::default();
    let text = match ids.len() {
        0 => "None of those links could be added.",
        1 => "Added. It shows here once it is checked.",
        _ => "Added. They show here once they are checked.",
    };
    s.chat_say(ChatMessage { job_ids: ids, notes, ..ChatMessage::assistant(text) });
}

fn run_prepare(s: &mut State, job_id: &str, direction: Option<String>) {
    if !s.paths.load_jobs().iter().any(|(job, _)| job.id == job_id) {
        s.chat_say(ChatMessage::assistant("I could not find that job in your list. Open it from Jobs and press Prepare there."));
        return;
    }
    s.error = None;
    prepare::start(s, job_id, direction);
    let notes: Vec<String> = s.error.take().into_iter().collect();
    s.chat_say(ChatMessage { job_ids: vec![job_id.to_owned()], notes, ..ChatMessage::assistant("Open the job to follow along.") });
}

fn merge(list: &mut Vec<String>, add: &[String]) {
    for a in add {
        if !list.iter().any(|x| x.eq_ignore_ascii_case(a)) {
            list.push(a.clone());
        }
    }
}

/// Adds to the saved profile and shows the new values on the Profile screen.
pub fn update_profile(s: &mut State, roles: &[String], locations: &[String], companies: &[String], avoid: &[String], seniority: Option<&str>) -> Result<(), String> {
    let mut profile = s.paths.load_profile();
    merge(&mut profile.target_roles, roles);
    merge(&mut profile.locations, locations);
    merge(&mut profile.companies, companies);
    merge(&mut profile.avoid, avoid);
    if let Some(level) = seniority.map(str::trim).filter(|l| !l.is_empty()) {
        profile.seniority = level.to_owned();
    }
    s.paths.save_profile(&profile)?;
    s.roles = TextEdit::new(profile.target_roles.join(", "));
    s.locations = TextEdit::new(profile.locations.join(", "));
    s.seniority = TextEdit::new(&profile.seniority);
    s.companies = TextEdit::new(profile.companies.join(", "));
    s.avoid = TextEdit::new(profile.avoid.join(", "));
    let texts = s.profile_texts();
    s.saved[1..].clone_from_slice(&texts[1..]);
    Ok(())
}

/// "New chat": forgets the conversation and deletes its session.
pub fn clear(s: &mut State) {
    if s.chat_busy {
        return;
    }
    if let (Some(session), Some(client)) = (s.chat_session.take(), s.client()) {
        std::thread::spawn(move || {
            let _ = client.delete_session(&session);
        });
    }
    s.chat_session = None;
    s.chat_messages.clear();
    s.chat_input = TextEdit::default();
    let _ = std::fs::remove_file(chat_path(&s.paths));
    let _ = std::fs::remove_file(s.paths.data.join("chat-action.json"));
}

/// Where the Jobs bar sends what was typed.
#[derive(Debug, PartialEq)]
pub enum BarRoute {
    Link,
    Chat(String),
    Nothing,
}

pub fn bar_route(text: &str) -> BarRoute {
    let t = text.trim();
    if t.is_empty() {
        BarRoute::Nothing
    } else if t.starts_with("http://") || t.starts_with("https://") {
        BarRoute::Link
    } else {
        BarRoute::Chat(t.to_owned())
    }
}

/// The Jobs bar: a link is checked as before; anything else goes to the Assistant.
pub fn submit_bar(s: &mut State) {
    match bar_route(&s.url.text) {
        BarRoute::Link => state::add_job(s),
        BarRoute::Chat(text) => {
            s.url = TextEdit::default();
            s.screen = state::Screen::Assistant;
            send(s, text);
        }
        BarRoute::Nothing => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_paths() -> Paths {
        let root = std::env::temp_dir().join(format!("jsa-chat-{}", uuid::Uuid::new_v4().simple()));
        let paths = Paths { data: root.join("data"), oc_config: root.join("oc/config"), oc_home: root.join("oc/home"), logs: root.join("logs") };
        paths.ensure().unwrap();
        paths
    }

    #[test]
    fn parses_search() {
        let file = r#"{"reply":"Looking now.","action":{"kind":"search","limit":50,"keywords":["SQL"],"roles":["Data Analyst"],"locations":["London"],"companies":["Monzo","Wise"],"seniority":"junior","avoid":["sales"],"use_sites":false}}"#;
        let (reply, action) = parse_action(Some(file), "");
        assert_eq!(reply, "Looking now.");
        assert_eq!(
            action,
            Action::Search(SearchQuery {
                limit: 20,
                roles: vec!["Data Analyst".into()],
                keywords: vec!["SQL".into()],
                locations: vec!["London".into()],
                companies: vec!["Monzo".into(), "Wise".into()],
                seniority: "junior".into(),
                avoid: vec!["sales".into()],
                use_sites: false,
            })
        );
        let (_, action) = parse_action(Some(r#"{"reply":"x","action":{"kind":"search","limit":0}}"#), "");
        let Action::Search(q) = action else { panic!() };
        assert_eq!((q.limit, q.use_sites), (1, true));
        let (_, action) = parse_action(Some(r#"{"reply":"x","action":{"kind":"search"}}"#), "");
        let Action::Search(q) = action else { panic!() };
        assert_eq!(q.limit, 10);
    }

    #[test]
    fn parses_other_actions() {
        let (_, a) = parse_action(Some(r#"{"reply":"ok","action":{"kind":"check_urls","urls":["https://a.example/1","not a link"," http://b.example/2 "]}}"#), "");
        assert_eq!(a, Action::CheckUrls(vec!["https://a.example/1".into(), "http://b.example/2".into()]));
        let (_, a) = parse_action(Some(r#"{"reply":"ok","action":{"kind":"prepare","job_id":"Monzo-Analyst-a1b2","direction":null}}"#), "");
        assert_eq!(a, Action::Prepare { job_id: "Monzo-Analyst-a1b2".into(), direction: None });
        let (_, a) = parse_action(Some(r#"{"reply":"ok","action":{"kind":"prepare","job_id":"X","direction":"Lead with teaching"}}"#), "");
        assert_eq!(a, Action::Prepare { job_id: "X".into(), direction: Some("Lead with teaching".into()) });
        let (_, a) = parse_action(Some(r#"{"reply":"ok","action":{"kind":"update_profile","add_roles":[],"add_locations":["Manchester"],"add_companies":["Monzo"],"add_avoid":[],"seniority":null}}"#), "");
        assert_eq!(a, Action::UpdateProfile { roles: vec![], locations: vec!["Manchester".into()], companies: vec!["Monzo".into()], avoid: vec![], seniority: None });
        let (reply, a) = parse_action(Some(r#"{"reply":"Your best fit is Moniepoint.","action":{"kind":"none"}}"#), "");
        assert_eq!((reply.as_str(), a), ("Your best fit is Moniepoint.", Action::None));
    }

    #[test]
    fn falls_back_on_bad_files() {
        assert_eq!(parse_action(None, "Hello there"), ("Hello there".into(), Action::None));
        assert_eq!(parse_action(Some("{not json"), "Said this"), ("Said this".into(), Action::None));
        assert_eq!(parse_action(Some(r#"{"action":{"kind":"none"}}"#), "Words"), ("Words".into(), Action::None));
        let (reply, a) = parse_action(Some(r#"{"reply":"ok","action":{"kind":"prepare"}}"#), "");
        assert_eq!((reply.as_str(), a), ("ok", Action::None));
        let (reply, _) = parse_action(None, "  ");
        assert!(!reply.is_empty());
    }

    #[test]
    fn chat_file_round_trip() {
        let paths = temp_paths();
        assert_eq!(load(&paths), ChatFile::default());
        let chat = ChatFile {
            session_id: Some("ses_1".into()),
            messages: vec![ChatMessage::user("Find jobs"), ChatMessage { job_ids: vec!["A-1".into()], notes: vec!["n".into()], ..ChatMessage::assistant("Here") }],
        };
        save(&paths, &chat).unwrap();
        assert_eq!(load(&paths), chat);
        assert_eq!(session(&paths).as_deref(), Some("ses_1"));

        let mut s = State::new_at(None, paths.clone());
        s.chat_session = chat.session_id.clone();
        s.chat_messages = chat.messages.clone();
        std::fs::write(paths.data.join("chat-action.json"), "{}").unwrap();
        clear(&mut s);
        assert!(s.chat_messages.is_empty() && s.chat_session.is_none());
        assert!(!paths.data.join("chat.json").exists() && !paths.data.join("chat-action.json").exists());
        assert_eq!(load(&paths), ChatFile::default());
    }

    #[test]
    fn jobs_bar_routes() {
        assert_eq!(bar_route("https://jobs.example/1"), BarRoute::Link);
        assert_eq!(bar_route("  http://jobs.example/1 "), BarRoute::Link);
        assert_eq!(bar_route("Find 10 remote data analyst jobs in London"), BarRoute::Chat("Find 10 remote data analyst jobs in London".into()));
        assert_eq!(bar_route("   "), BarRoute::Nothing);

        let paths = temp_paths();
        let mut s = State::new_at(None, paths.clone());
        s.chat_messages.clear();
        s.url = TextEdit::new("Find remote roles in London");
        submit_bar(&mut s);
        assert_eq!(s.screen, state::Screen::Assistant);
        assert!(s.url.text.is_empty());
        assert_eq!(s.chat_messages[0], ChatMessage::user("Find remote roles in London"));
        // No engine in tests: the assistant says so instead of hanging.
        assert_eq!(s.chat_messages[1].role, "assistant");
        assert!(!s.chat_busy);
        assert_eq!(load(&paths).messages.len(), 2);

        s.screen = state::Screen::Jobs;
        s.url = TextEdit::new("https://job-boards.greenhouse.io/example/jobs/1");
        submit_bar(&mut s);
        assert_eq!(s.screen, state::Screen::Jobs);
        assert_eq!(s.chat_messages.len(), 2);
        assert_eq!(paths.load_jobs().len(), 1);
    }

    #[test]
    fn only_the_newest_of_each_model() {
        let list = |ids: &[&str]| ids.iter().map(|id| (id.to_string(), id.to_string())).collect::<Vec<_>>();
        let kept = newest_models(list(&["gpt-6.2-sol", "gpt-6.2-sol-fast", "gpt-6.1-terra", "gpt-6.1-sol", "gpt-6-luna", "gpt-6-sol", "gpt-5.6-luna", "gpt-5.6-luna-fast", "o4-mini"]));
        let ids: Vec<&str> = kept.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, vec!["gpt-6.2-sol", "gpt-6.2-sol-fast", "gpt-6.1-terra", "gpt-6-luna", "gpt-5.6-luna-fast", "o4-mini"]);
        assert_eq!(newest_models(list(&["gpt-6.10-sol", "gpt-6.9-sol"])), list(&["gpt-6.10-sol"]));
    }

    #[test]
    fn picking_a_model_sticks() {
        let paths = temp_paths();
        let mut s = State::new_at(None, paths.clone());
        s.models = vec![("gpt-a".into(), "GPT A".into()), ("gpt-b".into(), "GPT B".into())];
        s.model = Some("gpt-a".into());
        s.model_menu = true;
        assert_eq!(model_name(&s), "GPT A");
        set_model(&mut s, "gpt-b");
        assert_eq!((s.model.as_deref(), s.model_menu, model_name(&s).as_str()), (Some("gpt-b"), false, "GPT B"));
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(paths.data.join("settings.json")).unwrap()).unwrap();
        assert_eq!(saved["model"], "gpt-b");
    }

    #[test]
    fn profile_updates_merge() {
        let paths = temp_paths();
        let mut s = State::new_at(None, paths.clone());
        let mut p = store::Profile { target_roles: vec!["Data Analyst".into()], companies: vec!["Monzo".into()], ..store::Profile::default() };
        p.avoid = vec!["sales".into()];
        paths.save_profile(&p).unwrap();
        update_profile(&mut s, &["data analyst".into(), "BI Analyst".into()], &["Manchester".into()], &["monzo".into(), "Wise".into()], &["Sales".into(), "contract".into()], Some("junior")).unwrap();
        let p = paths.load_profile();
        assert_eq!(p.target_roles, vec!["Data Analyst", "BI Analyst"]);
        assert_eq!(p.locations, vec!["Manchester"]);
        assert_eq!(p.companies, vec!["Monzo", "Wise"]);
        assert_eq!(p.avoid, vec!["sales", "contract"]);
        assert_eq!(p.seniority, "junior");
        assert_eq!(s.companies.text, "Monzo, Wise");
        assert!(!s.profile_changed());
    }
}

/// The real thing: `ja-chat` reads a plain request, then the search runs against live boards and
/// scores what it found. Run by hand:
/// `JSA_DATA_DIR=<scratch> JSA_MODEL=<cheap model> JSA_VARIANT=low JSA_SHARED_LOGIN=1
/// cargo test -p job-search-assistant real_chat -- --ignored --nocapture`
#[cfg(test)]
mod real_chat {
    use super::*;

    #[test]
    #[ignore = "starts the engine, reads live job boards and spends model tokens"]
    fn real_chat_search() {
        assert!(std::env::var_os("JSA_DATA_DIR").is_some(), "set JSA_DATA_DIR to a scratch folder");
        let paths = Paths::new();
        paths.ensure().unwrap();
        let cv: Vec<&str> = include_str!("../../tests/fixtures/cv.md").lines().map(|l| l.split_once("] ").map_or("", |(_, t)| t)).collect();
        paths.save_cv(&cv.join("\n")).unwrap();
        std::fs::copy("../tests/fixtures/profile.json", paths.data.join("profile.json")).unwrap();
        write_context(&paths).unwrap();

        let server = crate::opencode::start(&paths).unwrap();
        let client = server.client.clone();
        let model = client.model().unwrap();
        let ask = std::env::var("JSA_ASK").unwrap_or_else(|_| "Find the best 3 data analyst jobs at Stripe or Monzo".into());
        let (session, reply, action) = converse(&client, &model, &paths, None, &ask).unwrap();
        println!("session {session}\nreply: {reply}\naction: {action:?}");
        println!("last words: {}", last_reply(&client, &session));
        let Action::Search(q) = action else { panic!("expected a search") };
        assert!(q.companies.iter().any(|c| c.eq_ignore_ascii_case("stripe")) && q.companies.iter().any(|c| c.eq_ignore_ascii_case("monzo")));
        let q = SearchQuery { use_sites: false, ..with_profile(q, &paths.load_profile()) };
        println!("query: {q:?}");

        // A handle whose app never runs: its updates queue and are dropped.
        let app = rune::App::new(rune::AppSpec::new("test", (100.0, 100.0), || State::new_at(None, Paths::new()), |_: &State, _| rune::el()));
        let handle = app.handle();
        let outcome = find::run_query(&handle, &client, &model, &paths, &q);
        println!("found {} new; notes {:?}", outcome.found, outcome.notes);
        let jobs = paths.load_jobs();
        for id in &outcome.job_ids {
            let (job, score) = jobs.iter().find(|(j, _)| &j.id == id).unwrap();
            println!("{:.1} | {} | {} | {} | {}", score.as_ref().unwrap().score, job.company, job.title, job.location, job.url);
        }
        assert!(!outcome.job_ids.is_empty() && outcome.job_ids.len() <= q.limit);
        let _ = client.delete_session(&session);
    }
}


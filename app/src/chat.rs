//! The Assistant chat: the person writes in plain words, `ja-chat` answers and picks one action
//! (search, check links, prepare, update the profile, or nothing), and the app runs it. Each
//! conversation is a file of its own in [`Paths::chats`], out of the agents' reach.

use rune::{AppHandle, TextEdit};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::apply;
use crate::files;
use crate::find::{self, SearchQuery};
use crate::opencode::{Client, ModelRef, Stop};
use crate::paths::Paths;
use crate::prepare;
use crate::profile::{self, Card, CardState, Change};
use crate::state::{self, State};
use crate::store::{self, Status, read_json, write_json};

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
    /// Documents sent with it, or made in answer to it, by name.
    pub files: Vec<String>,
    /// A change to the profile: made, or suggested and waiting for the person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<Card>,
    /// Facts from this turn kept with the person's answers.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub remembered: Vec<Remembered>,
    /// The turn was stopped or failed: it can be tried again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub again: bool,
}

/// A fact kept in `answers.json`: its id there, and what it was about, so an id used again later
/// is not taken for it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Remembered {
    pub id: String,
    pub question: String,
}

impl ChatMessage {
    pub fn user(text: impl Into<String>) -> Self {
        ChatMessage {
            role: "user".into(),
            text: text.into(),
            ..Self::default()
        }
    }
    pub fn assistant(text: impl Into<String>) -> Self {
        ChatMessage {
            role: "assistant".into(),
            text: text.into(),
            ..Self::default()
        }
    }
}

/// `<chat id>.json`: a conversation and the assistant's session behind it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct ChatFile {
    /// The short name the assistant gave it.
    pub title: Option<String>,
    pub session_id: Option<String>,
    pub messages: Vec<ChatMessage>,
    /// When the last message was added, in milliseconds since 1970.
    pub updated: u64,
    /// The person keeps it at the top of the list.
    pub pinned: bool,
}

/// A saved chat, as the sidebar lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatEntry {
    pub id: String,
    pub title: String,
    pub updated: u64,
    pub session: Option<String>,
    pub pinned: bool,
}

impl ChatEntry {
    fn new(id: &str, chat: &ChatFile) -> Self {
        ChatEntry {
            id: id.to_owned(),
            title: title(chat.title.as_deref(), &chat.messages),
            updated: chat.updated,
            session: chat.session_id.clone(),
            pinned: chat.pinned,
        }
    }
}

/// What a chat is called: the short name the assistant gave it. Until there is one, how the person's
/// first message starts, or the document they sent.
pub fn title(given: Option<&str>, messages: &[ChatMessage]) -> String {
    const MOST: usize = 160;
    if let Some(given) = given {
        return given.to_owned();
    }
    let name = messages
        .iter()
        .filter(|m| m.role == "user")
        .find_map(|m| {
            let line = m.text.lines().map(str::trim).find(|l| !l.is_empty());
            line.or(m.files.first().map(String::as_str))
        })
        .unwrap_or("New chat");
    if name.chars().count() <= MOST {
        return name.to_owned();
    }
    let cut: String = name.chars().take(MOST - 1).collect();
    format!("{}…", cut.trim_end())
}

fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

pub(crate) fn now() -> u64 {
    millis(std::time::SystemTime::now())
}

fn millis(at: std::time::SystemTime) -> u64 {
    at.duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// How long ago a chat was last added to, short: "2m", "5h", "3d", then the day.
pub fn ago(updated: u64, now: u64) -> String {
    let minutes = now.saturating_sub(updated) / 60_000;
    match minutes {
        0 => "now".into(),
        1..60 => format!("{minutes}m"),
        60..1_440 => format!("{}h", minutes / 60),
        1_440..43_200 => format!("{}d", minutes / 1_440),
        _ => day(updated),
    }
}

/// The day a chat was last added to, as the app's other dates read.
pub fn day(updated: u64) -> String {
    chrono::DateTime::from_timestamp_millis(updated as i64)
        .map(|at| at.with_timezone(&chrono::Local).format("%Y-%m-%d"))
        .map_or_else(String::new, |d| crate::ui::look::short_date(&d.to_string()))
}

fn chat_path(paths: &Paths, id: &str) -> std::path::PathBuf {
    paths.chats().join(format!("{id}.json"))
}

pub fn load(paths: &Paths, id: &str) -> Result<ChatFile, String> {
    read_json(&chat_path(paths, id))
}

pub fn save(paths: &Paths, id: &str, chat: &ChatFile) -> Result<(), String> {
    write_json(&chat_path(paths, id), chat)
}

/// The id of the one chat there was before there could be several.
const FIRST_CHAT: &str = "first";

/// Moves the one `chat.json` of older versions out of the data folder, where the agents read, to
/// the other chats. It is deleted only once its copy is written; one that can't be read moves as
/// it is.
fn move_old_chat(paths: &Paths) -> Result<(), String> {
    let old = paths.app_file("chat.json");
    if !old.is_file() {
        return Ok(());
    }
    let bytes = std::fs::read(&old).map_err(|e| e.to_string())?;
    match serde_json::from_slice::<ChatFile>(&bytes) {
        Ok(mut chat) => {
            // An older app may have written a different conversation since the first import.
            let first = load(paths, FIRST_CHAT).ok();
            if !first
                .is_some_and(|c| c.session_id == chat.session_id && c.messages == chat.messages)
            {
                let changed = std::fs::metadata(&old).and_then(|m| m.modified());
                chat.updated = changed.map_or_else(|_| now(), millis);
                let id = if chat_path(paths, FIRST_CHAT).exists() {
                    chat.session_id = None;
                    new_id()
                } else {
                    FIRST_CHAT.into()
                };
                save(paths, &id, &chat)?;
            }
        }
        Err(e) => {
            eprintln!("The old chat could not be read: {e}");
            std::fs::create_dir_all(paths.chats()).map_err(|e| e.to_string())?;
            store::replace_file(&paths.chats().join("chat.json.unreadable"), &bytes)?;
        }
    }
    std::fs::remove_file(&old).map_err(|e| e.to_string())
}

/// The saved chats, the latest first.
fn list(paths: &Paths) -> Vec<ChatEntry> {
    let mut chats: Vec<ChatEntry> = std::fs::read_dir(paths.chats())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            let name = f.file_name().into_string().ok()?;
            let id = name.strip_suffix(".json")?;
            match load(paths, id) {
                Ok(chat) => Some(ChatEntry::new(id, &chat)),
                Err(e) => {
                    eprintln!("A saved chat could not be read: {e}");
                    None
                }
            }
        })
        .collect();
    chats.sort_by_key(|c| std::cmp::Reverse(c.updated));
    chats
}

/// `settings.json`: the model the person picked in the composer. Settings written before there
/// were other providers hold only `model`, a ChatGPT model.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Settings {
    provider: Option<String>,
    model: Option<String>,
    /// Models picked before, the latest first.
    recent: Vec<SavedModel>,
    theme: Theme,
    auto_submit: bool,
}

/// Light, dark, or as the computer is set.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    Light,
    Dark,
    /// Also what a value this version does not know reads as.
    #[default]
    #[serde(other)]
    System,
}

impl Theme {
    pub fn scheme(self) -> rune::ColorScheme {
        match self {
            Theme::System => rune::ColorScheme::System,
            Theme::Light => rune::ColorScheme::Light,
            Theme::Dark => rune::ColorScheme::Dark,
        }
    }
}

pub fn saved_theme(paths: &Paths) -> Theme {
    read_json::<Settings>(&paths.app_file("settings.json"))
        .map(|s| s.theme)
        .unwrap_or_default()
}

pub fn saved_auto_submit(paths: &Paths) -> bool {
    read_json::<Settings>(&paths.app_file("settings.json")).is_ok_and(|s| s.auto_submit)
}

impl State {
    pub fn set_auto_submit(&mut self, enabled: bool) {
        if !enabled {
            self.auto_submit = false;
            self.cancel_auto_submit();
        }
        let file = self.paths.app_file("settings.json");
        let settings = Settings {
            auto_submit: enabled,
            ..read_json(&file).unwrap_or_default()
        };
        match write_json(&file, &settings) {
            Ok(()) => self.auto_submit = enabled,
            Err(e) => {
                self.error = Some(format!(
                    "Couldn't save your submission setting. Check it before restarting the app. {e}"
                ))
            }
        }
    }
}

/// The person picked light, dark or the computer's setting: shown at once, and kept.
pub fn set_theme(s: &mut State, theme: Theme) {
    s.theme = theme;
    if let Some(handle) = &s.handle {
        handle.set_color_scheme(theme.scheme());
    }
    let file = s.paths.app_file("settings.json");
    let settings = Settings {
        theme,
        auto_submit: s.auto_submit,
        ..read_json(&file).unwrap_or_default()
    };
    if let Err(e) = write_json(&file, &settings) {
        eprintln!("Could not save the theme: {e}");
    }
}

#[derive(Serialize, Deserialize, Clone)]
struct SavedModel {
    provider: String,
    model: String,
}

/// How many models the model menu keeps under "Recent".
const RECENT: usize = 3;

/// The models picked before the current one, the latest first.
pub fn recent_models(paths: &Paths) -> Vec<ModelRef> {
    read_json::<Settings>(&paths.app_file("settings.json"))
        .map(|s| {
            s.recent
                .into_iter()
                .map(|m| ModelRef::new(&m.provider, &m.model))
                .collect()
        })
        .unwrap_or_default()
}

fn saved_model(paths: &Paths) -> Option<ModelRef> {
    let settings = read_json::<Settings>(&paths.app_file("settings.json")).ok()?;
    let id = settings.model?;
    Some(ModelRef::new(
        settings.provider.as_deref().unwrap_or("openai"),
        &id,
    ))
}

/// The model to use and the ones there are (only the newest of each, see `Client::models`): the
/// person's pick from `settings.json` when it is still offered (or the list could not be read, as
/// can happen just after signing in), else its newer version, else `default`. `JSA_MODEL` (test
/// runs) always wins.
pub fn chosen_model(
    client: &Client,
    paths: &Paths,
    default: Option<ModelRef>,
) -> (Option<ModelRef>, Vec<(ModelRef, String)>) {
    let Some(default) = default else {
        return (None, Vec::new());
    };
    let models = client.models().unwrap_or_default();
    (Some(pick_model(paths, &models, default)), models)
}

fn pick_model(paths: &Paths, models: &[(ModelRef, String)], default: ModelRef) -> ModelRef {
    match saved_model(paths) {
        Some(m) if std::env::var_os("JSA_MODEL").is_none() => {
            if models.is_empty() || models.iter().any(|(id, _)| *id == m) {
                m
            } else {
                crate::opencode::newer_version(&m, models)
                    .cloned()
                    .unwrap_or(default)
            }
        }
        _ => default,
    }
}

/// The person picked a model: used for everything the assistant does from now on, and kept.
pub fn set_model(s: &mut State, model: &ModelRef) {
    s.model_menu = false;
    s.model_search = TextEdit::default();
    if let Some(before) = s.model.replace(model.clone()).filter(|m| m != model) {
        s.recent_models.retain(|m| m != &before);
        s.recent_models.insert(0, before);
    }
    s.recent_models.retain(|m| m != model);
    s.recent_models.truncate(RECENT);
    let settings = Settings {
        provider: Some(model.provider.clone()),
        model: Some(model.id.clone()),
        recent: s
            .recent_models
            .iter()
            .map(|m| SavedModel {
                provider: m.provider.clone(),
                model: m.id.clone(),
            })
            .collect(),
        theme: s.theme,
        auto_submit: s.auto_submit,
    };
    if let Err(e) = write_json(&s.paths.app_file("settings.json"), &settings) {
        eprintln!("Could not save the model: {e}");
    }
}

/// The person removed one of a provider's accounts that is not in use. Gone from the list at once.
pub fn remove_account(s: &mut State, id: &str) {
    if !s.accounts.iter().any(|a| a.id == id && !a.active) {
        return;
    }
    s.accounts.retain(|a| a.id != id);
    let (Some(client), Some(handle)) = (s.client(), s.handle.clone()) else {
        return;
    };
    let (paths, id) = (s.paths.clone(), id.to_owned());
    std::thread::spawn(move || {
        if let Err(e) = client.remove_account(&id) {
            handle.update(move |s, _| s.error = Some(e));
        }
        state::refresh_sign_in(&client, &handle, &paths);
    });
}

/// The person chose which of a provider's accounts runs the assistant. Shown at once; what the
/// account offers is read again once OpenCode has switched.
pub fn use_account(s: &mut State, id: &str) {
    let Some(provider) = s
        .accounts
        .iter()
        .find(|a| a.id == id)
        .map(|a| a.provider.clone())
    else {
        return;
    };
    for a in s.accounts.iter_mut().filter(|a| a.provider == provider) {
        a.active = a.id == id;
    }
    let (Some(client), Some(handle)) = (s.client(), s.handle.clone()) else {
        return;
    };
    let (paths, id) = (s.paths.clone(), id.to_owned());
    std::thread::spawn(move || {
        if let Err(e) = client.use_account(&id) {
            handle.update(move |s, _| s.error = Some(e));
        }
        state::refresh_sign_in(&client, &handle, &paths);
    });
}

/// A model's name for the person: as its provider names it, else made readable from its id.
pub fn model_name(s: &State) -> String {
    let Some(model) = &s.model else {
        return "Pick a model".into();
    };
    s.models
        .iter()
        .find(|(m, _)| m == model)
        .map_or_else(|| readable(&model.id), |(_, name)| name.clone())
}

/// "gpt-6.1-terra" as "GPT-6.1 Terra", "deepseek/deepseek-v4-pro" as "DeepSeek V4 Pro".
fn readable(id: &str) -> String {
    let id = id.rsplit('/').next().unwrap_or(id);
    let (head, rest) = match id.split_once('-') {
        Some((maker, rest)) if maker.eq_ignore_ascii_case("gpt") => match rest.split_once('-') {
            Some((version, rest)) => (format!("GPT-{version}"), rest),
            None => (format!("GPT-{rest}"), ""),
        },
        _ => (String::new(), id),
    };
    let words = rest.split('-').filter(|w| !w.is_empty()).map(|w| match w {
        "deepseek" => "DeepSeek".to_owned(),
        w => w[..1].to_uppercase() + &w[1..],
    });
    head.split(' ')
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .chain(words)
        .collect::<Vec<_>>()
        .join(" ")
}

/// What `ja-chat` asked the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Search(SearchQuery),
    CheckUrls(Vec<String>),
    Prepare {
        job_id: String,
        direction: Option<String>,
    },
    UpdateProfile(Change),
    /// Jobs to offer to apply to. Only the person's press on that list starts anything.
    Apply(Vec<String>),
    None,
}

/// The jobs the assistant offers to apply to, under the newest message. Never saved: another
/// message, another chat or a restart takes it away.
#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    pub job_ids: Vec<String>,
    /// The person pressed the button for this list.
    pub started: bool,
}

/// How many jobs one proposal holds.
const MAX_APPLY: usize = 10;

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn text_of(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_owned)
}

/// How many job sites one search visits.
const MAX_SITES: usize = 5;
/// How many links one message can add.
const MAX_URLS: usize = 10;

/// The links the assistant may add: each a single `http`/`https` address, each once, at most
/// [`MAX_URLS`], none pointing at this computer or the local network unless
/// `JSA_ALLOW_LOCAL_URLS=1` (local tests).
fn check_list(urls: Vec<String>) -> Vec<String> {
    let allow_local = std::env::var("JSA_ALLOW_LOCAL_URLS").is_ok_and(|v| v == "1");
    let mut out: Vec<String> = Vec::new();
    for url in urls {
        let Some(url) = state::job_url(&url) else {
            continue;
        };
        if (!allow_local && is_local(&url))
            || out
                .iter()
                .any(|u| jsa_feeds::dedupe_key(u) == jsa_feeds::dedupe_key(&url))
        {
            continue;
        }
        out.push(url);
        if out.len() == MAX_URLS {
            break;
        }
    }
    out
}

/// Whether a link points at this computer or a private or link-local network.
fn is_local(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else {
        return true;
    };
    match u.host() {
        None => true,
        Some(url::Host::Domain(d)) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            d == "localhost" || d.ends_with(".localhost")
        }
        Some(url::Host::Ipv4(ip)) => {
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified()
        }
        Some(url::Host::Ipv6(ip)) => {
            let first = ip.segments()[0];
            ip.is_loopback()
                || ip.is_unspecified()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || ip.to_ipv4_mapped().is_some_and(|v4| {
                    v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified()
                })
        }
    }
}

/// The job sites in a list as `ja-chat` names them, each once, none on this computer or the local
/// network, at most [`MAX_SITES`].
fn named_sites(list: &Value) -> Vec<String> {
    let mut sites: Vec<String> = Vec::new();
    for site in strings(list).iter().filter_map(|s| find::site_named(s)) {
        if !sites.contains(&site) {
            sites.push(site);
        }
    }
    sites.truncate(MAX_SITES);
    sites
}

impl Action {
    fn from_value(a: &Value) -> Action {
        match a["kind"].as_str().unwrap_or_default() {
            "search" => {
                let sites = named_sites(&a["sites"]);
                let missions: Vec<find::Mission> = a["missions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|m| {
                        let brief = text_of(&m["brief"])?;
                        Some(find::Mission {
                            brief,
                            sites: named_sites(&m["sites"]),
                        })
                    })
                    .take(find::MAX_MISSIONS)
                    .collect();
                Action::Search(SearchQuery {
                    limit: a["limit"].as_u64().map_or(10, |n| n.clamp(1, 20) as usize),
                    roles: strings(&a["roles"]),
                    keywords: strings(&a["keywords"]),
                    locations: strings(&a["locations"]),
                    companies: strings(&a["companies"]),
                    // "" is the person asking for any level. Left out, `with_profile` uses the profile's.
                    seniority: match a["seniority"].as_str() {
                        Some(level) if level.trim().is_empty() => "any".into(),
                        level => level.unwrap_or_default().trim().to_owned(),
                    },
                    avoid: strings(&a["avoid"]),
                    instructions: text_of(&a["instructions"]).unwrap_or_default(),
                    // A named site or a planned mission is always searched.
                    use_sites: !sites.is_empty()
                        || !missions.is_empty()
                        || a["use_sites"].as_bool().unwrap_or(true),
                    sites,
                    missions,
                })
            }
            "check_urls" => Action::CheckUrls(check_list(strings(&a["urls"]))),
            "prepare" => match text_of(&a["job_id"]) {
                Some(job_id) => Action::Prepare {
                    job_id,
                    direction: text_of(&a["direction"]),
                },
                None => Action::None,
            },
            "update_profile" => Action::UpdateProfile(Change::from_value(a)),
            "apply" => {
                let mut ids: Vec<String> = Vec::new();
                for id in strings(&a["job_ids"]) {
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
                match ids.is_empty() {
                    true => Action::None,
                    false => Action::Apply(ids),
                }
            }
            _ => Action::None,
        }
    }
}

/// Reads what `ja-chat` wrote. A file that is missing or does not parse leaves the assistant's
/// own words as the reply and no action.
pub fn parse_action(file: Option<&str>, fallback: &str) -> (String, Action) {
    let fallback = || {
        let words = fallback.trim();
        let words = if words.is_empty() {
            "Sorry, I lost my train of thought. Could you say that again?"
        } else {
            words
        };
        (words.to_owned(), Action::None)
    };
    let Some(v) = file.and_then(|f| serde_json::from_str::<Value>(f).ok()) else {
        return fallback();
    };
    let reply = text_of(&v["reply"]);
    let action = Action::from_value(&v["action"]);
    match reply {
        Some(r) => (r, action),
        None if action != Action::None => (String::new(), action),
        None => fallback(),
    }
}

/// The saved jobs, small, for `ja-chat` to read, and what the person turned down in this chat.
fn write_context(paths: &Paths, chat: &str) -> Result<(), String> {
    let jobs: Vec<Value> = paths
        .load_jobs()
        .into_iter()
        .map(|(job, score)| {
            let ok = score
                .as_ref()
                .filter(|s| s.error.is_none() && s.score > 0.0);
            json!({
                "id": job.id,
                "title": job.title,
                "company": job.company,
                "location": job.location,
                "status": job.status,
                "score": ok.map(|s| s.score),
                "band": ok.map(|s| s.band()),
                "summary": ok.map(|s| s.summary.clone()),
                "prepared": prepare::has_documents(&paths.job_dir(&job.id)),
            })
        })
        .collect();
    let documents: Vec<Value> = files::list(paths)
        .iter()
        .map(|name| json!({ "name": name, "read_at": files::readable(paths, name) }))
        .collect();
    // Without Deadbolt (Windows, for now) there are no saved job site logins to sign in with.
    let site_accounts = crate::logins::Logins::new(paths).is_some();
    let chat = load(paths, chat).unwrap_or_default();
    // Suggestions they turned down, so the assistant does not bring them up again.
    let declined: Vec<Value> = chat
        .messages
        .iter()
        .filter_map(|m| m.profile.as_ref())
        .flat_map(|c| match c.state {
            CardState::Declined => &c.change.items,
            _ => &c.left_out,
        })
        .map(|i| json!({ "list": i.list, "value": i.value }))
        .collect();
    write_json(
        &paths.app_file("chat-context.json"),
        &json!({
            "jobs": jobs,
            "documents": documents,
            "site_accounts": site_accounts,
            "declined": declined,
            "chat_title": chat.title,
        }),
    )
}

/// Points messages at a job's new name. Whether any named it.
fn rename_job(messages: &mut [ChatMessage], old: &str, new: &str) -> bool {
    let mut changed = false;
    for id in messages
        .iter_mut()
        .flat_map(|m| m.job_ids.iter_mut())
        .filter(|id| *id == old)
    {
        *id = new.to_owned();
        changed = true;
    }
    changed
}

impl State {
    /// Reads the saved chats when the app opens, and opens the latest.
    pub(crate) fn open_chats(&mut self) {
        if let Err(e) = move_old_chat(&self.paths) {
            eprintln!("The old chat could not be moved: {e}");
        }
        self.chats = list(&self.paths);
        let latest = self.chats.first().map(|c| c.id.clone());
        match latest.and_then(|id| Some((load(&self.paths, &id).ok()?, id))) {
            Some((chat, id)) => show(self, id, chat),
            None => show(self, new_id(), ChatFile::default()),
        }
    }

    /// Writes the open chat and lists it. `updated` is when its last message came.
    fn store_chat(&mut self, updated: u64) -> Result<(), String> {
        let entry = self.chats.iter().find(|c| c.id == self.chat_id);
        let chat = ChatFile {
            title: self.chat_title.clone(),
            session_id: self.chat_session.clone(),
            messages: self.chat_messages.clone(),
            updated,
            pinned: entry.is_some_and(|c| c.pinned),
        };
        self.chats.retain(|c| c.id != self.chat_id);
        self.chats.insert(0, ChatEntry::new(&self.chat_id, &chat));
        self.chats.sort_by_key(|c| std::cmp::Reverse(c.updated));
        save(&self.paths, &self.chat_id, &chat)
    }

    /// When the open chat's last message came.
    fn chat_updated(&self) -> u64 {
        let entry = self.chats.iter().find(|c| c.id == self.chat_id);
        entry.map_or_else(now, |c| c.updated)
    }

    fn save_chat(&mut self) {
        if let Err(e) = self.store_chat(self.chat_updated()) {
            eprintln!("Could not save the chat: {e}");
        }
    }

    fn chat_say(&mut self, message: ChatMessage) {
        self.chat_messages.push(message);
        // Always after the others, so this chat is the latest also when the clock went back.
        let last = self.chats.first().map_or(0, |c| c.updated);
        if let Err(e) = self.store_chat(now().max(last + 1)) {
            eprintln!("Could not save the chat: {e}");
        }
    }

    /// A job's folder was renamed: every chat points at its new name.
    pub(crate) fn chat_renamed(&mut self, old: &str, new: &str) {
        if rename_job(&mut self.chat_messages, old, new) {
            self.save_chat();
        }
        let offered = self.chat_apply.iter_mut().flat_map(|p| &mut p.job_ids);
        for id in offered.filter(|id| *id == old) {
            *id = new.to_owned();
        }
        for entry in self.chats.iter().filter(|c| c.id != self.chat_id) {
            let renamed = load(&self.paths, &entry.id).and_then(|mut chat| {
                match rename_job(&mut chat.messages, old, new) {
                    true => save(&self.paths, &entry.id, &chat),
                    false => Ok(()),
                }
            });
            if let Err(e) = renamed {
                eprintln!("A saved chat could not follow a renamed job: {e}");
            }
        }
    }
}

/// Whether another chat can be opened now. A turn writes to the open chat and to files all chats
/// share, and documents being read go with its next message. Work on applications does not matter.
pub fn can_switch(s: &State) -> bool {
    !s.chat_busy && files::attaching(s).is_empty()
}

/// Puts a chat on screen, with what was being typed and attached in it.
fn show(s: &mut State, id: String, chat: ChatFile) {
    (s.chat_input, s.chat_files) = s.chat_drafts.remove(&id).unwrap_or_default();
    s.chat_id = id;
    s.chat_title = chat.title;
    s.chat_messages = chat.messages;
    s.chat_session = chat.session_id;
    s.chat_apply = None;
    s.chat_copied = None;
    s.files_note = None;
    s.doc_preview = None;
    s.deleting_chat = None;
}

/// Saves the open chat and puts its draft aside. False, with the chat still open, when it could
/// not be saved.
fn leave(s: &mut State) -> bool {
    if !s.chat_messages.is_empty()
        && let Err(e) = s.store_chat(s.chat_updated())
    {
        s.error = Some(format!(
            "This chat could not be saved, so it stays open. {e}"
        ));
        return false;
    }
    let draft = (
        std::mem::take(&mut s.chat_input),
        std::mem::take(&mut s.chat_files),
    );
    if !draft.0.text.trim().is_empty() || !draft.1.is_empty() {
        s.chat_drafts.insert(s.chat_id.clone(), draft);
    }
    true
}

/// The person picked another chat.
pub fn open_chat(s: &mut State, id: &str) {
    if !can_switch(s) {
        return;
    }
    if id == s.chat_id {
        return;
    }
    match load(&s.paths, id) {
        Ok(chat) => {
            if leave(s) {
                show(s, id.to_owned(), chat);
            }
        }
        Err(e) => s.error = Some(format!("That chat could not be opened. {e}")),
    }
}

/// "New chat": an empty one, or the one started before that holds only a draft. The open chat
/// stays in the list.
pub fn new_chat(s: &mut State) {
    if !can_switch(s) || s.chat_messages.is_empty() || !leave(s) {
        return;
    }
    let started = s
        .chat_drafts
        .keys()
        .find(|id| !s.chats.iter().any(|c| c.id == **id))
        .cloned();
    show(s, started.unwrap_or_else(new_id), ChatFile::default());
}

/// A turn of the chat: what stops it, and the thread it runs on.
pub struct Turn {
    stop: Stop,
    thread: std::thread::JoinHandle<()>,
}

/// Changes the app for a turn, unless the person stopped it meanwhile.
fn tell(handle: &AppHandle<State>, client: &Client, f: impl FnOnce(&mut State) + Send + 'static) {
    let client = client.clone();
    handle.update(move |s, _| {
        if !client.stopped() {
            f(s)
        }
    });
}

/// The person sent a message. One still being answered is stopped first.
pub fn send(s: &mut State, text: String) {
    let text = text.trim().to_owned();
    if !files::attaching(s).is_empty() || (text.is_empty() && s.chat_files.is_empty()) {
        return;
    }
    stop(s);
    s.chat_apply = None;
    s.chat_input = TextEdit::default();
    s.files_note = None;
    let attached = std::mem::take(&mut s.chat_files);
    s.chat_say(ChatMessage {
        files: attached.clone(),
        ..ChatMessage::user(&text)
    });
    let (Some(client), Some(handle), Some(model)) = (s.client(), s.handle.clone(), s.model.clone())
    else {
        s.chat_say(ChatMessage::assistant(
            "The assistant is not ready yet. Connect an AI account first, then ask again.",
        ));
        return;
    };
    s.chat_busy = true;
    s.chat_progress = "Thinking…".into();
    s.chat_stream.clear();
    let (paths, session, chat) = (s.paths.clone(), s.chat_session.clone(), s.chat_id.clone());
    let last = s.chat_turn.take();
    let stop = Stop::default();
    let client = client.stoppable(&stop);
    let thread = std::thread::spawn(move || {
        // A stopped turn ends first, also one from another chat: they use the same files.
        if let Some(last) = last {
            let _ = last.thread.join();
        }
        if let Err(e) = write_context(&paths, &chat) {
            eprintln!("Could not write chat-context.json: {e}");
        }
        let before = files::snapshot(&paths);
        let text = with_attached(&paths, &text, &attached);
        // Known at once, so the reply can show as it is written.
        let on_session = |id: &str| {
            let id = id.to_owned();
            tell(&handle, &client, move |s| s.chat_session = Some(id));
        };
        let result = converse(&client, &model, &paths, session, &text, on_session);
        match result {
            Err(e) => tell(&handle, &client, move |s| {
                s.chat_say(ChatMessage {
                    notes: vec![e],
                    again: true,
                    ..ChatMessage::assistant("I could not finish that.")
                });
                s.documents = files::list(&s.paths);
                finish(s);
            }),
            Ok(turn) => {
                let made = files::changed(&paths, &before);
                tell(&handle, &client, move |s| {
                    s.chat_session = Some(turn.session);
                    // Named once: a name that kept changing would be hard to find again.
                    if s.chat_title.is_none() {
                        s.chat_title = turn.title;
                    }
                    // The reply replaces what streamed in while it was written.
                    s.chat_stream.clear();
                    let mut remembered = Vec::new();
                    for (question, answer) in turn.remember {
                        match s.paths.add_answer(&question, &answer, None) {
                            Ok(Some(id)) => remembered.push(Remembered { id, question }),
                            // It was there already.
                            Ok(None) => {}
                            Err(e) => s.error = Some(e),
                        }
                    }
                    s.answers = s.paths.load_answers();
                    s.documents = files::list(&s.paths);
                    let mut suggest = turn.suggest.unwrap_or_default();
                    let unreadable = suggest.leave_out_unreadable();
                    let notes = (!unreadable.is_empty()).then(|| {
                        format!(
                            "The app can't read the jobs page of {} yet, so I left {} out. You can paste links to their jobs.",
                            find::and_list(&unreadable),
                            if unreadable.len() == 1 { "it" } else { "them" }
                        )
                    });
                    let new = !suggest.still_new(&s.paths.load_profile()).is_empty()
                        || suggest.level.is_some();
                    let suggest = new.then(|| Card {
                        change: suggest,
                        ..Card::default()
                    });
                    if turn.reply.is_empty()
                        && made.is_empty()
                        && suggest.is_none()
                        && remembered.is_empty()
                    {
                        s.save_chat();
                    } else {
                        s.chat_say(ChatMessage {
                            files: made,
                            profile: suggest,
                            remembered,
                            notes: notes.into_iter().collect(),
                            ..ChatMessage::assistant(turn.reply)
                        });
                    }
                });
                act(&handle, &client, &model, &paths, turn.action);
            }
        }
    });
    s.chat_turn = Some(Turn { stop, thread });
}

/// Sends the person's last message again, after a turn that was stopped or failed. When nothing
/// else came of that turn, the new try takes its place. What they are typing stays.
pub fn try_again(s: &mut State) {
    let Some(at) = s.chat_messages.iter().rposition(|m| m.role == "user") else {
        return;
    };
    if !ready(s) {
        return;
    }
    let ChatMessage { text, files, .. } = s.chat_messages[at].clone();
    if s.chat_messages[at + 1..].iter().all(|m| m.again) {
        s.chat_messages.truncate(at);
    }
    let draft = std::mem::take(&mut s.chat_input);
    let attached = std::mem::replace(&mut s.chat_files, files);
    send(s, text);
    s.chat_input = draft;
    s.chat_files = attached;
}

/// Takes a remembered fact out of the person's answers again.
pub fn forget(s: &mut State, id: &str) {
    match s.paths.change_answer(id, None) {
        // Open for editing on the Profile: there is nothing left to edit.
        Ok(()) if s.answer_edit.as_ref().is_some_and(|(open, _)| open == id) => {
            s.answer_edit = None
        }
        Ok(()) => {}
        Err(e) => s.error = Some(e),
    }
    s.answers = s.paths.load_answers();
}

/// The message as the assistant gets it: with where to read what the person attached.
fn with_attached(paths: &Paths, text: &str, attached: &[String]) -> String {
    let mut out = text.to_owned();
    for name in attached {
        out.push_str(&format!(
            "\n\n[The person attached \"{name}\". Read it at \"{}\".]",
            files::readable(paths, name)
        ));
    }
    out.trim().to_owned()
}

/// "Stop": ends what the assistant is doing, its searches and checks too, so the person can ask
/// for something else. What it already found or wrote stays.
pub fn stop(s: &mut State) {
    if !s.chat_busy {
        return;
    }
    if let (Some(turn), Some(client)) = (s.chat_turn.take(), s.client()) {
        turn.stop.set();
        let stop = turn.stop.clone();
        let thread = std::thread::spawn(move || {
            client.halt(&turn.stop);
            let _ = turn.thread.join();
        });
        s.chat_turn = Some(Turn { stop, thread });
    }
    let session = s.chat_session.clone();
    s.questions.retain(|q| Some(&q.session) != session.as_ref());
    s.chat_say(ChatMessage {
        again: true,
        ..ChatMessage::assistant("Stopped.")
    });
    s.documents = files::list(&s.paths);
    finish(s);
}

/// What a search is doing now. The same kind of work again takes the place of its last line, so
/// the steps stay few: the boards, the job sites, the postings, the checks.
pub fn step(s: &mut State, words: String) {
    let same = s.chat_steps.last().is_some_and(|l| kind(l) == kind(&words));
    if same {
        s.chat_steps.pop();
    }
    s.chat_progress = words.clone();
    s.chat_steps.push(words);
}

fn kind(step: &str) -> &str {
    // "Looking at" is the employers' boards, "Looking on" the job sites.
    let words = if step.starts_with("Looking") { 10 } else { 7 };
    step.get(..words).unwrap_or(step)
}

/// A step once it is over, in the past.
pub fn step_done(step: &str) -> String {
    match kind(step) {
        "Looking at" => "Looked at employers' own job boards".into(),
        "Looking on" => {
            let sites = step.trim_start_matches("Looking on ");
            let sites = sites.split(" in your browser").next().unwrap_or(sites);
            format!("Looked on {sites} in your browser")
        }
        "Reading" => "Read the postings".into(),
        "Checkin" => "Checked them against your CV".into(),
        _ => step.into(),
    }
}

fn finish(s: &mut State) {
    s.chat_busy = false;
    s.chat_progress.clear();
    s.chat_steps.clear();
    s.chat_stream.clear();
}

/// What a turn with `ja-chat` came to.
struct Answered {
    session: String,
    /// A short name for the chat.
    title: Option<String>,
    reply: String,
    action: Action,
    /// Facts to keep with the person's answers: (what it is about, the fact).
    remember: Vec<(String, String)>,
    /// A change to the profile the assistant suggests.
    suggest: Option<Change>,
}

/// One turn with `ja-chat`. `on_session` hears the session before the turn starts.
fn converse(
    client: &Client,
    model: &ModelRef,
    paths: &Paths,
    session: Option<String>,
    text: &str,
    on_session: impl Fn(&str),
) -> Result<Answered, String> {
    let out = paths.app_file("chat-action.json");
    let _ = std::fs::remove_file(&out);
    let mut session = match session {
        // The model may have changed since the chat began.
        Some(id) => {
            let _ = client.set_session_model(&id, model);
            id
        }
        None => client.create_session("Assistant chat", model, json!({ "kind": "chat" }))?,
    };
    on_session(&session);
    // A session gone from the engine (deleted by hand) is started again once. Any other problem,
    // or a stop, keeps the conversation for the next try.
    if let Err(e) = client.prompt(&session, text, "ja-chat") {
        if client.stopped() || !gone(client, &session) {
            return Err(e);
        }
        session = client.create_session("Assistant chat", model, json!({ "kind": "chat" }))?;
        on_session(&session);
        client.prompt(&session, text, "ja-chat")?;
    }
    client.wait(&session)?;
    client.finished(&session)?;
    let file = std::fs::read_to_string(&out).ok();
    let said = if usable_action(file.as_deref()) {
        String::new()
    } else {
        last_reply(client, &session)
    };
    let (reply, action) = parse_action(file.as_deref(), &said);
    Ok(Answered {
        session,
        title: short_title(file.as_deref()),
        reply,
        action,
        remember: to_remember(file.as_deref()),
        suggest: suggested(file.as_deref()),
    })
}

/// Whether the engine answers that it no longer has the session. When it is not answering at
/// all, the session may well still be there.
fn gone(client: &Client, session: &str) -> bool {
    matches!(client.get(&format!("/api/session/{session}")), Err(e) if e != crate::opencode::ENGINE_GONE)
}

/// The short name `chat-action.json` gives the chat: one line, as many whole words as fit.
fn short_title(file: Option<&str>) -> Option<String> {
    const MOST: usize = 40;
    let v: Value = serde_json::from_str(file?).ok()?;
    let mut name = String::new();
    for word in v["title"].as_str()?.split_whitespace() {
        if !name.is_empty() && name.chars().count() + 1 + word.chars().count() > MOST {
            break;
        }
        if !name.is_empty() {
            name.push(' ');
        }
        name.extend(word.chars().take(MOST));
    }
    let name = name.trim_matches(|c: char| c.is_whitespace() || "\"'“”‘’.,:;".contains(c));
    (!name.is_empty()).then(|| name.to_owned())
}

/// The facts `chat-action.json` asks to keep.
fn to_remember(file: Option<&str>) -> Vec<(String, String)> {
    let v: Value = file
        .and_then(|f| serde_json::from_str(f).ok())
        .unwrap_or_default();
    v["remember"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| Some((text_of(&r["question"])?, text_of(&r["answer"])?)))
        .collect()
}

/// The change to the profile `chat-action.json` suggests.
fn suggested(file: Option<&str>) -> Option<Change> {
    let v: Value = serde_json::from_str(file?).ok()?;
    Some(Change::from_value(&v["suggest"])).filter(|c| !c.is_empty())
}

/// Whether `chat-action.json` parses and says something: a reply or an action.
fn usable_action(file: Option<&str>) -> bool {
    file.and_then(|f| serde_json::from_str::<Value>(f).ok())
        .is_some_and(|v| {
            text_of(&v["reply"]).is_some() || Action::from_value(&v["action"]) != Action::None
        })
}

/// The assistant's last words in a session, for when it wrote no file.
fn last_reply(client: &Client, session: &str) -> String {
    let Ok(v) = client.get(&format!(
        "/api/session/{session}/message?order=desc&limit=10"
    )) else {
        return String::new();
    };
    let items = v
        .as_array()
        .or_else(|| v["items"].as_array())
        .cloned()
        .unwrap_or_default();
    for m in &items {
        if m["type"] == "user" || m["role"] == "user" {
            break;
        }
        let parts = m["parts"]
            .as_array()
            .or_else(|| m["content"].as_array())
            .cloned()
            .unwrap_or_default();
        let words: Vec<&str> = parts
            .iter()
            .filter(|p| p["type"] == "text")
            .filter_map(|p| p["text"].as_str())
            .collect();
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
fn act(
    handle: &AppHandle<State>,
    client: &Client,
    model: &ModelRef,
    paths: &Paths,
    action: Action,
) {
    match action {
        Action::Search(q) => {
            let q = with_profile(q, &paths.load_profile());
            if q.companies.is_empty() && !q.use_sites {
                tell(handle, client, |s| {
                    s.chat_say(ChatMessage::assistant("Name a few companies, or say what kind of work you want, so I know where to look."));
                    finish(s);
                });
                return;
            }
            // One search at a time: "Find jobs" running too would add the same postings twice.
            let claimed = state::ask(handle, |s| !std::mem::replace(&mut s.finding, true));
            if claimed != Some(true) {
                tell(handle, client, |s| {
                    s.chat_say(ChatMessage::assistant(
                        "I am already looking for jobs. Ask again once that search has finished.",
                    ));
                    finish(s);
                });
                return;
            }
            let outcome = find::run_query(handle, client, model, paths, &q);
            let client = client.clone();
            handle.update(move |s, _| {
                s.finding = false;
                s.reload_found();
                if client.stopped() {
                    return;
                }
                let text = match (outcome.job_ids.len(), outcome.found) {
                    (0, _) if !outcome.leads.is_empty() => "I found links that need checking. Open a job and paste its description so I can check your fit.".to_owned(),
                    (0, 0) if !outcome.looked => "I could not look for new jobs this time, and none of your saved jobs match.".to_owned(),
                    (0, 0) => "I found no new jobs that fit, and none of your saved jobs match.".to_owned(),
                    (0, _) => "I found some jobs, but none could be checked against your CV. Try again in a moment.".to_owned(),
                    // Said plainly, so "best fit" never sits above a list that says "Not a fit".
                    (n, _) if !outcome.job_ids.iter().any(|id| fits(s, id)) => match n {
                        1 => "I found one job, but it is not a good fit for your CV.".to_owned(),
                        n => format!("I found {n} jobs, but none is a good fit for your CV. The closest is first."),
                    },
                    (1, _) => "Here is the best fit I found.".to_owned(),
                    (n, _) => format!("Here are the best {n} I found, best fit first."),
                };
                let job_ids = if outcome.job_ids.is_empty() { outcome.leads } else { outcome.job_ids };
                s.chat_say(ChatMessage { job_ids, notes: outcome.notes, ..ChatMessage::assistant(text) });
                finish(s);
            });
        }
        Action::CheckUrls(urls) => tell(handle, client, move |s| {
            check_urls(s, &urls);
            finish(s);
        }),
        Action::Prepare { job_id, direction } => tell(handle, client, move |s| {
            run_prepare(s, &job_id, direction);
            finish(s);
        }),
        Action::UpdateProfile(change) => tell(handle, client, move |s| {
            change_profile(s, &change);
            finish(s);
        }),
        Action::Apply(job_ids) => tell(handle, client, move |s| {
            propose_apply(s, job_ids);
            finish(s);
        }),
        Action::None => tell(handle, client, finish),
    }
}

/// Offers to apply to the jobs the assistant listed, and says which can't be applied to and why.
/// Starts nothing.
fn propose_apply(s: &mut State, listed: Vec<String>) {
    let jobs = s.paths.load_jobs();
    let (mut job_ids, mut notes) = (Vec::new(), Vec::new());
    for id in listed {
        let Some((job, _)) = jobs.iter().find(|(job, _)| job.id == id) else {
            notes.push("One of those jobs is not in your list any more.".to_owned());
            continue;
        };
        let name = match (job.title.as_str(), job.company.as_str()) {
            ("", _) => job.url.clone(),
            (title, "") => title.to_owned(),
            (title, company) => format!("{title} at {company}"),
        };
        if apply::already_sent(&s.paths, &id) {
            notes.push(format!("{name}: you already applied."));
        } else if !prepare::has_documents(&s.paths.job_dir(&id)) {
            notes.push(format!("{name}: prepare your CV and cover letter first."));
        } else if !apply::can_fill(s, job) || waits(s, &id) {
            notes.push(format!("{name}: already under way. Open it to carry on."));
        } else if job_ids.len() == MAX_APPLY {
            notes.push(format!(
                "{name}: left out. {MAX_APPLY} at a time is the most."
            ));
        } else {
            job_ids.push(id);
        }
    }
    s.reload_jobs();
    if !notes.is_empty() {
        s.chat_say(ChatMessage {
            notes,
            ..ChatMessage::assistant(match job_ids.is_empty() {
                true => "There is nothing here I can apply to now.",
                false => "I left some out.",
            })
        });
    }
    s.chat_apply = (!job_ids.is_empty()).then_some(Proposal {
        job_ids,
        started: false,
    });
}

/// Whether the job's application form waits for the person already: its site to confirm, or the
/// filled form to review.
fn waits(s: &State, job_id: &str) -> bool {
    let confirm = s
        .per_job
        .get(job_id)
        .is_some_and(|p| p.pending_form.is_some());
    confirm
        || s.jobs
            .iter()
            .any(|(job, _)| job.id == job_id && job.status == Status::Filled)
}

/// The person pressed the button under a list of jobs, as it read then: `job_ids`, and whether it
/// said the app will send the forms. Finds each job's form; every job still asks for its own site
/// to be confirmed before anything is filled.
pub fn apply_to_listed(s: &mut State, job_ids: &[String], auto_submit: bool) {
    let same = s.auto_submit == auto_submit;
    let Some(offer) = s.chat_apply.as_mut() else {
        return;
    };
    if offer.started || offer.job_ids != job_ids || !same {
        return;
    }
    offer.started = true;
    let mut problems: Vec<String> = Vec::new();
    s.error = None;
    for id in job_ids {
        // Its site is waiting to be confirmed, or its form to be reviewed: starting over loses that.
        if !waits(s, id) {
            apply::start_fill(s, id);
        }
        if let Some(e) = s.error.take()
            && !problems.contains(&e)
        {
            problems.push(e);
        }
    }
    if !problems.is_empty() {
        s.error = Some(problems.join(" "));
        // Nothing began, so the list can be tried again.
        if !job_ids.iter().any(|id| s.run_for(id).is_some()) {
            s.chat_apply.iter_mut().for_each(|p| p.started = false);
        }
    }
}

/// Where an application would go, as far as is known before its form is looked for.
pub fn destination(job: &store::Job) -> String {
    let address = match job.apply_url.trim() {
        "" => &job.url,
        url => url,
    };
    let host = url::Url::parse(address).ok().and_then(|u| {
        u.host_str()
            .map(|h| h.trim_start_matches("www.").to_owned())
    });
    match host {
        Some(host) if find::needs_source(address) => {
            format!("The employer's own site, to be found from {host}")
        }
        Some(host) => host,
        None => "No link to a form".into(),
    }
}

/// Whether the job's check found it worth a look at all.
fn fits(s: &State, job_id: &str) -> bool {
    s.jobs.iter().any(|(job, score)| {
        job.id == job_id && score.as_ref().is_some_and(|x| x.band() != "Not a fit")
    })
}

/// Fills what the search left open from the profile: the level and things to avoid.
fn with_profile(mut q: SearchQuery, profile: &store::Profile) -> SearchQuery {
    if q.roles.is_empty() && q.keywords.is_empty() {
        q.roles = profile.all_titles();
    }
    // A named job site is the place to look: the followed employers are not added to it. Nor to
    // missions, which say where to look themselves.
    if q.companies.is_empty() && q.sites.is_empty() && q.missions.is_empty() {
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

/// Adds each link like a pasted one and points the chat at the jobs. The Jobs bar's draft stays.
fn check_urls(s: &mut State, urls: &[String]) {
    let mut ids: Vec<String> = Vec::new();
    let mut notes = Vec::new();
    for url in urls {
        s.error = None;
        match state::add_job_url(s, url) {
            Ok(id) => {
                if !ids.contains(&id) {
                    ids.push(id);
                }
                // Kept, but its check could not start.
                notes.extend(s.error.take().map(|e| format!("{url}: {e}")));
            }
            Err(e) => notes.push(format!("{url}: {e}")),
        }
    }
    s.error = None;
    let text = match ids.len() {
        0 => "None of those links could be added.",
        1 => "Added. It shows here once it is checked.",
        _ => "Added. They show here once they are checked.",
    };
    s.chat_say(ChatMessage {
        job_ids: ids,
        notes,
        ..ChatMessage::assistant(text)
    });
}

fn run_prepare(s: &mut State, job_id: &str, direction: Option<String>) {
    let jobs = s.paths.load_jobs();
    let Some((job, score)) = jobs.iter().find(|(job, _)| job.id == job_id) else {
        s.chat_say(ChatMessage::assistant(
            "I could not find that job in your list. Open it from Jobs and press Prepare there.",
        ));
        return;
    };
    let say = |s: &mut State, text: &str| {
        s.chat_say(ChatMessage {
            job_ids: vec![job_id.to_owned()],
            ..ChatMessage::assistant(text)
        })
    };
    if !s.cv_saved() {
        return say(
            s,
            "Save your CV on the Profile screen first, then I can prepare this application.",
        );
    }
    let scored = !matches!(
        job.status,
        Status::New | Status::Found | Status::Unreadable | Status::Failed
    ) && score
        .as_ref()
        .is_some_and(|sc| sc.error.is_none() && sc.check().is_ok());
    if !scored {
        return say(
            s,
            "This job has not been checked against your CV yet. Open it and press Check this job first.",
        );
    }
    if s.run_for(job_id).is_some() {
        return say(
            s,
            "I am already working on this job. Open it to follow along.",
        );
    }
    s.error = None;
    prepare::start(s, job_id, direction);
    let notes: Vec<String> = s.error.take().into_iter().collect();
    let text = if notes.is_empty() && s.run_for(job_id).is_some() {
        "Preparing your CV and letter. Open the job to follow along."
    } else {
        "I could not start preparing this application."
    };
    s.chat_say(ChatMessage {
        job_ids: vec![job_id.to_owned()],
        notes,
        ..ChatMessage::assistant(text)
    });
}

/// Makes a change the person asked for, and shows it under the reply with a way to undo it.
fn change_profile(s: &mut State, change: &Change) {
    match profile::apply(s, change) {
        Ok(done) if done.is_empty() => {}
        Ok(change) => {
            let card = Some(Card {
                change,
                state: CardState::Done,
                ..Card::default()
            });
            match s.chat_messages.last_mut() {
                Some(m) if m.role == "assistant" && m.profile.is_none() => {
                    m.profile = card;
                    s.save_chat();
                }
                _ => s.chat_say(ChatMessage {
                    profile: card,
                    ..ChatMessage::assistant("")
                }),
            }
        }
        Err(e) => s.chat_say(ChatMessage {
            notes: vec![e],
            ..ChatMessage::assistant("Your profile could not be saved.")
        }),
    }
}

/// The person ticks or unticks one entry of a suggestion.
pub fn toggle_suggested(s: &mut State, message: usize, item: usize) {
    if let Some(card) = card(s, message) {
        match card.off.iter().position(|x| *x == item) {
            Some(at) => drop(card.off.remove(at)),
            None => card.off.push(item),
        }
    }
}

/// The person takes the ticked part of a suggestion.
pub fn accept_suggested(s: &mut State, message: usize) {
    let Some(Card {
        mut change, off, ..
    }) = card(s, message).cloned()
    else {
        return;
    };
    let (out, taken): (Vec<_>, Vec<_>) = std::mem::take(&mut change.items)
        .into_iter()
        .enumerate()
        .partition(|(n, _)| off.contains(n));
    change.items = taken.into_iter().map(|(_, item)| item).collect();
    if settle(s, message, &change, CardState::Done)
        && let Some(card) = card(s, message)
    {
        card.left_out = out.into_iter().map(|(_, item)| item).collect();
        s.save_chat();
    }
}

/// Takes back a change shown in the chat.
pub fn undo_change(s: &mut State, message: usize) {
    if let Some(change) = card(s, message).map(|c| c.change.undo()) {
        settle(s, message, &change, CardState::Undone);
    }
}

pub fn decline_suggested(s: &mut State, message: usize) {
    if let Some(card) = card(s, message) {
        card.state = CardState::Declined;
        s.save_chat();
    }
}

fn card(s: &mut State, message: usize) -> Option<&mut Card> {
    s.chat_messages.get_mut(message)?.profile.as_mut()
}

/// Makes a change from a card and leaves the card saying so. Whether it was made.
fn settle(s: &mut State, message: usize, change: &Change, state: CardState) -> bool {
    match profile::apply(s, change) {
        Ok(done) => {
            if let Some(card) = card(s, message) {
                // An undone card keeps saying what was undone.
                if state == CardState::Done {
                    card.change = done;
                    card.off.clear();
                }
                card.state = state;
            }
            s.save_chat();
            true
        }
        Err(e) => {
            s.error = Some(e);
            false
        }
    }
}

/// Keeps a chat at the top of the list, or lets it go back to its place.
pub fn pin_chat(s: &mut State, id: &str) {
    let saved = load(&s.paths, id).and_then(|mut chat| {
        chat.pinned = !chat.pinned;
        save(&s.paths, id, &chat).map(|()| chat.pinned)
    });
    match saved {
        Ok(pinned) => {
            for c in s.chats.iter_mut().filter(|c| c.id == id) {
                c.pinned = pinned;
            }
        }
        Err(e) => s.error = Some(format!("That chat could not be pinned. {e}")),
    }
}

/// Deletes a chat with its session. When it was the open one, the latest one left opens.
pub fn delete_chat(s: &mut State, id: &str) {
    s.deleting_chat = None;
    if !can_switch(s) {
        return;
    }
    let open = id == s.chat_id;
    let path = chat_path(&s.paths, id);
    if let Err(e) = std::fs::remove_file(&path)
        && path.exists()
    {
        s.error = Some(format!("The chat could not be deleted. {e}"));
        return;
    }
    let session = match open {
        true => s.chat_session.take(),
        false => {
            let entry = s.chats.iter().find(|c| c.id == id);
            entry.and_then(|c| c.session.clone())
        }
    };
    if let Some(session) = session {
        // One it asked late would show in the open chat.
        s.questions.retain(|q| q.session != session);
        if let Some(client) = s.client() {
            std::thread::spawn(move || {
                let _ = client.interrupt(&session);
                let _ = client.delete_session(&session);
            });
        }
    }
    s.chats.retain(|c| c.id != id);
    s.chat_drafts.remove(id);
    if !open {
        return;
    }
    let _ = std::fs::remove_file(s.paths.app_file("chat-action.json"));
    while let Some(id) = s.chats.first().map(|c| c.id.clone()) {
        match load(&s.paths, &id) {
            Ok(chat) => return show(s, id, chat),
            Err(e) => {
                eprintln!("A saved chat could not be read: {e}");
                s.chats.remove(0);
            }
        }
    }
    show(s, new_id(), ChatFile::default());
}

/// Where the Jobs bar sends what was typed.
#[derive(Debug, PartialEq)]
pub enum BarRoute {
    Link,
    Chat(String),
    Nothing,
}

/// A single job link is checked; anything else, a link with a question or several links too,
/// goes to the Assistant.
pub fn bar_route(text: &str) -> BarRoute {
    let t = text.trim();
    if t.is_empty() {
        BarRoute::Nothing
    } else if state::job_url(t).is_some() {
        BarRoute::Link
    } else {
        BarRoute::Chat(t.to_owned())
    }
}

/// Whether the assistant can take a message now: the engine is up, the person is signed in, and
/// it is not answering another.
pub fn ready(s: &State) -> bool {
    connected(s) && !s.chat_busy && files::attaching(s).is_empty()
}

/// Whether the assistant can take a message, if only by stopping the one it is on.
pub fn connected(s: &State) -> bool {
    matches!(s.phase, state::Phase::Ready) && s.signed_in()
}

/// The Jobs bar: a link is checked as before; anything else goes to the Assistant. When the
/// assistant cannot take it now, the words wait in its composer (or stay in the bar when the
/// composer holds a draft of its own) instead of being lost.
pub fn submit_bar(s: &mut State) {
    match bar_route(&s.url.text) {
        BarRoute::Link => state::add_job(s),
        BarRoute::Chat(text) => {
            s.screen = state::Screen::Assistant;
            if ready(s) {
                s.url = TextEdit::default();
                send(s, text);
            } else if s.chat_input.text.trim().is_empty() {
                s.url = TextEdit::default();
                s.chat_input = TextEdit::new(&text);
            }
        }
        BarRoute::Nothing => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_paths() -> Paths {
        let root = std::env::temp_dir().join(format!("jsa-chat-{}", uuid::Uuid::new_v4().simple()));
        let paths = Paths {
            data: root.join("data"),
            oc_config: root.join("oc/config"),
            oc_home: root.join("oc/home"),
            logins: root.join("deadbolt"),
            logs: root.join("logs"),
        };
        paths.ensure().unwrap();
        paths
    }

    #[test]
    fn a_search_without_roles_uses_every_title() {
        let profile = store::Profile {
            target_roles: vec!["Staff Nurse".into()],
            other_titles: vec!["Registered Nurse".into()],
            ..store::Profile::default()
        };
        let q = with_profile(SearchQuery::default(), &profile);
        assert_eq!(q.roles, ["Staff Nurse", "Registered Nurse"]);
    }

    #[test]
    fn followed_employers_join_only_a_search_that_says_nowhere() {
        let profile = store::Profile {
            companies: vec!["Stripe".into()],
            ..store::Profile::default()
        };
        let q = with_profile(SearchQuery::default(), &profile);
        assert_eq!(q.companies, ["Stripe"]);
        let missions = SearchQuery {
            missions: vec![find::Mission::default()],
            ..SearchQuery::default()
        };
        assert!(with_profile(missions, &profile).companies.is_empty());
    }

    #[test]
    fn picked_models_are_kept_as_recent() {
        let mut s = State::open(temp_paths(), None);
        let m = |id: &str| ModelRef::parse(id);
        s.model = Some(m("gpt-6.2-sol"));
        for id in [
            "openrouter/a",
            "opencode-go/b",
            "gpt-6.2-sol",
            "openrouter/a",
            "opencode/c",
        ] {
            set_model(&mut s, &m(id));
        }
        // The latest first, never the one in use, at most three.
        assert_eq!(
            s.recent_models,
            [m("openrouter/a"), m("gpt-6.2-sol"), m("opencode-go/b")]
        );
        assert_eq!(
            recent_models(&s.paths),
            s.recent_models,
            "kept in settings.json"
        );
        assert_eq!(saved_model(&s.paths), Some(m("opencode/c")));
    }

    #[test]
    fn the_theme_and_the_model_keep_each_other() {
        let mut s = State::open(temp_paths(), None);
        assert_eq!(s.theme, Theme::System);
        set_theme(&mut s, Theme::Dark);
        set_model(&mut s, &ModelRef::parse("opencode/c"));
        assert_eq!(saved_theme(&s.paths), Theme::Dark);
        set_theme(&mut s, Theme::Light);
        assert_eq!(saved_theme(&s.paths), Theme::Light);
        assert_eq!(saved_model(&s.paths), Some(ModelRef::parse("opencode/c")));
        std::fs::write(s.paths.app_file("settings.json"), r#"{"theme":"sepia"}"#).unwrap();
        assert_eq!(saved_theme(&s.paths), Theme::System);
    }

    #[test]
    fn parses_search() {
        let file = r#"{"reply":"Looking now.","action":{"kind":"search","limit":50,"keywords":["SQL"],"roles":["Data Analyst"],"locations":["London"],"companies":["Monzo","Wise"],"seniority":"junior","avoid":["sales"],"instructions":"Full time only.","use_sites":false}}"#;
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
                instructions: "Full time only.".into(),
                use_sites: false,
                sites: Vec::new(),
                missions: Vec::new(),
            })
        );
        let (_, action) = parse_action(
            Some(r#"{"reply":"x","action":{"kind":"search","limit":0}}"#),
            "",
        );
        let Action::Search(q) = action else { panic!() };
        assert_eq!((q.limit, q.use_sites), (1, true));
        let (_, action) = parse_action(
            Some(
                r#"{"reply":"x","action":{"kind":"search","sites":["Indeed","glassdoor.com","127.0.0.1"],"use_sites":false}}"#,
            ),
            "",
        );
        let Action::Search(q) = action else { panic!() };
        assert_eq!(q.sites, ["indeed", "glassdoor.com"]);
        assert!(q.use_sites);
        let (_, action) = parse_action(Some(r#"{"reply":"x","action":{"kind":"search"}}"#), "");
        let Action::Search(q) = action else { panic!() };
        assert_eq!(q.limit, 10);
        // "Any level" is kept; a level left out comes from the profile.
        let profile = store::Profile {
            seniority: "junior".into(),
            ..store::Profile::default()
        };
        assert_eq!(with_profile(q, &profile).seniority, "junior");
        let (_, action) = parse_action(
            Some(r#"{"reply":"x","action":{"kind":"search","seniority":""}}"#),
            "",
        );
        let Action::Search(q) = action else { panic!() };
        assert_eq!(with_profile(q, &profile).seniority, "any");
        // Missions are searched even when the search says not to use sites; one without a brief is dropped.
        let (_, action) = parse_action(
            Some(
                r#"{"reply":"x","action":{"kind":"search","use_sites":false,"missions":[{"brief":"Find employers that sponsor visas and read their careers pages.","sites":["Google","192.168.1.1"]},{"sites":["indeed"]},{"brief":"LinkedIn, remote only.","sites":["linkedin.com"]}]}}"#,
            ),
            "",
        );
        let Action::Search(q) = action else { panic!() };
        assert!(q.use_sites);
        assert_eq!(
            q.missions,
            [
                find::Mission {
                    brief: "Find employers that sponsor visas and read their careers pages.".into(),
                    sites: vec!["google".into()],
                },
                find::Mission {
                    brief: "LinkedIn, remote only.".into(),
                    sites: vec!["linkedin".into()],
                },
            ]
        );
    }

    #[test]
    fn parses_other_actions() {
        let (_, a) = parse_action(
            Some(
                r#"{"reply":"ok","action":{"kind":"check_urls","urls":["https://a.example/1","not a link"," http://b.example/2 "]}}"#,
            ),
            "",
        );
        assert_eq!(
            a,
            Action::CheckUrls(vec![
                "https://a.example/1".into(),
                "http://b.example/2".into()
            ])
        );
        let (_, a) = parse_action(
            Some(
                r#"{"reply":"ok","action":{"kind":"prepare","job_id":"Monzo-Analyst-a1b2","direction":null}}"#,
            ),
            "",
        );
        assert_eq!(
            a,
            Action::Prepare {
                job_id: "Monzo-Analyst-a1b2".into(),
                direction: None
            }
        );
        let (_, a) = parse_action(
            Some(
                r#"{"reply":"ok","action":{"kind":"prepare","job_id":"X","direction":"Lead with teaching"}}"#,
            ),
            "",
        );
        assert_eq!(
            a,
            Action::Prepare {
                job_id: "X".into(),
                direction: Some("Lead with teaching".into())
            }
        );
        let (_, a) = parse_action(
            Some(
                r#"{"reply":"ok","action":{"kind":"update_profile","add_roles":[],"add_locations":["Manchester"],"add_companies":["Monzo"],"add_avoid":[],"seniority":null}}"#,
            ),
            "",
        );
        let Action::UpdateProfile(change) = a else {
            panic!("{a:?}")
        };
        assert_eq!(
            change
                .items
                .iter()
                .map(|i| (i.list.name(), i.value.as_str(), i.remove))
                .collect::<Vec<_>>(),
            [
                ("Where", "Manchester", false),
                ("Employers to follow", "Monzo", false)
            ]
        );
        assert_eq!(change.level, None);
        let (reply, a) = parse_action(
            Some(r#"{"reply":"Your best fit is Moniepoint.","action":{"kind":"none"}}"#),
            "",
        );
        assert_eq!(
            (reply.as_str(), a),
            ("Your best fit is Moniepoint.", Action::None)
        );
    }

    #[test]
    fn falls_back_on_bad_files() {
        assert_eq!(
            parse_action(None, "Hello there"),
            ("Hello there".into(), Action::None)
        );
        assert_eq!(
            parse_action(Some("{not json"), "Said this"),
            ("Said this".into(), Action::None)
        );
        assert_eq!(
            parse_action(Some(r#"{"action":{"kind":"none"}}"#), "Words"),
            ("Words".into(), Action::None)
        );
        let (reply, a) = parse_action(Some(r#"{"reply":"ok","action":{"kind":"prepare"}}"#), "");
        assert_eq!((reply.as_str(), a), ("ok", Action::None));
        let (reply, _) = parse_action(None, "  ");
        assert!(!reply.is_empty());
    }

    #[test]
    fn chat_file_round_trip() {
        let paths = temp_paths();
        let chat = ChatFile {
            title: Some("Data analyst roles".into()),
            updated: 5,
            pinned: true,
            session_id: Some("ses_1".into()),
            messages: vec![
                ChatMessage::user("Find jobs"),
                ChatMessage {
                    job_ids: vec!["A-1".into()],
                    notes: vec!["n".into()],
                    ..ChatMessage::assistant("Here")
                },
            ],
        };
        save(&paths, "a", &chat).unwrap();
        assert_eq!(load(&paths, "a").unwrap(), chat);

        let mut s = State::open(paths.clone(), None);
        assert_eq!(
            (&s.chat_session, &s.chat_messages),
            (&chat.session_id, &chat.messages)
        );
        std::fs::write(paths.app_file("chat-action.json"), "{}").unwrap();
        let open = s.chat_id.clone();
        delete_chat(&mut s, &open);
        assert!(s.chat_messages.is_empty() && s.chat_session.is_none() && s.chats.is_empty());
        assert!(!chat_path(&paths, "a").exists() && !paths.app_file("chat-action.json").exists());
    }

    /// The chat from before there were several is kept, and leaves the folder the agents read.
    #[test]
    fn the_old_chat_is_kept_out_of_the_agents_reach() {
        let paths = temp_paths();
        let old = paths.app_file("chat.json");
        let text = r#"{"session_id":"ses_old","messages":[{"role":"user","text":"Find jobs"}]}"#;
        std::fs::write(&old, text).unwrap();
        for _ in 0..2 {
            let s = State::open(paths.clone(), None);
            assert_eq!(s.chat_session.as_deref(), Some("ses_old"));
            assert_eq!(s.chat_messages, [ChatMessage::user("Find jobs")]);
            assert_eq!((s.chats.len(), s.chats[0].title.as_str()), (1, "Find jobs"));
            assert!(s.chats[0].updated > 0);
            assert!(!old.exists());
        }
        assert!(!paths.chats().starts_with(&paths.data));
        // One that can't be read is moved as it is, not lost.
        std::fs::write(&old, "{half").unwrap();
        assert_eq!(State::open(paths.clone(), None).chats.len(), 1);
        let kept = std::fs::read_to_string(paths.chats().join("chat.json.unreadable")).unwrap();
        assert!(kept == "{half" && !old.exists());
        std::fs::write(&old, text.replace("Find jobs", "Different chat")).unwrap();
        assert_eq!(State::open(paths, None).chats.len(), 2);
    }

    /// A chat goes by its first message, with "…" where a very long one is cut.
    #[test]
    fn a_chat_is_called_by_its_first_message() {
        let named = |text: &str| title(None, &[ChatMessage::user(text)]);
        assert_eq!(title(None, &[]), "New chat");
        assert_eq!(named("\n Find care work \nin Leeds"), "Find care work");
        assert_eq!(named(&"é".repeat(160)), "é".repeat(160));
        assert_eq!(named(&"é".repeat(161)), format!("{}…", "é".repeat(159)));
    }

    /// The assistant's short name for a chat takes its place, is kept, and is told to the next turn.
    #[test]
    fn the_assistant_names_a_chat() {
        let given = |title: &str| short_title(Some(&json!({ "title": title }).to_string()));
        assert_eq!(
            given(" \"Data analyst\n roles.\" ").unwrap(),
            "Data analyst roles"
        );
        let long = "Remote data analyst and reporting analyst jobs in Lagos";
        assert_eq!(given(long).unwrap(), "Remote data analyst and reporting");
        assert_eq!(given(&"é".repeat(90)).unwrap(), "é".repeat(40));
        assert_eq!(given(" . "), None);
        assert_eq!(short_title(Some(r#"{"reply":"Hi","title":null}"#)), None);
        assert_eq!(short_title(Some("{half")), None);

        let mut s = State::open(temp_paths(), None);
        s.chat_say(ChatMessage::user("Find me data analyst jobs near Lagos"));
        let context = |s: &State| {
            write_context(&s.paths, &s.chat_id).unwrap();
            read_json::<Value>(&s.paths.app_file("chat-context.json")).unwrap()["chat_title"]
                .clone()
        };
        assert_eq!(context(&s), Value::Null);
        s.chat_title = given("Data analyst roles");
        s.chat_say(ChatMessage::assistant("Looking."));
        assert_eq!(s.chats[0].title, "Data analyst roles");
        assert_eq!(context(&s), "Data analyst roles");
        new_chat(&mut s);
        assert_eq!(s.chat_title, None);
        let s = State::open(s.paths.clone(), None);
        assert_eq!(s.chat_title.as_deref(), Some("Data analyst roles"));
    }

    /// Each chat keeps its own messages, session, draft and documents, also after a restart.
    #[test]
    fn chats_are_kept_apart() {
        let paths = temp_paths();
        let mut s = State::open(paths.clone(), None);
        s.chat_session = Some("ses_a".into());
        s.chat_say(ChatMessage::user("First"));
        let a = s.chat_id.clone();
        s.chat_input = TextEdit::new("draft a");
        s.chat_files = vec!["A.pdf".into()];
        s.chat_copied = Some(0);

        new_chat(&mut s);
        assert!(s.chat_messages.is_empty() && s.chat_session.is_none());
        assert!(s.chat_input.text.is_empty() && s.chat_files.is_empty());
        assert_eq!((s.chats.len(), s.chat_copied), (1, None));
        // A chat with only a draft is not listed; "New chat" goes back to it.
        s.chat_input = TextEdit::new("draft b");
        let b = s.chat_id.clone();
        open_chat(&mut s, &a);
        assert_eq!(s.chat_messages[0].text, "First");
        assert_eq!(s.chat_session.as_deref(), Some("ses_a"));
        assert_eq!((s.chat_input.text.as_str(), s.chats.len()), ("draft a", 1));
        assert_eq!(s.chat_files, ["A.pdf"]);
        new_chat(&mut s);
        assert_eq!((&s.chat_id, s.chat_input.text.as_str()), (&b, "draft b"));

        s.chat_session = Some("ses_b".into());
        s.chat_say(ChatMessage::user("Second"));
        assert_eq!(load(&paths, &a).unwrap().messages.len(), 1);
        // A late question from another chat does not take this one's composer.
        let question = |session: &str| state::Question {
            session: session.into(),
            form: session.into(),
            fields: Vec::new(),
            at: 0,
        };
        s.questions = vec![question("ses_a")];
        assert!(s.chat_question().is_none());
        s.questions.push(question("ses_b"));
        assert_eq!(s.chat_question().unwrap().session, "ses_b");

        let mut s = State::open(paths.clone(), None);
        assert_eq!((&s.chat_id, s.chats.len()), (&b, 2), "the latest is open");
        let open = s.chat_id.clone();
        delete_chat(&mut s, &open);
        assert_eq!((&s.chat_id, s.chats.len()), (&a, 1));
        assert!(chat_path(&paths, &a).exists() && !chat_path(&paths, &b).exists());
    }

    /// A pinned chat stays pinned as its messages come, also after a restart, and the latest chat
    /// still opens first. Deleting one that is not open leaves the open one alone.
    #[test]
    fn chats_are_pinned_and_deleted_while_closed() {
        let paths = temp_paths();
        let mut s = State::open(paths.clone(), None);
        s.chat_session = Some("ses_a".into());
        s.chat_say(ChatMessage::user("First"));
        let a = s.chat_id.clone();
        pin_chat(&mut s, &a);
        s.chat_say(ChatMessage::assistant("Hello"));
        s.chat_input = TextEdit::new("draft a");
        new_chat(&mut s);
        s.chat_say(ChatMessage::user("Second"));
        let b = s.chat_id.clone();

        let mut s = State::open(paths.clone(), None);
        assert_eq!(s.chat_id, b, "the latest, not the pinned one");
        let pinned = |s: &State| s.chats.iter().map(|c| c.pinned).collect::<Vec<_>>();
        assert_eq!(pinned(&s), [false, true]);
        let before = s.chats[1].updated;
        pin_chat(&mut s, &a);
        assert_eq!((pinned(&s), s.chats[1].updated), (vec![false; 2], before));

        s.questions = vec![state::Question {
            session: "ses_a".into(),
            form: "f".into(),
            fields: Vec::new(),
            at: 0,
        }];
        delete_chat(&mut s, &a);
        assert_eq!((&s.chat_id, s.chats.len()), (&b, 1));
        assert_eq!(s.chat_messages, [ChatMessage::user("Second")]);
        assert!(s.questions.is_empty() && !chat_path(&paths, &a).exists());
    }

    #[test]
    fn times_are_short() {
        let now = 1_797_800_000_000;
        let ago = |minutes: u64| ago(now - minutes * 60_000, now);
        assert_eq!([ago(0), ago(2), ago(59)], ["now", "2m", "59m"]);
        assert_eq!([ago(60), ago(1_439)], ["1h", "23h"]);
        assert_eq!([ago(1_440), ago(43_199)], ["1d", "29d"]);
        assert_eq!(ago(43_200), day(now - 43_200 * 60_000));
        // The clock went back.
        assert_eq!(super::ago(now + 5_000, now), "now");
    }

    /// Opening another chat waits for this one's turn and documents, not for applications.
    #[test]
    fn only_the_chats_own_work_holds_it_open() {
        let mut s = State::open(temp_paths(), None);
        s.phase = state::Phase::Ready;
        s.connected = vec!["openai".into()];
        s.chat_say(ChatMessage::user("First"));
        let a = s.chat_id.clone();
        s.per_job_mut("job").run = Some(state::Run::new("Filling the form"));
        assert!(ready(&s));
        new_chat(&mut s);
        s.chat_say(ChatMessage::user("Second"));
        let b = s.chat_id.clone();
        assert_ne!(a, b);

        s.chat_busy = true;
        open_chat(&mut s, &a);
        new_chat(&mut s);
        let open = s.chat_id.clone();
        delete_chat(&mut s, &open);
        s.chat_busy = false;
        s.files_reading = vec!["CV.pdf".into()];
        open_chat(&mut s, &a);
        assert_eq!((&s.chat_id, s.chats.len()), (&b, 2));
        s.files_reading.clear();
        open_chat(&mut s, &a);
        assert_eq!(s.chat_id, a);
    }

    /// What was turned down in one chat is not told to another, and a renamed job is followed in
    /// all of them.
    #[test]
    fn closed_chats_stay_private_and_follow_renamed_jobs() {
        let mut s = State::open(temp_paths(), None);
        s.chat_say(ChatMessage {
            job_ids: vec!["old".into()],
            profile: Some(Card {
                change: Change::from_value(&json!({ "add_companies": ["Monzo"] })),
                state: CardState::Declined,
                ..Card::default()
            }),
            ..ChatMessage::assistant("Here")
        });
        let a = s.chat_id.clone();
        new_chat(&mut s);
        s.chat_say(ChatMessage::user("Second"));
        let declined = |s: &State| {
            write_context(&s.paths, &s.chat_id).unwrap();
            let v: Value = read_json(&s.paths.app_file("chat-context.json")).unwrap();
            v["declined"].as_array().unwrap().len()
        };
        assert_eq!(declined(&s), 0);
        s.chat_renamed("old", "new");
        open_chat(&mut s, &a);
        assert_eq!(s.chat_messages[0].job_ids, ["new"]);
        assert_eq!(declined(&s), 1);
    }

    #[test]
    fn jobs_bar_routes() {
        assert_eq!(bar_route("https://jobs.example/1"), BarRoute::Link);
        assert_eq!(bar_route("  http://jobs.example/1 "), BarRoute::Link);
        assert_eq!(bar_route("HTTPS://jobs.example/1"), BarRoute::Link);
        assert_eq!(
            bar_route("Find 10 remote data analyst jobs in London"),
            BarRoute::Chat("Find 10 remote data analyst jobs in London".into())
        );
        assert_eq!(bar_route("   "), BarRoute::Nothing);
        // A link with a question, or several links, is for the assistant.
        assert_eq!(
            bar_route("https://jobs.example/1 is this a good fit?"),
            BarRoute::Chat("https://jobs.example/1 is this a good fit?".into())
        );
        assert_eq!(
            bar_route("https://jobs.example/1\nhttps://jobs.example/2"),
            BarRoute::Chat("https://jobs.example/1\nhttps://jobs.example/2".into())
        );
        assert_eq!(bar_route("https://"), BarRoute::Chat("https://".into()));

        let paths = temp_paths();
        let mut s = State::open(paths.clone(), None);
        s.screen = state::Screen::Jobs;
        s.url = TextEdit::new("https://job-boards.greenhouse.io/example/jobs/1");
        submit_bar(&mut s);
        assert_eq!(s.screen, state::Screen::Jobs);
        assert!(s.chat_messages.is_empty());
        assert_eq!(paths.load_jobs().len(), 1);
        assert!(s.url.text.is_empty());
    }

    #[test]
    fn jobs_bar_keeps_words_when_the_assistant_cannot_answer() {
        let paths = temp_paths();
        // Not signed in: the words wait in the composer and nothing is written to the chat.
        let mut s = State::open(paths.clone(), None);
        s.url = TextEdit::new("Find remote roles in London");
        submit_bar(&mut s);
        assert_eq!(s.screen, state::Screen::Assistant);
        assert!(s.url.text.is_empty());
        assert_eq!(s.chat_input.text, "Find remote roles in London");
        assert!(s.chat_messages.is_empty() && s.chats.is_empty() && list(&paths).is_empty());

        // Busy, with a draft in the composer: the words stay in the bar.
        s.phase = state::Phase::Ready;
        s.connected = vec!["openai".into()];
        s.chat_busy = true;
        s.screen = state::Screen::Jobs;
        s.url = TextEdit::new("And in Leeds?");
        submit_bar(&mut s);
        assert_eq!(s.screen, state::Screen::Assistant);
        assert_eq!(
            (s.url.text.as_str(), s.chat_input.text.as_str()),
            ("And in Leeds?", "Find remote roles in London")
        );
        assert!(s.chat_messages.is_empty());
    }

    #[test]
    fn check_urls_are_safe_single_and_few() {
        let list = |urls: &[&str]| check_list(urls.iter().map(|u| u.to_string()).collect());
        assert_eq!(
            list(&[
                "HTTPS://a.example/1",
                "ftp://a.example/2",
                "https://a.example/1 two",
                "javascript:alert(1)",
                "https://"
            ]),
            vec!["HTTPS://a.example/1"]
        );
        for local in [
            "http://localhost:8080/x",
            "http://app.localhost/x",
            "http://127.0.0.1/x",
            "http://127.9.9.9/x",
            "http://[::1]/x",
            "http://169.254.169.254/latest",
            "http://10.1.2.3/x",
            "http://192.168.0.1/x",
            "http://172.16.0.1/x",
            "http://172.31.255.255/x",
            "http://0.0.0.0/x",
            "http://[::ffff:127.0.0.1]/x",
            "http://[fe80::1]/x",
        ] {
            assert!(list(&[local]).is_empty(), "{local}");
        }
        assert_eq!(list(&["http://172.32.0.1/x"]).len(), 1, "public");
        // The same posting twice, once with tracking, is added once.
        assert_eq!(
            list(&[
                "https://jobs.example/1",
                "https://jobs.example/1?utm_source=x",
                "https://jobs.example/1"
            ]),
            vec!["https://jobs.example/1"]
        );
        let many: Vec<String> = (0..30)
            .map(|i| format!("https://jobs.example/{i}"))
            .collect();
        assert_eq!(check_list(many).len(), MAX_URLS);

        // Two links to one job point the chat at it once, and the bar's draft stays.
        let paths = temp_paths();
        let mut s = State::open(paths.clone(), None);
        s.url = TextEdit::new("my draft");
        check_urls(
            &mut s,
            &[
                "https://jobs.example/1".into(),
                "https://jobs.example/1?utm_source=x".into(),
            ],
        );
        assert_eq!(s.url.text, "my draft");
        assert_eq!(paths.load_jobs().len(), 1);
        assert_eq!(s.chat_messages.last().unwrap().job_ids.len(), 1);
    }

    #[test]
    fn a_turn_without_a_usable_file_falls_back_to_the_words() {
        assert!(!usable_action(None));
        assert!(!usable_action(Some("{not json")));
        assert!(!usable_action(Some(
            r#"{"reply":"  ","action":{"kind":"none"}}"#
        )));
        assert!(usable_action(Some(
            r#"{"reply":"Hi","action":{"kind":"none"}}"#
        )));
        assert!(usable_action(Some(
            r#"{"action":{"kind":"check_urls","urls":["https://a.example/1"]}}"#
        )));
    }

    #[test]
    fn prepare_waits_for_a_cv_and_a_score() {
        let paths = temp_paths();
        let mut s = State::open(paths.clone(), None);
        let job = store::Job {
            id: "Acme-Analyst-1a2b".into(),
            status: Status::Found,
            ..store::Job::default()
        };
        paths.save_job(&job).unwrap();
        run_prepare(&mut s, &job.id, None);
        assert!(
            s.chat_messages.last().unwrap().text.contains("CV"),
            "{:?}",
            s.chat_messages
        );
        s.saved.cv = "My CV".into();
        run_prepare(&mut s, &job.id, None);
        assert!(
            s.chat_messages
                .last()
                .unwrap()
                .text
                .contains("not been checked")
        );
        paths
            .update_job(&job.id, |j| j.status = Status::Scored)
            .unwrap();
        let score = store::Score {
            title: "Analyst".into(),
            summary: "Good".into(),
            score: 4.0,
            ..store::Score::default()
        };
        write_json(&paths.job_dir(&job.id).join("score.json"), &score).unwrap();
        s.per_job_mut(&job.id).run = Some(state::Run::new("Working"));
        run_prepare(&mut s, &job.id, None);
        assert!(
            s.chat_messages
                .last()
                .unwrap()
                .text
                .contains("already working")
        );
        s.per_job.clear();
        // No engine in tests: it says it could not start, with why.
        run_prepare(&mut s, &job.id, None);
        let last = s.chat_messages.last().unwrap();
        assert!(
            last.text.contains("could not start") && !last.notes.is_empty(),
            "{last:?}"
        );
    }

    #[test]
    fn a_saved_model_survives_signing_in_again() {
        let paths = temp_paths();
        let (a, b) = (
            ModelRef::new("openai", "gpt-a"),
            ModelRef::new("openrouter", "deepseek/deepseek-v4-pro"),
        );
        let models = vec![(a.clone(), "A".to_owned()), (b.clone(), "B".to_owned())];
        assert_eq!(pick_model(&paths, &models, a.clone()), a);
        write_json(
            &paths.app_file("settings.json"),
            &json!({ "provider": "openrouter", "model": "deepseek/deepseek-v4-pro" }),
        )
        .unwrap();
        if std::env::var_os("JSA_MODEL").is_none() {
            assert_eq!(pick_model(&paths, &models, a.clone()), b);
            assert_eq!(
                pick_model(&paths, &[], a.clone()),
                b,
                "the list could not be read yet"
            );
            assert_eq!(
                pick_model(&paths, &models[..1], a.clone()),
                a,
                "no longer offered"
            );
        }
    }

    #[test]
    fn settings_from_before_providers_mean_chatgpt() {
        let paths = temp_paths();
        write_json(
            &paths.app_file("settings.json"),
            &json!({ "model": "gpt-b" }),
        )
        .unwrap();
        assert_eq!(saved_model(&paths), Some(ModelRef::new("openai", "gpt-b")));
    }

    #[test]
    fn a_saved_older_version_moves_to_the_newest() {
        let paths = temp_paths();
        let m = |id: &str| ModelRef::parse(id);
        let models: Vec<_> = [
            "opencode/glm-5.3",
            "opencode-go/glm-5.3-fast",
            "opencode-go/glm-5.4",
            "gpt-6.2-sol",
        ]
        .map(|id| (m(id), id.to_owned()))
        .to_vec();
        let default = m("gpt-6.2-sol");
        let save = |provider: &str, model: &str| {
            write_json(
                &paths.app_file("settings.json"),
                &json!({ "provider": provider, "model": model }),
            )
            .unwrap();
        };
        if std::env::var_os("JSA_MODEL").is_none() {
            save("opencode-go", "glm-5.3");
            assert_eq!(
                pick_model(&paths, &models, default.clone()),
                m("opencode-go/glm-5.4"),
                "the same model on the same provider, not its Fast one"
            );
            save("opencode-go", "qwen3.8-max");
            assert_eq!(
                pick_model(&paths, &models, default.clone()),
                default,
                "nothing like it is offered"
            );
        }
    }

    #[test]
    fn model_ids_read_as_names() {
        assert_eq!(readable("gpt-6.1-terra"), "GPT-6.1 Terra");
        assert_eq!(readable("gpt-6.2-sol-fast"), "GPT-6.2 Sol Fast");
        assert_eq!(readable("deepseek/deepseek-v4-pro"), "DeepSeek V4 Pro");
        assert_eq!(readable("kimi-k3.1-pro"), "Kimi K3.1 Pro");
    }

    #[test]
    fn picking_a_model_sticks() {
        let paths = temp_paths();
        let mut s = State::open(paths.clone(), None);
        let (a, b) = (
            ModelRef::new("openai", "gpt-a"),
            ModelRef::new("opencode-go", "kimi-k2"),
        );
        s.models = vec![(a.clone(), "GPT A".into()), (b.clone(), "Kimi K2".into())];
        s.model = Some(a);
        s.model_menu = true;
        assert_eq!(model_name(&s), "GPT A");
        set_model(&mut s, &b);
        assert_eq!(
            (s.model.as_ref(), s.model_menu, model_name(&s).as_str()),
            (Some(&b), false, "Kimi K2")
        );
        let saved: Value = serde_json::from_str(
            &std::fs::read_to_string(paths.app_file("settings.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            (saved["provider"].as_str(), saved["model"].as_str()),
            (Some("opencode-go"), Some("kimi-k2"))
        );
        assert_eq!(saved_model(&paths), Some(b));
    }

    /// A suggestion changes nothing until the person takes it, and only what they left ticked.
    #[test]
    fn a_suggestion_waits_for_the_person() {
        let mut s = State::open(temp_paths(), None);
        let file = r#"{"reply":"These hire for your role.","suggest":{"add_companies":["Monzo","Wise","Kuda"]},"action":{"kind":"none"}}"#;
        let change = suggested(Some(file)).unwrap();
        s.chat_say(ChatMessage {
            profile: Some(Card {
                change,
                ..Card::default()
            }),
            ..ChatMessage::assistant("These hire for your role.")
        });
        assert!(s.paths.load_profile().companies.is_empty());
        toggle_suggested(&mut s, 0, 1);
        accept_suggested(&mut s, 0);
        assert_eq!(s.paths.load_profile().companies, ["Monzo", "Kuda"]);
        undo_change(&mut s, 0);
        assert!(s.paths.load_profile().companies.is_empty());
        assert_eq!(
            load(&s.paths, &s.chat_id).unwrap().messages,
            s.chat_messages,
            "kept in the chat's file"
        );
        // What they left unticked is turned down as much as a whole card is.
        write_context(&s.paths, &s.chat_id).unwrap();
        let context: Value = read_json(&s.paths.app_file("chat-context.json")).unwrap();
        assert_eq!(
            context["declined"],
            json!([{ "list": "companies", "value": "Wise" }])
        );

        s.chat_messages[0].profile.as_mut().unwrap().state = CardState::Asked;
        decline_suggested(&mut s, 0);
        write_context(&s.paths, &s.chat_id).unwrap();
        let context: Value = read_json(&s.paths.app_file("chat-context.json")).unwrap();
        assert_eq!(
            context["declined"][0],
            json!({ "list": "companies", "value": "Monzo" })
        );
    }

    /// Forgetting an answer in the chat closes its editor on the Profile, and its id is not given
    /// to the next answer: saving the old edit would have overwritten that one.
    #[test]
    fn a_forgotten_answer_is_gone_everywhere() {
        let mut s = State::open(temp_paths(), None);
        let id = s.paths.add_answer("First aid?", "Yes", None).unwrap();
        let id = id.unwrap();
        s.answer_edit = Some((id.clone(), TextEdit::new("Yes, level 3")));
        forget(&mut s, &id);
        assert!(s.answer_edit.is_none() && s.answers.is_empty());
        let next = s.paths.add_answer("SQL?", "Two years", None).unwrap();
        assert_ne!(next.unwrap(), id);
        assert!(s.paths.change_answer(&id, Some("Yes, level 3")).is_err());
        assert_eq!(s.paths.load_answers()[0].answer, "Two years");
    }

    #[test]
    fn custom_search_links_keep_filters() {
        let link = "https://jobs.example.org/Search?city=Leeds&role=RN";
        assert_eq!(
            named_sites(&json!([
                link,
                link,
                "https://127.0.0.1/jobs",
                "https://office.local/jobs",
                "https://user:pass@jobs.example.org",
                "Indeed"
            ])),
            [link, "indeed"]
        );
    }

    #[test]
    fn a_search_shows_a_few_steps() {
        let mut s = State::open(temp_paths(), None);
        for words in [
            "Looking at jobs at Monzo and Wise",
            "Looking at jobs at Kuda",
            "Reading Kuda's Data Analyst posting",
            "Reading postings for your keywords (2 of 9)",
            "Looking on Jobberman and Reed in your browser.",
            "Checking jobs 1 to 3 of 8 against your CV",
            "Checking jobs 4 to 6 of 8 against your CV",
        ] {
            step(&mut s, words.into());
        }
        assert_eq!(s.chat_steps.len(), 4, "{:?}", s.chat_steps);
        assert_eq!(s.chat_progress, "Checking jobs 4 to 6 of 8 against your CV");
        let done: Vec<String> = s.chat_steps.iter().map(|x| step_done(x)).collect();
        assert_eq!(
            done,
            [
                "Looked at employers' own job boards",
                "Read the postings",
                "Looked on Jobberman and Reed in your browser",
                "Checked them against your CV"
            ]
        );
    }

    /// A stopped turn is tried again in its place, with its files, and a draft being typed stays.
    #[test]
    fn a_stopped_turn_can_be_tried_again() {
        let mut s = State::open(temp_paths(), None);
        s.phase = state::Phase::Ready;
        s.connected = vec!["openai".into()];
        s.chat_messages = vec![
            ChatMessage::user("Hello"),
            ChatMessage::assistant("Hi."),
            ChatMessage {
                files: vec!["CV.pdf".into()],
                ..ChatMessage::user("Read this")
            },
            ChatMessage {
                again: true,
                ..ChatMessage::assistant("Stopped.")
            },
        ];
        s.chat_input = TextEdit::new("a draft");
        try_again(&mut s);
        let said: Vec<&str> = s.chat_messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(said[..3], ["Hello", "Hi.", "Read this"]);
        assert_eq!(s.chat_messages[2].files, ["CV.pdf"]);
        assert!(!said.contains(&"Stopped."));
        assert_eq!(
            (s.chat_input.text.as_str(), s.chat_files.len()),
            ("a draft", 0)
        );
    }

    /// The assistant only lists jobs to apply to: the person's press on that very list starts
    /// them, and another message or chat takes the list away.
    #[test]
    fn applying_from_the_chat_waits_for_the_person() {
        let (_, action) = parse_action(
            Some(
                r#"{"reply":"Press the button.","action":{"kind":"apply","job_ids":["a","b","a","bare","sent","gone"]}}"#,
            ),
            "",
        );
        let Action::Apply(ids) = action else {
            panic!("{action:?}")
        };
        assert_eq!(ids, ["a", "b", "bare", "sent", "gone"]);
        let none = r#"{"reply":"x","action":{"kind":"apply","job_ids":[]}}"#;
        assert_eq!(parse_action(Some(none), "").1, Action::None);

        let paths = temp_paths();
        for id in ["a", "b", "bare", "sent"] {
            let job = store::Job {
                id: id.into(),
                company: "Acme".into(),
                url: "https://www.acme.example/jobs/1".into(),
                status: match id {
                    "sent" => Status::Applied,
                    _ => Status::Ready,
                },
                ..store::Job::default()
            };
            paths.save_job(&job).unwrap();
            if id != "bare" {
                for file in ["cv.json", "letter.json", "cv.pdf", "letter.pdf"] {
                    std::fs::write(paths.job_dir(id).join(file), "{}").unwrap();
                }
            }
        }
        let mut s = State::open(paths, None);
        let offer = |s: &mut State| {
            propose_apply(s, ids.clone());
            assert_eq!(s.chat_apply.as_ref().unwrap().job_ids, ["a", "b"]);
        };
        offer(&mut s);
        assert_eq!(s.chat_messages.last().unwrap().notes.len(), 3);
        assert!(s.running() == 0 && s.error.is_none(), "nothing starts");
        assert_eq!(destination(&s.jobs[0].0), "acme.example");

        // Not for another list, nor when the button said something else about sending.
        let listed = ["a".to_owned(), "b".to_owned()];
        apply_to_listed(&mut s, &listed[..1], false);
        apply_to_listed(&mut s, &listed, true);
        assert!(s.error.is_none() && !s.chat_apply.as_ref().unwrap().started);
        // The press reaches applying, which has no engine here: said once, and it can be tried again.
        apply_to_listed(&mut s, &listed, false);
        assert_eq!(s.error.take(), Some(state::not_ready(&s)));
        assert!(!s.chat_apply.as_ref().unwrap().started);
        // A site already waiting to be confirmed is left for the person.
        for id in &listed {
            s.per_job_mut(id).pending_form = Some("https://acme.example/form".into());
        }
        apply_to_listed(&mut s, &listed, false);
        assert!(s.error.is_none() && s.chat_apply.as_ref().unwrap().started);
        assert!(listed.iter().all(|id| s.per_job[id].pending_form.is_some()));
        s.per_job.clear();

        send(&mut s, "Another thing".into());
        assert!(s.chat_apply.is_none(), "a new message");
        offer(&mut s);
        new_chat(&mut s);
        assert!(s.chat_apply.is_none(), "another chat");
    }

    /// What the person asked for is done at once, and shown under the reply.
    #[test]
    fn an_asked_for_change_shows_under_the_reply() {
        let mut s = State::open(temp_paths(), None);
        s.chat_say(ChatMessage::assistant("Added Tesco."));
        change_profile(
            &mut s,
            &Change::from_value(&json!({ "add_companies": ["Tesco"] })),
        );
        assert_eq!(s.paths.load_profile().companies, ["Tesco"]);
        assert_eq!(s.chat_messages.len(), 1);
        let card = s.chat_messages[0].profile.as_ref().unwrap();
        assert_eq!(card.state, CardState::Done);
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
        write_context(&paths, "").unwrap();

        let server = crate::opencode::start(&paths).unwrap();
        let client = server.client.clone();
        let model = client.model().unwrap();
        let ask = std::env::var("JSA_ASK")
            .unwrap_or_else(|_| "Find the best 3 data analyst jobs at Stripe or Monzo".into());
        let Answered {
            session,
            reply,
            action,
            ..
        } = converse(&client, &model, &paths, None, &ask, |_| {}).unwrap();
        println!("session {session}\nreply: {reply}\naction: {action:?}");
        println!("last words: {}", last_reply(&client, &session));
        let Action::Search(q) = action else {
            panic!("expected a search")
        };
        assert!(
            q.companies.iter().any(|c| c.eq_ignore_ascii_case("stripe"))
                && q.companies.iter().any(|c| c.eq_ignore_ascii_case("monzo"))
        );
        let q = SearchQuery {
            use_sites: false,
            ..with_profile(q, &paths.load_profile())
        };
        println!("query: {q:?}");

        // A handle whose app never runs: its updates queue and are dropped.
        let app = rune::App::new(rune::AppSpec::new(
            "test",
            (100.0, 100.0),
            || State::open(Paths::new(), None),
            |_: &State, _| rune::el(),
        ));
        let handle = app.handle();
        let outcome = find::run_query(&handle, &client, &model, &paths, &q);
        println!("found {} new; notes {:?}", outcome.found, outcome.notes);
        let jobs = paths.load_jobs();
        for id in &outcome.job_ids {
            let (job, score) = jobs.iter().find(|(j, _)| &j.id == id).unwrap();
            println!(
                "{:.1} | {} | {} | {} | {}",
                score.as_ref().unwrap().score,
                job.company,
                job.title,
                job.location,
                job.url
            );
        }
        assert!(!outcome.job_ids.is_empty() && outcome.job_ids.len() <= q.limit);
        let _ = client.delete_session(&session);
    }

    /// The assistant names a chat, for real, and leaves a name it has alone.
    /// `JSA_DATA_DIR=<scratch> JSA_MODEL=<cheap model> JSA_VARIANT=low JSA_SHARED_LOGIN=1
    /// cargo test -p job-search-assistant real_name -- --ignored --nocapture`
    #[test]
    #[ignore = "starts the engine and spends model tokens"]
    fn real_name() {
        assert!(
            std::env::var_os("JSA_DATA_DIR").is_some(),
            "set JSA_DATA_DIR to a scratch folder"
        );
        let paths = Paths::new();
        paths.ensure().unwrap();
        let cv = include_str!("../../tests/fixtures/cv.md")
            .lines()
            .map(|l| l.split_once("] ").map_or("", |(_, t)| t))
            .collect::<Vec<_>>();
        paths.save_cv(&cv.join("\n")).unwrap();
        let server = crate::opencode::start(&paths).unwrap();
        let client = server.client.clone();
        let model = client.model().unwrap();
        let mut s = State::open(paths.clone(), None);
        for (text, named) in [
            (
                "Find me remote data analyst or reporting analyst jobs at charities or fintech companies that hire in Lagos and don't ask for more than two years of experience",
                true,
            ),
            ("Only the ones posted this week", false),
        ] {
            s.chat_say(ChatMessage::user(text));
            write_context(&paths, &s.chat_id).unwrap();
            let session = s.chat_session.clone();
            let a = converse(&client, &model, &paths, session, text, |_| {}).unwrap();
            println!("\n> {text}\n{}\ntitle {:?}", a.reply, a.title);
            assert_eq!(a.title.is_some(), named);
            s.chat_session = Some(a.session);
            s.chat_title = s.chat_title.or(a.title);
        }
        assert!(s.chat_title.unwrap().chars().count() <= 30);
        if let Some(session) = s.chat_session {
            let _ = client.delete_session(&session);
        }
    }

    /// The Assistant and the profile, for real: it suggests without changing anything, makes a
    /// change that was asked for, takes it out again, and keeps a fact from a document.
    /// `JSA_DATA_DIR=<scratch> JSA_MODEL=<cheap model> JSA_VARIANT=low JSA_SHARED_LOGIN=1
    /// cargo test -p job-search-assistant real_profile -- --ignored --nocapture`
    #[test]
    #[ignore = "starts the engine and spends model tokens"]
    fn real_profile() {
        assert!(
            std::env::var_os("JSA_DATA_DIR").is_some(),
            "set JSA_DATA_DIR to a scratch folder"
        );
        let paths = Paths::new();
        paths.ensure().unwrap();
        let cv = include_str!("../../tests/fixtures/cv.md")
            .lines()
            .map(|l| l.split_once("] ").map_or("", |(_, t)| t))
            .collect::<Vec<_>>();
        paths.save_cv(&cv.join("\n")).unwrap();
        std::fs::copy(
            "../tests/fixtures/profile.json",
            paths.data.join("profile.json"),
        )
        .unwrap();
        let certificate = paths.data.join("First aid certificate.txt");
        std::fs::write(
            &certificate,
            "Certificate of Completion. Amara Okafor completed Emergency First Aid at Work, Level 3, with St John Ambulance on 14 March 2026.",
        )
        .unwrap();
        let name = files::add(&paths, &certificate).unwrap();

        let server = crate::opencode::start(&paths).unwrap();
        let client = server.client.clone();
        let model = client.model().unwrap();
        let mut s = State::open(paths.clone(), None);
        let mut session = None;
        let mut ask = |text: &str| {
            write_context(&paths, "").unwrap();
            let a = converse(&client, &model, &paths, session.clone(), text, |_| {}).unwrap();
            println!(
                "\n> {text}\n{}\ntitle {:?}\naction {:?}\nsuggest {:?}\nremember {:?}",
                a.reply, a.title, a.action, a.suggest, a.remember
            );
            session = Some(a.session.clone());
            a
        };

        let a = ask("Which other companies hire people like me? Don't search for jobs now.");
        assert_eq!(a.action, Action::None, "nothing changes unasked");
        let mut suggest = a.suggest.expect("employers to follow, as a suggestion");
        let left_out = suggest.leave_out_unreadable();
        println!("left out {left_out:?}, offered {:?}", suggest.items);
        assert!(!suggest.items.is_empty(), "some the app can follow");

        let Action::UpdateProfile(change) = ask("Add Leeds to where I can work").action else {
            panic!("a change to the profile")
        };
        profile::apply(&mut s, &change).unwrap();
        assert!(paths.load_profile().locations.iter().any(|l| l == "Leeds"));

        let Action::UpdateProfile(change) = ask("Take Leeds out again").action else {
            panic!("a change to the profile")
        };
        profile::apply(&mut s, &change).unwrap();
        assert!(!paths.load_profile().locations.iter().any(|l| l == "Leeds"));

        let text = with_attached(&paths, "Save what matters in this", &[name]);
        let kept = ask(&text).remember;
        assert!(
            kept.iter().any(|(_, answer)| answer.contains("2026")),
            "{kept:?}"
        );
        if let Some(session) = session {
            let _ = client.delete_session(&session);
        }
    }
}

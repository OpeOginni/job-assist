//! Starts the bundled OpenCode server, talks to it over local HTTP, and lets it stop with the app.
//!
//! The server runs in `--stdio` mode: it prints its address as one JSON line and exits when the
//! pipe we hold on its stdin closes. Quitting or crashing therefore leaves nothing running.

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::Duration;

use base64::Engine;
use include_dir::{Dir, include_dir};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::paths::{Paths, sidecar};

/// Skills, agents and plugins compiled into the app.
static CONFIG: Dir = include_dir!("$CARGO_MANIFEST_DIR/../opencode-config");

pub const AGENT: &str = "assistant";

/// A model: the provider it runs on (`openai`, `openrouter`, ...) and its id there.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelRef {
    pub provider: String,
    pub id: String,
}

impl ModelRef {
    pub fn new(provider: &str, id: &str) -> ModelRef {
        ModelRef {
            provider: provider.to_owned(),
            id: id.to_owned(),
        }
    }

    /// `openrouter/deepseek/deepseek-v4-pro` (the provider is before the first slash), or a bare id, which is a ChatGPT model (as `JSA_MODEL` and old
    /// settings were written).
    pub fn parse(text: &str) -> ModelRef {
        match text.split_once('/') {
            Some((provider, id)) if !provider.is_empty() && !id.is_empty() => {
                ModelRef::new(provider, id)
            }
            _ => ModelRef::new("openai", text),
        }
    }
}

/// How a person connects a provider.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Connect {
    /// Sign in in the browser: OpenCode's method id, and the server to sign in to, if it asks.
    OAuth {
        method: &'static str,
        server: Option<&'static str>,
    },
    /// Paste an API key.
    Key,
    /// The person's own Claude Code and its sign-in (OpenCode's Claude Agent): see `claude_code`.
    ClaudeCode,
}

pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    pub connect: Connect,
}

/// The AI providers the app lists models from, in the order it shows them.
pub const PROVIDERS: &[Provider] = &[
    Provider {
        id: "openai",
        name: "ChatGPT",
        connect: Connect::OAuth {
            method: "chatgpt-token-sharing",
            server: None,
        },
    },
    Provider {
        id: "claude-agent",
        name: "Claude",
        connect: Connect::ClaudeCode,
    },
    Provider {
        id: "openrouter",
        name: "OpenRouter",
        connect: Connect::Key,
    },
    Provider {
        id: "opencode",
        name: "OpenCode Zen",
        connect: Connect::Key,
    },
    Provider {
        id: "opencode-go",
        name: "OpenCode Go",
        connect: Connect::Key,
    },
];

/// One sign-in to a provider. OpenCode keeps any number per provider and runs on the active one;
/// signing in or pasting a key again adds another and makes it the active one.
#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    /// OpenCode's credential id.
    pub id: String,
    pub provider: String,
    pub active: bool,
}

/// The accounts in an `/api/credential` reply from the providers in [`PROVIDERS`], in OpenCode's
/// order. The secret each one holds is never read.
fn parse_accounts(list: &Value) -> Vec<Account> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let provider = c["integrationID"]
                .as_str()
                .filter(|p| provider(p).is_some())?;
            Some(Account {
                id: c["id"].as_str()?.to_owned(),
                provider: provider.to_owned(),
                active: c["active"].as_bool().unwrap_or(false),
            })
        })
        .collect()
}

/// The API-key accounts shown in Setup and Profile. One OpenCode key connects both Zen and Go.
pub const KEY_ACCOUNTS: &[(&str, &str)] = &[("openrouter", "OpenRouter"), ("opencode", "OpenCode")];

/// Collapse `opencode` (Zen) and `opencode-go` (Go) into a single "OpenCode" account for the
/// Connected list, keeping the app's order.
pub fn connected_accounts(connected: &[String]) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    let has = |id: &str| connected.iter().any(|c| c == id);
    if has("openai") {
        out.push(("openai", "ChatGPT"));
    }
    if has("claude-agent") {
        out.push(("claude-agent", "Claude"));
    }
    if has("openrouter") {
        out.push(("openrouter", "OpenRouter"));
    }
    if has("opencode") || has("opencode-go") {
        out.push(("opencode", "OpenCode"));
    }
    out
}

pub fn key_account_name(id: &str) -> &str {
    KEY_ACCOUNTS
        .iter()
        .find(|(k, _)| *k == id)
        .map_or_else(|| provider_name(id), |(_, name)| *name)
}

pub fn provider(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|p| p.id == id)
}

/// A provider's name for the person.
pub fn provider_name(id: &str) -> &str {
    provider(id).map_or(id, |p| p.name)
}

/// A sign-in that has started: OpenCode's attempt id, the page to open, and what the page may
/// ask for (OpenCode's device code).
pub struct OAuthStart {
    pub attempt: String,
    pub url: String,
    pub instructions: Option<String>,
}

pub struct Server {
    _engine: Process,
    _stdin: ChildStdin,
    pub client: Client,
}

/// The engine's process: stopped, and waited for so nothing is left behind, when dropped. That
/// is when the app quits, and on every early return while it starts.
struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// How long the engine may take to answer: to say where it listens, and each ordinary call.
const ANSWER_WITHIN: Duration = Duration::from_secs(30);

const STOPPED: &str = "It was stopped before it finished.";

/// Stops what a client runs: set from the screen, seen by the thread at work. A client made with
/// [`Client::stoppable`] starts nothing more once it is set.
#[derive(Clone, Default)]
pub struct Stop(std::sync::Arc<StopState>);

#[derive(Default)]
struct StopState {
    stopped: std::sync::atomic::AtomicBool,
    /// The sessions prompted so far. Held while a prompt is sent, so none slips past a stop.
    sessions: std::sync::Mutex<Vec<String>>,
}

impl Stop {
    pub fn set(&self) {
        self.0
            .stopped
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    fn is_set(&self) -> bool {
        self.0.stopped.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[derive(Clone)]
pub struct Client {
    base: String,
    auth: String,
    dir: String,
    /// For ordinary calls: gives up after 30 seconds.
    http: ureq::Agent,
    /// For calls that last as long as the assistant works: never gives up.
    patient: ureq::Agent,
    /// Whether each model offers the reasoning variant.
    variants: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<ModelRef, bool>>>,
    /// Set on a client whose work the person can stop.
    stop: Option<Stop>,
}

pub fn start(paths: &Paths) -> Result<Server, String> {
    paths
        .ensure()
        .map_err(|e| format!("Could not create the app's folders: {e}"))?;
    write_config(paths)?;
    let bin = sidecar("opencode")
        .ok_or("The assistant's engine (OpenCode) is missing from this install.")?;
    let password = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let log = std::fs::File::create(paths.logs.join("opencode.log")).map_err(|e| e.to_string())?;

    let mut cmd = Command::new(&bin);
    cmd.args(["serve", "--stdio", "--port", "0"])
        .current_dir(&paths.data)
        .env("OPENCODE_PASSWORD", &password)
        .env("OPENCODE_CONFIG_DIR", &paths.oc_config)
        .env("OPENCODE_CONFIG_CONTENT", config_json().to_string())
        .env("OPENCODE_DISABLE_PROJECT_CONFIG", "1")
        .env("OPENCODE_DISABLE_CLAUDE_CODE", "1")
        .env("OPENCODE_DISABLE_FREE_MODELS", "1")
        .env("OPENCODE_CLIENT", "job-search-assistant")
        .env("PATH", crate::claude_code::path_env())
        .env("XDG_CONFIG_HOME", paths.oc_home.join("config"))
        .env("XDG_STATE_HOME", paths.oc_home.join("state"))
        .env("XDG_CACHE_HOME", paths.oc_home.join("cache"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(log);
    // The job site logins, for the gate's `site_password` tool. Without them the agent hands
    // sign-in pages to the person, as before.
    if let Some(logins) = crate::logins::Logins::new(paths) {
        match logins.ensure() {
            Ok(()) => {
                cmd.env("JSA_DEADBOLT", logins.plugin_config().to_string());
            }
            Err(e) => eprintln!("job site logins are off: {e}"),
        }
    }
    // Development only: reuse the developer's own OpenCode sign-in instead of the app's.
    if std::env::var_os("JSA_SHARED_LOGIN").is_none() {
        cmd.env("XDG_DATA_HOME", paths.oc_home.join("data"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flashes up
    }

    let mut engine = Process(
        cmd.spawn()
            .map_err(|e| format!("Could not start the assistant's engine: {e}"))?,
    );
    let stdin = engine.0.stdin.take().ok_or("no stdin")?;
    let stdout = engine.0.stdout.take().ok_or("no stdout")?;
    let log_path = paths.logs.join("opencode.log");
    let first = first_line(stdout, ANSWER_WITHIN).ok_or_else(|| {
        format!(
            "The assistant's engine did not answer within 30 seconds. See {}",
            log_path.display()
        )
    })?;
    let url = serde_json::from_str::<Value>(&first)
        .ok()
        .and_then(|v| v["url"].as_str().map(str::to_owned))
        .ok_or_else(|| {
            format!(
                "The assistant's engine did not start. See {}",
                log_path.display()
            )
        })?;

    let http: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(ANSWER_WITHIN))
        .build()
        .into();
    let patient: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into();
    let auth = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("opencode:{password}"))
    );
    let client = Client {
        base: url,
        auth,
        dir: paths.data.to_string_lossy().into_owned(),
        http,
        patient,
        variants: Default::default(),
        stop: None,
    };
    client.warm_up()?;
    Ok(Server {
        _engine: engine,
        _stdin: stdin,
        client,
    })
}

/// The first line the engine prints, empty when it ends first, or `None` when it prints none
/// within `limit`. The rest is read on to the end, so the engine never blocks on a full pipe.
fn first_line(stdout: impl Read + Send + 'static, limit: Duration) -> Option<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut stdout = BufReader::new(stdout);
        let mut first = String::new();
        let _ = stdout.read_line(&mut first);
        let _ = tx.send(first);
        let _ = std::io::copy(&mut stdout, &mut std::io::sink());
    });
    match rx.recv_timeout(limit) {
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
        line => Some(line.unwrap_or_default()),
    }
}

/// Settings that do not live in a file: no self-update, and nothing the agents were not given.
/// The browser helper is added as an MCP server when this install has it.
fn config_json() -> Value {
    let mut config = json!({ "update": "disable", "default_agent": AGENT });
    if let Some(browse) = crate::browse::mcp_entry() {
        config["mcp"] = json!({ "servers": { "browse": browse } });
    }
    config
}

fn write_config(paths: &Paths) -> Result<(), String> {
    // Replace the whole folder so a skill removed from the app is removed here too.
    let _ = std::fs::remove_dir_all(&paths.oc_config);
    std::fs::create_dir_all(&paths.oc_config).map_err(|e| e.to_string())?;
    CONFIG
        .extract(&paths.oc_config)
        .map_err(|e| format!("Could not write the assistant's skills: {e}"))
}

impl Client {
    fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        wait: bool,
    ) -> Result<Value, String> {
        let url = format!("{}{}", self.base, path);
        let http = if wait { &self.patient } else { &self.http };
        let empty = json!({});
        let result = match method {
            "GET" => http
                .get(&url)
                .header("Authorization", &self.auth)
                .header("x-opencode-directory", &self.dir)
                .call(),
            "DELETE" => http
                .delete(&url)
                .header("Authorization", &self.auth)
                .header("x-opencode-directory", &self.dir)
                .call(),
            "PATCH" => http
                .patch(&url)
                .header("Authorization", &self.auth)
                .header("x-opencode-directory", &self.dir)
                .send_json(body.unwrap_or(&empty)),
            _ => http
                .post(&url)
                .header("Authorization", &self.auth)
                .header("x-opencode-directory", &self.dir)
                .send_json(body.unwrap_or(&empty)),
        };
        // What went wrong goes to the log; the person gets plain words.
        let mut response = result.map_err(|e| {
            eprintln!("{method} {path}: {e}");
            ENGINE_GONE.to_owned()
        })?;
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string().map_err(|e| {
            eprintln!("{method} {path}: {e}");
            ENGINE_GONE.to_owned()
        })?;
        let value = if text.trim().is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::String(text))
        };
        if status >= 400 {
            eprintln!("{method} {path} failed ({status}): {value}");
            return Err(match status {
                401 | 403 => ENGINE_GONE.to_owned(),
                _ => "The assistant could not do that just now. Please try again.".to_owned(),
            });
        }
        Ok(value.get("data").cloned().unwrap_or(value))
    }

    pub fn get(&self, path: &str) -> Result<Value, String> {
        self.call("GET", path, None, false)
    }

    pub fn post(&self, path: &str, body: Value) -> Result<Value, String> {
        self.call("POST", path, Some(&body), false)
    }

    /// Changes a conversation; the app uses it to approve a submit (DECISIONS.md, section 6).
    pub fn patch(&self, path: &str, body: Value) -> Result<Value, String> {
        self.call("PATCH", path, Some(&body), false)
    }

    pub fn delete(&self, path: &str) -> Result<Value, String> {
        self.call("DELETE", path, None, false)
    }

    /// Skills, agents and plugins load in the background after the first request. Wait until ours are there. Without
    /// the submit gate plugin nothing stops a form being sent, so the app does not start (DECISIONS.md, section 6).
    fn warm_up(&self) -> Result<(), String> {
        const GATE: &str = "jsa.submit-gate";
        let mut last = String::new();
        let started = std::time::Instant::now();
        while started.elapsed() < ANSWER_WITHIN {
            match (self.get("/api/agent"), self.get("/api/plugin")) {
                (Ok(agents), Ok(plugins)) => {
                    let gate = plugins
                        .as_array()
                        .and_then(|p| p.iter().find(|x| x["id"] == GATE))
                        .map(|g| &g["state"]);
                    if let Some(state) = gate
                        && state["status"] == "failed"
                    {
                        return Err(format!(
                            "The check that stops forms being sent without your approval did not load: {}",
                            state["error"]
                                .as_str()
                                .and_then(|e| e.lines().next())
                                .unwrap_or("no reason given")
                        ));
                    }
                    if !agents
                        .as_array()
                        .is_some_and(|a| a.iter().any(|x| x["id"] == AGENT || x["name"] == AGENT))
                    {
                        last = "the assistant's skills did not load".into();
                    } else if gate.is_none_or(|s| s["status"] != "active") {
                        last = "the check that stops forms being sent without your approval did not load".into();
                    } else {
                        return Ok(());
                    }
                }
                (Err(e), _) | (_, Err(e)) => last = e,
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        Err(format!(
            "The assistant's engine started but is not ready: {last}"
        ))
    }

    /// The providers from [`PROVIDERS`] the person has connected in the app's own OpenCode.
    /// Waits, up to `limit`, until a provider's models are listed. Claude's come a few seconds
    /// after it connects or OpenCode starts, once OpenCode has asked Claude Code for them.
    pub fn wait_for_models(&self, provider: &str, limit: Duration) {
        let started = std::time::Instant::now();
        while started.elapsed() < limit {
            if self
                .models()
                .is_ok_and(|m| m.iter().any(|(m, _)| m.provider == provider))
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    pub fn connected_providers(&self) -> Result<Vec<String>, String> {
        // The integration list loads late, so an early failure means "ask again".
        let mut last = String::new();
        for _ in 0..40 {
            match self.get("/api/integration") {
                Ok(v) => return Ok(connected(&v)),
                Err(e) => last = e,
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        Err(last)
    }

    /// The model to use: `JSA_MODEL` when set (test runs: a cheaper model, so testing does not
    /// spend a plan's quota), else OpenCode's default when its provider is connected, else the
    /// first model of a connected provider.
    pub fn model(&self) -> Result<ModelRef, String> {
        if let Ok(model) = std::env::var("JSA_MODEL") {
            return Ok(ModelRef::parse(&model));
        }
        let connected = self.connected_providers()?;
        let default = self.get("/api/model/default")?;
        if let (Some(provider), Some(id)) = (default["providerID"].as_str(), default["id"].as_str())
            && connected.iter().any(|p| p == provider)
            && offered(provider, id)
        {
            let model = ModelRef::new(provider, id);
            let plain = (self.get("/api/model").ok()).and_then(|list| plain_version(&list, &model));
            return Ok(plain.unwrap_or(model));
        }
        self.models()?
            .into_iter()
            .map(|(m, _)| m)
            .find(|m| connected.contains(&m.provider))
            .ok_or_else(|| {
                "No model is available. Check that an AI account is connected.".to_string()
            })
    }

    /// Start a browser sign-in for a provider that has one.
    /// Every account the person connected, for the providers the app offers.
    pub fn accounts(&self) -> Result<Vec<Account>, String> {
        Ok(parse_accounts(&self.get("/api/credential")?))
    }

    /// Runs what comes next on this account instead of its provider's other ones.
    pub fn use_account(&self, id: &str) -> Result<(), String> {
        self.post(&format!("/api/credential/{id}/activate"), json!({}))
            .map(|_| ())
    }

    /// Forgets an account: its sign-in or key is deleted from OpenCode.
    pub fn remove_account(&self, id: &str) -> Result<(), String> {
        self.delete(&format!("/api/credential/{id}")).map(|_| ())
    }

    pub fn connect_oauth(
        &self,
        provider: &str,
        method: &str,
        server: Option<&str>,
    ) -> Result<OAuthStart, String> {
        let mut body = json!({ "methodID": method });
        if let Some(server) = server {
            body["inputs"] = json!({ "server": server });
        }
        let v = self.post(&format!("/api/integration/{provider}/connect/oauth"), body)?;
        match (v["attemptID"].as_str(), v["url"].as_str()) {
            (Some(attempt), Some(url)) => Ok(OAuthStart {
                attempt: attempt.to_owned(),
                url: url.to_owned(),
                instructions: v["instructions"].as_str().map(str::to_owned),
            }),
            _ => {
                eprintln!("Unexpected sign-in reply: {v}");
                Err("The sign-in could not start. Please try again.".into())
            }
        }
    }

    /// `pending`, `complete`, `failed` or `expired`.
    pub fn connect_status(&self, provider: &str, attempt: &str) -> Result<String, String> {
        let v = self.get(&format!(
            "/api/integration/{provider}/connect/oauth/{attempt}"
        ))?;
        Ok(v["status"].as_str().unwrap_or("pending").to_owned())
    }

    /// Save an API key for an account. One OpenCode key connects both OpenCode Zen (`opencode`)
    /// and OpenCode Go (`opencode-go`). OpenCode keeps the key; the app never stores or shows it.
    pub fn connect_key(&self, provider: &str, key: &str) -> Result<(), String> {
        let targets: &[&str] = if provider == "opencode" {
            &["opencode", "opencode-go"]
        } else {
            &[provider]
        };
        for target in targets {
            self.post(
                &format!("/api/integration/{target}/connect/key"),
                json!({ "key": key }),
            )?;
        }
        Ok(())
    }

    /// Connect an account that signs in outside OpenCode (Claude: the person's Claude Code). Right
    /// after OpenCode starts it may not know the account yet, so this tries for a few seconds.
    pub fn connect_external(&self, provider: &str, method: &str) -> Result<(), String> {
        let path = format!("/api/integration/{provider}/connect/external");
        let body = json!({ "methodID": method });
        let mut last = Ok(Value::Null);
        for _ in 0..5 {
            last = self.post(&path, body.clone());
            if last.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        last.map(|_| ())
    }

    pub fn create_session(
        &self,
        title: &str,
        model: &ModelRef,
        metadata: Value,
    ) -> Result<String, String> {
        self.create_session_as(AGENT, title, model, metadata)
    }

    /// A conversation with one of the app's agents (`assistant`, `finder`, `applier`).
    pub fn create_session_as(
        &self,
        agent: &str,
        title: &str,
        model: &ModelRef,
        metadata: Value,
    ) -> Result<String, String> {
        let v = self.post(
            "/api/session",
            json!({
                "title": title,
                "agent": agent,
                "model": self.model_json(model),
                "location": { "directory": self.dir },
                "metadata": metadata,
            }),
        )?;
        v["id"].as_str().map(str::to_owned).ok_or_else(|| {
            eprintln!("No session id in {v}");
            "The assistant could not start on this. Please try again.".to_owned()
        })
    }

    /// Switches a conversation to another model for what comes next.
    pub fn set_session_model(&self, session: &str, model: &ModelRef) -> Result<(), String> {
        self.post(
            &format!("/api/session/{session}/model"),
            json!({ "model": self.model_json(model) }),
        )
        .map(|_| ())
    }

    /// A model as OpenCode takes it, with the reasoning variant (`JSA_VARIANT`, else `medium`)
    /// only when the model offers it: a run on a model without that variant fails.
    fn model_json(&self, model: &ModelRef) -> Value {
        let wanted = std::env::var("JSA_VARIANT").unwrap_or_else(|_| "medium".into());
        let mut v = json!({ "providerID": model.provider, "id": model.id });
        // Asked once per model: its variants do not change while the app runs.
        let known = self
            .variants
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(model)
            .copied();
        let offers = known.or_else(|| {
            let offers = offers_variant(&self.get("/api/model").ok()?, model, &wanted);
            self.variants
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(model.clone(), offers);
            Some(offers)
        });
        if offers == Some(true) {
            v["variant"] = json!(wanted);
        }
        v
    }

    /// The models the person can use, across every connected provider: (model, name). Only the
    /// newest of each model, as OpenCode lists them, so a new release replaces the one before.
    pub fn models(&self) -> Result<Vec<(ModelRef, String)>, String> {
        Ok(enabled_models(&self.get("/api/model")?))
    }

    pub fn delete_session(&self, session: &str) -> Result<(), String> {
        self.delete(&format!("/api/session/{session}")).map(|_| ())
    }

    /// This client, for work that `stop` ends.
    pub fn stoppable(&self, stop: &Stop) -> Client {
        Client {
            stop: Some(stop.clone()),
            ..self.clone()
        }
    }

    /// Whether the person stopped this client's work.
    pub fn stopped(&self) -> bool {
        self.stop.as_ref().is_some_and(Stop::is_set)
    }

    /// Ends what the sessions prompted under `stop` are doing.
    pub fn halt(&self, stop: &Stop) {
        stop.set();
        let sessions =
            std::mem::take(&mut *stop.0.sessions.lock().unwrap_or_else(|e| e.into_inner()));
        for session in &sessions {
            let _ = self.interrupt(session);
        }
    }

    /// Stop whatever the assistant is doing in a session.
    pub fn interrupt(&self, session: &str) -> Result<(), String> {
        self.post(&format!("/api/session/{session}/interrupt"), json!({}))
            .map(|_| ())
    }

    pub fn prompt(&self, session: &str, text: &str, skill: &str) -> Result<(), String> {
        self.prompt_with(session, text, &[skill])
    }

    /// A prompt that loads several skills together.
    pub fn prompt_with(&self, session: &str, text: &str, skills: &[&str]) -> Result<(), String> {
        let skills: Vec<Value> = skills.iter().map(|id| json!({ "id": id })).collect();
        let mut sent = self
            .stop
            .as_ref()
            .map(|stop| stop.0.sessions.lock().unwrap_or_else(|e| e.into_inner()));
        if let Some(sent) = &mut sent {
            if self.stopped() {
                return Err(STOPPED.into());
            }
            sent.push(session.to_owned());
        }
        self.post(
            &format!("/api/session/{session}/prompt"),
            json!({ "text": text, "skills": skills }),
        )
        .map(|_| ())
    }

    /// Blocks until the session has nothing left to do. Questions keep it busy, so no timeout.
    pub fn wait(&self, session: &str) -> Result<(), String> {
        self.call(
            "POST",
            &format!("/api/experimental/session/{session}/wait"),
            Some(&json!({})),
            true,
        )
        .map(|_| ())
    }

    /// How the last run of a session ended: `succeeded`, `failed` or `interrupted`.
    pub fn outcome(&self, session: &str) -> Result<String, String> {
        Ok(self.last_idle(session)?["outcome"]
            .as_str()
            .unwrap_or("succeeded")
            .to_owned())
    }

    /// Whether the last run of a session finished; when it did not, why, in plain words with
    /// what to do. The engine's own words go to the log.
    pub fn finished(&self, session: &str) -> Result<(), String> {
        let idle = self.last_idle(session)?;
        match idle["outcome"].as_str().unwrap_or("succeeded") {
            "succeeded" => Ok(()),
            "interrupted" => Err(STOPPED.into()),
            _ => {
                eprintln!("Run in {session} failed: {}", idle["error"]);
                Err(why_stopped(&idle["error"]).into())
            }
        }
    }

    /// The newest `idle` message of a session, or null when there is none.
    fn last_idle(&self, session: &str) -> Result<Value, String> {
        let v = self.get(&format!(
            "/api/session/{session}/message?order=desc&limit=5"
        ))?;
        let items = v
            .as_array()
            .or_else(|| v["items"].as_array())
            .cloned()
            .unwrap_or_default();
        Ok(items
            .into_iter()
            .find(|m| m["type"] == "idle")
            .unwrap_or(Value::Null))
    }

    pub fn reply_form(&self, session: &str, form: &str, answer: Value) -> Result<(), String> {
        self.post(
            &format!("/api/session/{session}/form/{form}/reply"),
            json!({ "answer": answer }),
        )
        .map(|_| ())
    }

    /// Puts a question away without an answer.
    pub fn cancel_form(&self, session: &str, form: &str) -> Result<(), String> {
        self.delete(&format!("/api/session/{session}/form/{form}"))
            .map(|_| ())
    }

    /// Questions waiting for an answer, across all sessions.
    pub fn pending_forms(&self) -> Result<Vec<Value>, String> {
        let v = self.get("/api/form")?;
        Ok(v.as_array()
            .or_else(|| v["items"].as_array())
            .cloned()
            .unwrap_or_default())
    }

    /// Follow the server's event stream until it ends. Each event is one JSON object.
    pub fn events(&self, mut on_event: impl FnMut(Value)) -> Result<(), String> {
        let url = format!("{}/api/event", self.base);
        let mut response = self
            .patient
            .get(&url)
            .header("Authorization", &self.auth)
            .header("x-opencode-directory", &self.dir)
            .header("Accept", "text/event-stream")
            .call()
            .map_err(|e| e.to_string())?;
        let reader = BufReader::new(response.body_mut().as_reader());
        for line in reader.lines() {
            let line = line.map_err(|e| e.to_string())?;
            if let Some(event) = line
                .strip_prefix("data:")
                .and_then(|d| serde_json::from_str::<Value>(d.trim()).ok())
            {
                on_event(event);
            }
        }
        Ok(())
    }
}

/// When the engine itself stops answering the app.
pub const ENGINE_GONE: &str = "The assistant is not answering. Close the app and open it again.";
/// When nothing can run because no AI account is connected.
pub const NO_ACCOUNT: &str = "Connect an AI account first, then try again.";
const SIGN_IN_AGAIN: &str = "Your AI account needs connecting again. Open Setup, sign in or paste the key again, then try again.";
const NOT_ELIGIBLE: &str = "This ChatGPT account cannot be used here. Sign in with a paid ChatGPT plan, such as Plus or Pro, or use another AI account.";

/// Messages whose fix is in Setup, so they come with a way there.
pub fn opens_setup(message: &str) -> bool {
    [NO_ACCOUNT, SIGN_IN_AGAIN, NOT_ELIGIBLE].contains(&message)
}

/// Why a run stopped, from the error OpenCode puts on its `idle` message, in plain words with
/// what to do.
fn why_stopped(error: &Value) -> &'static str {
    let kind = error["type"].as_str().unwrap_or_default();
    let said = format!(
        "{} {}",
        error["message"].as_str().unwrap_or_default(),
        error["response"]["body"].as_str().unwrap_or_default()
    );
    if said.contains("not_eligible") || said.contains("isn't available for this account") {
        return NOT_ELIGIBLE;
    }
    match kind {
        "provider.auth" => SIGN_IN_AGAIN,
        "provider.chatgpt-limit" => {
            "Your ChatGPT plan has reached its limit for now. Try again later, or pick another AI account in the Assistant's model menu."
        }
        "provider.chatgpt-workspace-limit" => {
            "You have reached the limit your ChatGPT workspace admin set for you. Ask them to raise it, or try again later."
        }
        "provider.quota"
        | "provider.budget-limit"
        | "provider.model-budget-limit"
        | "provider.free-limit"
        | "provider.go-limit" => {
            "Your AI account has run out of credit or reached its limit for now. Add credit, wait for the limit to reset, or pick another model in the Assistant's model menu."
        }
        "provider.rate-limit" => {
            "Your AI account is getting too many requests right now. Wait a minute, then try again."
        }
        "provider.transport" | "provider.timeout" => {
            "Can't reach the AI service. Check that you are connected to the internet, then try again."
        }
        "provider.no-route" | "provider.unsupported-operation" | "provider.unknown" => {
            "The model picked in the Assistant's model menu does not work with your AI account. Pick another one there, then try again."
        }
        "provider.content-filter" => {
            "The AI service refused to answer this. Try again, or pick another model in the Assistant's model menu."
        }
        _ => "The assistant stopped before it finished. Please try again.",
    }
}

/// The providers in an `/api/integration` reply that have a connection, in [`PROVIDERS`] order.
fn connected(list: &Value) -> Vec<String> {
    let list = list.as_array().cloned().unwrap_or_default();
    PROVIDERS
        .iter()
        .filter(|p| {
            list.iter().any(|i| {
                i["id"] == p.id && i["connections"].as_array().is_some_and(|c| !c.is_empty())
            })
        })
        .map(|p| p.id.to_owned())
        .collect()
}

/// The only OpenRouter models the app offers, out of the hundreds it lists. OpenRouter moves a
/// `~...-latest` id to each new release in that family (V4.1 Flash 1214 and GPT-6.1 Terra today), while a plain id
/// such as `deepseek/deepseek-v4-flash` stays on one dated release.
const OPENROUTER_MODELS: &[&str] = &[
    "~deepseek/deepseek-flash-latest",
    "~openai/gpt-terra-latest",
];

/// Claude's names that always mean the newest model of each kind, out of the dated ones Claude
/// Code also lists.
const CLAUDE_MODELS: &[&str] = &["opus", "sonnet", "haiku", "fable"];

fn offered(provider: &str, id: &str) -> bool {
    match provider {
        "openrouter" => OPENROUTER_MODELS.contains(&id),
        "claude-agent" => CLAUDE_MODELS.contains(&id),
        _ => true,
    }
}

/// The models the app offers from an `/api/model` reply, in OpenCode's order: from the providers
/// in [`PROVIDERS`], enabled, not deprecated, and only the newest of each model. Two models are
/// versions of one when they share a provider, OpenCode's `family`, and the words of their ids
/// beyond the family's own: in family `gpt-sol`, "gpt-6.2-sol" replaces "gpt-6.1-sol" and
/// "gpt-5.6", while "gpt-6.2-sol-fast" and "gpt-6.2-sol-healthcare" are models of their own, as
/// are "gemini-4-neon" and "gemini-4-argon" in family `gemini`. The newest was released last,
/// or on the same day with the higher version.
fn enabled_models(list: &Value) -> Vec<(ModelRef, String)> {
    let models: Vec<_> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["enabled"] != false && m["status"] != "deprecated")
        .filter_map(|m| {
            let pid = m["providerID"].as_str().filter(|p| provider(p).is_some())?;
            let id = m["id"].as_str().filter(|id| offered(pid, id))?;
            let name = m["name"].as_str().unwrap_or(id).to_owned();
            let family = m["family"].as_str();
            let own = id_parts(family.unwrap_or_default()).0;
            let (words, version) = id_parts(id);
            let rest: Vec<String> = words.into_iter().filter(|w| !own.contains(w)).collect();
            let kind = (pid, family, rest);
            let rank = (m["time"]["released"].as_f64().unwrap_or(0.0), version);
            Some((ModelRef::new(pid, id), name, kind, rank))
        })
        .collect();
    models
        .iter()
        .filter(|(_, _, kind, rank)| !models.iter().any(|(_, _, k, r)| k == kind && r > rank))
        .map(|(m, name, _, _)| (m.clone(), name.clone()))
        .collect()
}

/// Where someone starts before they pick a model. OpenCode's default is only the model released
/// last, which may be a special version such as "gpt-6-luna-healthcare" or "glm-5.3-fast": then
/// the newest plain model of its family on the same provider, its id no more than the family's
/// words. `None` keeps the default.
fn plain_version(list: &Value, default: &ModelRef) -> Option<ModelRef> {
    let on_provider = |m: &&Value| m["providerID"] == default.provider.as_str();
    // A model's family, whether its id says no more than the family does, and how new it is.
    // One-letter words are a version's prefix, as in "kimi-k3".
    let parts = |m: &Value| {
        let family = m["family"].as_str()?;
        let own = id_parts(family).0;
        let (words, version) = id_parts(m["id"].as_str()?);
        let plain = words.iter().all(|w| w.len() == 1 || own.contains(w));
        let rank = (m["time"]["released"].as_f64().unwrap_or(0.0), version);
        Some((family.to_owned(), plain, rank))
    };
    let models = list.as_array()?;
    let this = models
        .iter()
        .filter(on_provider)
        .find(|m| m["id"] == default.id.as_str())?;
    let (family, plain, _) = parts(this)?;
    if plain {
        return None;
    }
    models
        .iter()
        .filter(on_provider)
        .filter(|m| m["enabled"] != false && m["status"].as_str().unwrap_or("active") == "active")
        .filter_map(|m| {
            let id = m["id"]
                .as_str()
                .filter(|id| offered(&default.provider, id))?;
            let (f, plain, rank) = parts(m)?;
            (plain && f == family).then_some((rank, id))
        })
        .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(_, id)| ModelRef::new(&default.provider, id))
}

/// An id's words and its version: "kimi-k3.1-pro" is `kimi k pro` and 3.1, "claude-opus-5-6"
/// is `claude opus` and 5.6, "llama-3-70b" is `llama 70b` and 3. A slash's prefix is left out.
fn id_parts(id: &str) -> (Vec<String>, Vec<u64>) {
    let (mut words, mut version) = (Vec::new(), Vec::new());
    let id = id.rsplit('/').next().unwrap_or(id).to_lowercase();
    for token in id.split(['-', ':', '_']) {
        let word = token.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
        if !word.is_empty() {
            words.push(word.to_owned());
        }
        version.extend(
            token[word.len()..]
                .split('.')
                .filter_map(|n| n.parse::<u64>().ok()),
        );
    }
    (words, version)
}

/// The model offered in place of one that is not offered (any more): the same model on the same
/// provider, its id the same once version numbers are left out. "glm-5.3" moves to "glm-5.4".
pub fn newer_version<'a>(
    model: &ModelRef,
    offered: &'a [(ModelRef, String)],
) -> Option<&'a ModelRef> {
    let words = id_parts(&model.id).0;
    offered
        .iter()
        .map(|(m, _)| m)
        .find(|m| m.provider == model.provider && id_parts(&m.id).0 == words)
}

/// Does `/api/model` list this model with this reasoning variant?
fn offers_variant(list: &Value, model: &ModelRef, variant: &str) -> bool {
    list.as_array().into_iter().flatten().any(|m| {
        m["providerID"] == model.provider.as_str()
            && m["id"] == model.id.as_str()
            && m["variants"]
                .as_array()
                .is_some_and(|v| v.iter().any(|x| x["id"] == variant))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    /// A client for a one-shot local server that answers with `reply`, and the request it got.
    fn client_answering(reply: &'static str) -> (Client, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut request, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
                request.push_str(&line);
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            request.push_str(&String::from_utf8(body).unwrap());
            stream.write_all(reply.as_bytes()).unwrap();
            request
        });
        let http: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        (
            Client {
                base,
                auth: "Basic x".into(),
                dir: "/tmp".into(),
                http: http.clone(),
                patient: http,
                variants: Default::default(),
                stop: None,
            },
            server,
        )
    }

    #[test]
    fn a_key_is_saved_with_no_content_back() {
        let (client, server) =
            client_answering("HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
        client.connect_key("openrouter", "sk-test").unwrap();
        let request = server.join().unwrap();
        assert!(
            request.starts_with("POST /api/integration/openrouter/connect/key "),
            "{request}"
        );
        let body: Value =
            serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap_or_default())
                .unwrap_or_default();
        assert_eq!(body, json!({ "key": "sk-test" }), "{request}");
    }

    #[test]
    #[cfg(unix)]
    fn an_engine_that_does_not_answer_is_stopped() {
        assert_eq!(
            first_line(std::io::Cursor::new("{\"url\":\"x\"}\nmore"), ANSWER_WITHIN).as_deref(),
            Some("{\"url\":\"x\"}\n")
        );
        assert_eq!(
            first_line(std::io::empty(), ANSWER_WITHIN).as_deref(),
            Some("")
        );

        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let pid = child.id().to_string();
        let engine = Process(child);
        assert_eq!(first_line(stdout, Duration::from_millis(200)), None);
        drop(engine);
        let alive = std::process::Command::new("kill")
            .args(["-0", &pid])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success();
        assert!(!alive, "stopped and waited for");
    }

    #[test]
    fn nothing_starts_after_a_stop() {
        let (client, server) =
            client_answering("HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
        let stop = Stop::default();
        let turn = client.stoppable(&stop);
        stop.set();
        assert!(turn.stopped() && !client.stopped());
        assert_eq!(turn.prompt("s1", "hi", "ja-chat"), Err(STOPPED.into()));
        // The only request the server saw is this one, from work that was not stopped.
        client.prompt("s2", "hi", "ja-chat").unwrap();
        assert!(server.join().unwrap().contains("/session/s2/prompt"));
    }

    #[test]
    fn opencode_key_connects_both_zen_and_go() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut paths = Vec::new();
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                paths.push(
                    line.split_whitespace()
                        .nth(1)
                        .unwrap_or_default()
                        .to_owned(),
                );
                let mut length = 0usize;
                loop {
                    let mut h = String::new();
                    reader.read_line(&mut h).unwrap();
                    if let Some((k, v)) = h.split_once(':')
                        && k.eq_ignore_ascii_case("content-length")
                    {
                        length = v.trim().parse().unwrap_or(0);
                    }
                    if h == "\r\n" {
                        break;
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                stream
                    .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                    .unwrap();
            }
            paths
        });
        let http: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let client = Client {
            base,
            auth: "Basic x".into(),
            dir: "/tmp".into(),
            http: http.clone(),
            patient: http,
            variants: Default::default(),
            stop: None,
        };
        client.connect_key("opencode", "sk-oc").unwrap();
        assert_eq!(
            server.join().unwrap(),
            vec![
                "/api/integration/opencode/connect/key",
                "/api/integration/opencode-go/connect/key"
            ]
        );
        assert_eq!(
            connected_accounts(&["openai".into(), "opencode".into(), "opencode-go".into()]),
            vec![("openai", "ChatGPT"), ("opencode", "OpenCode")]
        );
    }

    #[test]
    fn a_refused_key_says_so() {
        let (client, server) = client_answering(
            "HTTP/1.1 400 Bad Request\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
        );
        assert!(client.connect_key("opencode-go", "bad").is_err());
        server.join().unwrap();
    }

    #[test]
    fn a_stopped_run_says_why_in_plain_words() {
        let why = |error: Value| why_stopped(&error);
        assert_eq!(
            why(json!({ "type": "provider.auth", "message": "401" })),
            SIGN_IN_AGAIN
        );
        assert!(opens_setup(why(json!({ "type": "provider.auth" }))));
        assert!(why(json!({ "type": "provider.chatgpt-limit", "message": "ChatGPT usage limit reached." })).starts_with("Your ChatGPT plan has reached its limit"));
        assert!(why(json!({ "type": "provider.go-limit" })).contains("run out of credit"));
        assert!(why(json!({ "type": "provider.transport" })).starts_with("Can't reach"));
        assert!(
            why(json!({ "type": "provider.no-route", "message": "Model unavailable: openai/x" }))
                .contains("model menu")
        );
        assert_eq!(
            why(
                json!({ "type": "provider.error", "response": { "body": "{\"code\":\"subscription_sharing_user_not_eligible\"}" } })
            ),
            NOT_ELIGIBLE
        );
        assert_eq!(
            why(Value::Null),
            "The assistant stopped before it finished. Please try again."
        );
    }

    #[test]
    fn engine_errors_never_reach_the_screen() {
        let (client, server) = client_answering(
            "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 27\r\nConnection: close\r\n\r\n{\"error\":\"boom at line 3\"}",
        );
        let e = client.get("/api/session/x").unwrap_err();
        server.join().unwrap();
        assert!(
            !e.contains("boom") && !e.contains("/api") && !e.contains("500"),
            "{e}"
        );
    }

    #[test]
    fn accounts_of_the_offered_providers_without_their_secrets() {
        let reply = json!([
            { "id": "cred_a", "integrationID": "openai", "label": "OpenAI", "active": false, "value": { "type": "oauth" } },
            { "id": "cred_b", "integrationID": "openai", "label": "OpenAI 2", "active": true, "value": { "type": "oauth" } },
            { "id": "cred_c", "integrationID": "github-copilot", "label": "GitHub Copilot", "active": true, "value": {} },
            { "id": "cred_d", "integrationID": "openrouter", "label": "OpenRouter", "active": true, "value": { "type": "key", "key": "sk-or" } }
        ]);
        let account = |id: &str, provider: &str, active| Account {
            id: id.into(),
            provider: provider.into(),
            active,
        };
        assert_eq!(
            parse_accounts(&reply),
            [
                account("cred_a", "openai", false),
                account("cred_b", "openai", true),
                account("cred_d", "openrouter", true),
            ]
        );
        assert!(parse_accounts(&Value::Null).is_empty());
    }

    #[test]
    fn model_names_with_and_without_a_provider() {
        assert_eq!(
            ModelRef::parse("openrouter/deepseek/deepseek-v4-pro"),
            ModelRef::new("openrouter", "deepseek/deepseek-v4-pro")
        );
        assert_eq!(
            ModelRef::parse("opencode-go/kimi-k2"),
            ModelRef::new("opencode-go", "kimi-k2")
        );
        assert_eq!(
            ModelRef::parse("gpt-6.2-sol"),
            ModelRef::new("openai", "gpt-6.2-sol")
        );
        assert_eq!(ModelRef::parse("/odd"), ModelRef::new("openai", "/odd"));
    }

    #[test]
    fn connected_and_enabled_across_providers() {
        let integrations = json!([
            { "id": "openrouter", "connections": [{ "type": "credential" }] },
            { "id": "openai", "connections": [{ "type": "oauth" }] },
            { "id": "opencode", "connections": [] },
            { "id": "302ai", "connections": [{ "type": "credential" }] },
        ]);
        assert_eq!(
            connected(&integrations),
            vec!["openai", "openrouter"],
            "in the app's order, only providers it offers"
        );
        let models = catalog();
        let names: Vec<String> = enabled_models(&models)
            .into_iter()
            .map(|(m, n)| format!("{}/{} {n}", m.provider, m.id))
            .collect();
        assert_eq!(
            names,
            vec![
                "openai/gpt-6.2-sol-healthcare GPT-6.2 Sol Healthcare",
                "openai/gpt-6.2-sol GPT-6.2 Sol",
                "openai/gpt-6.2-sol-fast GPT-6.2 Sol Fast",
                "openai/gpt-5.5 GPT-5.5",
                "openai/gpt-5.4-mini GPT-5.4 mini",
                "opencode/claude-opus-5-6 Claude Opus 5.6",
                "opencode/glm-5.3-fast GLM-5.3 Fast",
                "opencode/gemini-4-neon Gemini 4 Neon",
                "opencode/gemini-4-argon Gemini 4 Argon",
                "opencode/glm-5.3-flash GLM-5.3-Flash",
                "opencode/glm-5.3 GLM-5.3",
                "opencode/minimax-m3 MiniMax-M3",
                "opencode-go/glm-5.3-fast GLM-5.3 Fast",
                "opencode-go/glm-5.4 GLM-5.4",
                "opencode-go/kimi-k3.1-pro-fast Kimi K3.1 Pro Fast",
                "opencode-go/kimi-k3.1-pro Kimi K3.1 Pro",
                "opencode-go/kimi-k3 Kimi K3",
                "opencode-go/longcat-2.5 LongCat-2.5",
                "openrouter/~deepseek/deepseek-flash-latest DeepSeek Flash Latest",
                "openrouter/~openai/gpt-terra-latest GPT Terra Latest",
                "claude-agent/opus Opus 5.6",
                "claude-agent/sonnet Sonnet 5.6",
            ],
            "the newest of each model, in OpenCode's order; from OpenRouter, only the newest DeepSeek \
             Flash and GPT Terra; from Claude, only the names for the newest"
        );
        assert!(offers_variant(
            &models,
            &ModelRef::new("openai", "gpt-6.2-sol"),
            "medium"
        ));
        assert!(!offers_variant(
            &models,
            &ModelRef::new("openrouter", "~deepseek/deepseek-flash-latest"),
            "medium"
        ));
    }

    #[test]
    fn model_ids_split_into_words_and_a_version() {
        let parts = |id| {
            let (words, version) = id_parts(id);
            (words.join(" "), version)
        };
        assert_eq!(parts("kimi-k3.1-pro"), ("kimi k pro".into(), vec![3, 1]));
        assert_eq!(parts("claude-opus-5-6"), ("claude opus".into(), vec![5, 6]));
        assert_eq!(parts("gpt-6.10-sol"), ("gpt sol".into(), vec![6, 10]));
        assert_eq!(parts("llama-3-70b"), ("llama 70b".into(), vec![3]));
        assert_eq!(
            parts("~openai/gpt-terra-latest"),
            ("gpt terra latest".into(), vec![])
        );
    }

    /// An `/api/model` reply from OpenCode 2.6.7, trimmed to a few models and the fields the app
    /// reads. Times are OpenCode's own (milliseconds) except where a case needed one.
    /// A special version OpenCode would start on gives way to the plain model of its family.
    #[test]
    fn a_new_person_starts_on_a_plain_model() {
        let list = catalog();
        let start = |provider: &str, id: &str| {
            plain_version(&list, &ModelRef::new(provider, id)).map(|m| m.id)
        };
        assert_eq!(
            start("openai", "gpt-6.2-sol-healthcare").as_deref(),
            Some("gpt-6.2-sol")
        );
        assert_eq!(
            start("opencode-go", "kimi-k3.1-pro-fast").as_deref(),
            Some("kimi-k3.1-pro")
        );
        assert_eq!(
            start("opencode-go", "glm-5.3-fast").as_deref(),
            Some("glm-5.4")
        );
        // Plain already, or with no family to go by: OpenCode's default stays.
        assert_eq!(start("openai", "gpt-6.2-sol"), None);
        assert_eq!(start("opencode-go", "kimi-k3"), None);
        assert_eq!(start("opencode-go", "longcat-2.5"), None);
    }

    fn catalog() -> Value {
        json!([
            // Released the same day as 6.1's: the higher version wins.
            { "id": "gpt-6.2-sol-healthcare", "modelID": "gpt-6.2-sol-healthcare", "providerID": "openai", "family": "gpt-sol", "name": "GPT-6.2 Sol Healthcare", "time": { "released": 1795478400000_u64 }, "status": "active", "enabled": true },
            { "id": "gpt-6.1-sol-healthcare", "modelID": "gpt-6.1-sol-healthcare", "providerID": "openai", "family": "gpt-sol", "name": "GPT-6.1 Sol Healthcare", "time": { "released": 1795478400000_u64 }, "status": "active", "enabled": true },
            { "id": "gpt-6.2-sol", "modelID": "gpt-6.2-sol", "providerID": "openai", "family": "gpt-sol", "name": "GPT-6.2 Sol", "variants": [{ "id": "low" }, { "id": "medium" }, { "id": "high" }], "time": { "released": 1794873600000_u64 }, "status": "active", "enabled": true },
            { "id": "gpt-6.2-sol-fast", "modelID": "gpt-6.2-sol", "providerID": "openai", "family": "gpt-sol", "name": "GPT-6.2 Sol Fast", "time": { "released": 1794873600000_u64 }, "status": "active", "enabled": true },
            { "id": "gpt-6.1-sol", "modelID": "gpt-6.1-sol", "providerID": "openai", "family": "gpt-sol", "name": "GPT-6.1 Sol", "time": { "released": 1790640000000_u64 }, "status": "active", "enabled": true },
            { "id": "gpt-6.1-sol-fast", "modelID": "gpt-6.1-sol", "providerID": "openai", "family": "gpt-sol", "name": "GPT-6.1 Sol Fast", "time": { "released": 1790640000000_u64 }, "status": "active", "enabled": true },
            // An older Sol under another name.
            { "id": "gpt-5.6", "modelID": "gpt-5.6", "providerID": "openai", "family": "gpt-sol", "name": "GPT-5.6", "time": { "released": 1783555200000_u64 }, "status": "active", "enabled": true },
            { "id": "gpt-5.5", "modelID": "gpt-5.5", "providerID": "openai", "family": "gpt", "name": "GPT-5.5", "time": { "released": 1776902400000_u64 }, "status": "active", "enabled": true },
            { "id": "gpt-5.4-mini", "modelID": "gpt-5.4-mini", "providerID": "openai", "family": "gpt-mini", "name": "GPT-5.4 mini", "time": { "released": 1773705600000_u64 }, "status": "active", "enabled": true },
            { "id": "gpt-5.4", "modelID": "gpt-5.4", "providerID": "openai", "family": "gpt", "name": "GPT-5.4", "time": { "released": 1772668800000_u64 }, "status": "active", "enabled": true },
            { "id": "claude-opus-5-6", "modelID": "claude-opus-5-6", "providerID": "opencode", "family": "claude-opus", "name": "Claude Opus 5.6", "time": { "released": 1797811200000_u64 }, "status": "active", "enabled": true },
            { "id": "glm-5.3-fast", "modelID": "glm-5.3-fast", "providerID": "opencode", "family": "glm", "name": "GLM-5.3 Fast", "time": { "released": 1797638400000_u64 }, "status": "active", "enabled": true },
            // One family, two models.
            { "id": "gemini-4-neon", "modelID": "gemini-4-neon", "providerID": "opencode", "family": "gemini", "name": "Gemini 4 Neon", "time": { "released": 1794960000000_u64 }, "status": "active", "enabled": true },
            { "id": "claude-opus-5-5", "modelID": "claude-opus-5-5", "providerID": "opencode", "family": "claude-opus", "name": "Claude Opus 5.5", "time": { "released": 1790035200000_u64 }, "status": "active", "enabled": true },
            { "id": "gemini-4-argon", "modelID": "gemini-4-argon", "providerID": "opencode", "family": "gemini", "name": "Gemini 4 Argon", "time": { "released": 1791849600000_u64 }, "status": "active", "enabled": true },
            { "id": "glm-5.3-flash", "modelID": "glm-5.3-flash", "providerID": "opencode", "family": "glm-flash", "name": "GLM-5.3-Flash", "time": { "released": 1787702400000_u64 }, "status": "active", "enabled": true },
            { "id": "glm-5.3", "modelID": "glm-5.3", "providerID": "opencode", "family": "glm", "name": "GLM-5.3", "time": { "released": 1786665600000_u64 }, "status": "active", "enabled": true },
            // Deprecated: left out, and it hides nothing.
            { "id": "minimax-m3.5", "modelID": "minimax-m3.5", "providerID": "opencode", "family": "minimax-m", "name": "MiniMax-M3.5", "time": { "released": 1782000000000_u64 }, "status": "deprecated", "enabled": true },
            { "id": "minimax-m3", "modelID": "minimax-m3", "providerID": "opencode", "family": "minimax-m", "name": "MiniMax-M3", "time": { "released": 1780272000000_u64 }, "status": "active", "enabled": true },
            { "id": "claude-opus-4-8", "modelID": "claude-opus-4-8", "providerID": "opencode", "family": "claude-opus", "name": "Claude Opus 4.8", "time": { "released": 1779926400000_u64 }, "status": "active", "enabled": true },
            // Fast came out after 5.4 and hides neither 5.4 nor itself.
            { "id": "glm-5.3-fast", "modelID": "glm-5.3-fast", "providerID": "opencode-go", "family": "glm", "name": "GLM-5.3 Fast", "time": { "released": 1797724800000_u64 }, "status": "active", "enabled": true },
            { "id": "glm-5.4", "modelID": "glm-5.4", "providerID": "opencode-go", "family": "glm", "name": "GLM-5.4", "time": { "released": 1796256000000_u64 }, "status": "active", "enabled": true },
            { "id": "kimi-k3.1-pro-fast", "modelID": "kimi-k3.1-pro-fast", "providerID": "opencode-go", "family": "kimi-pro", "name": "Kimi K3.1 Pro Fast", "time": { "released": 1797724800000_u64 }, "status": "active", "enabled": true },
            { "id": "kimi-k3.1-pro", "modelID": "kimi-k3.1-pro", "providerID": "opencode-go", "family": "kimi-pro", "name": "Kimi K3.1 Pro", "time": { "released": 1792713600000_u64 }, "status": "active", "enabled": true },
            { "id": "glm-5.3", "modelID": "glm-5.3", "providerID": "opencode-go", "family": "glm", "name": "GLM-5.3", "time": { "released": 1786665600000_u64 }, "status": "active", "enabled": true },
            { "id": "kimi-k3", "modelID": "kimi-k3", "providerID": "opencode-go", "family": "kimi", "name": "Kimi K3", "time": { "released": 1784160000000_u64 }, "status": "active", "enabled": true },
            // No family (as some of OpenRouter's) and the same day: read from the ids.
            { "id": "longcat-2.5", "modelID": "longcat-2.5", "providerID": "opencode-go", "name": "LongCat-2.5", "time": { "released": 1793577600000_u64 }, "status": "active", "enabled": true },
            { "id": "longcat-2", "modelID": "longcat-2", "providerID": "opencode-go", "name": "LongCat-2", "time": { "released": 1793577600000_u64 }, "status": "active", "enabled": true },
            { "id": "qwen4-max", "modelID": "qwen4-max", "providerID": "opencode-go", "family": "qwen-max", "name": "Qwen4 Max", "time": { "released": 1795305600000_u64 }, "status": "active", "enabled": false },
            { "id": "~deepseek/deepseek-flash-latest", "modelID": "~deepseek/deepseek-flash-latest", "providerID": "openrouter", "family": "deepseek-flash", "name": "DeepSeek Flash Latest", "variants": [{ "id": "none" }, { "id": "low" }, { "id": "high" }, { "id": "max" }], "time": { "released": 1789344000000_u64 }, "status": "active", "enabled": true },
            { "id": "~deepseek/deepseek-flash-latest:tee", "modelID": "~deepseek/deepseek-flash-latest:tee", "providerID": "openrouter", "family": "deepseek-flash", "name": "DeepSeek Flash Latest (TEE)", "time": { "released": 1789344000000_u64 }, "status": "active", "enabled": true },
            { "id": "deepseek/deepseek-v4.1-flash", "modelID": "deepseek/deepseek-v4.1-flash", "providerID": "openrouter", "family": "deepseek-flash", "name": "DeepSeek V4.1 Flash", "time": { "released": 1788998400000_u64 }, "status": "active", "enabled": true },
            { "id": "~openai/gpt-terra-latest", "modelID": "~openai/gpt-terra-latest", "providerID": "openrouter", "family": "gpt-terra", "name": "GPT Terra Latest", "time": { "released": 1789084800000_u64 }, "status": "active", "enabled": true },
            { "id": "~openai/gpt-sol-latest", "modelID": "~openai/gpt-sol-latest", "providerID": "openrouter", "family": "gpt-sol", "name": "GPT Sol Latest", "time": { "released": 1789084800000_u64 }, "status": "active", "enabled": true },
            { "id": "opus", "modelID": "opus", "providerID": "claude-agent", "family": "claude-opus", "name": "Opus 5.6", "time": { "released": 1797811200000_u64 }, "status": "active", "enabled": true },
            { "id": "sonnet", "modelID": "sonnet", "providerID": "claude-agent", "family": "claude-sonnet", "name": "Sonnet 5.6", "time": { "released": 1797811200000_u64 }, "status": "active", "enabled": true },
            { "id": "claude-sonnet-5-6", "modelID": "claude-sonnet-5-6", "providerID": "claude-agent", "family": "claude-sonnet", "name": "Sonnet 5.6", "time": { "released": 1797811200000_u64 }, "status": "active", "enabled": true },
            { "id": "other", "modelID": "other", "providerID": "302ai", "name": "Other", "time": { "released": 0 }, "status": "active", "enabled": true },
        ])
    }
}

/// The real bundled OpenCode, in a scratch folder, with no AI account: the submit gate loads and adds
/// `site_password` once the app has its Deadbolt.
/// `JSA_DATA_DIR=<scratch> JSA_OPENCODE_BIN=... JSA_BROWSE_BIN=... JSA_DEADBOLT_BIN=... cargo test real_gate_tools -- --ignored`
#[cfg(test)]
mod real_gate {
    #[test]
    #[ignore = "starts the bundled OpenCode and Deadbolt"]
    fn real_gate_tools() {
        let root = std::path::PathBuf::from(
            std::env::var_os("JSA_DATA_DIR").expect("set JSA_DATA_DIR to a scratch folder"),
        );
        let log = root.join("gate.log");
        let _ = std::fs::remove_file(&log);
        // SAFETY: set before OpenCode starts, and no other thread reads the environment yet.
        unsafe { std::env::set_var("JSA_GATE_LOG", &log) };
        let paths = crate::paths::Paths::new();
        let logins = crate::logins::Logins::new(&paths).expect("the deadbolt sidecar");
        let server = super::start(&paths).unwrap();
        drop(server);
        logins.stop();
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        assert!(
            text.contains(r#""tool":"site_password","registered":true"#),
            "gate log: {text}"
        );
    }
}

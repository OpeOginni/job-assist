//! Starts the bundled OpenCode server, talks to it over local HTTP, and lets it stop with the app.
//!
//! The server runs in `--stdio` mode: it prints its address as one JSON line and exits when the
//! pipe we hold on its stdin closes. Quitting or crashing therefore leaves nothing running.

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::Duration;

use base64::Engine;
use include_dir::{Dir, include_dir};
use serde_json::{Value, json};

use crate::paths::{Paths, sidecar};

/// Skills, agents and plugins compiled into the app.
static CONFIG: Dir = include_dir!("$CARGO_MANIFEST_DIR/../opencode-config");

pub const AGENT: &str = "assistant";
pub const PROVIDER: &str = "openai";

pub struct Server {
    child: Child,
    _stdin: ChildStdin,
    pub client: Client,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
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
}

pub fn start(paths: &Paths) -> Result<Server, String> {
    paths.ensure().map_err(|e| format!("Could not create the app's folders: {e}"))?;
    write_config(paths)?;
    let bin = sidecar("opencode").ok_or("The assistant's engine (OpenCode) is missing from this install.")?;
    let password = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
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
        .env("XDG_CONFIG_HOME", paths.oc_home.join("config"))
        .env("XDG_STATE_HOME", paths.oc_home.join("state"))
        .env("XDG_CACHE_HOME", paths.oc_home.join("cache"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(log);
    // Development only: reuse the developer's own OpenCode sign-in instead of the app's.
    if std::env::var_os("JSA_SHARED_LOGIN").is_none() {
        cmd.env("XDG_DATA_HOME", paths.oc_home.join("data"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flashes up
    }

    let mut child = cmd.spawn().map_err(|e| format!("Could not start the assistant's engine: {e}"))?;
    let stdin = child.stdin.take().ok_or("no stdin")?;
    let mut stdout = BufReader::new(child.stdout.take().ok_or("no stdout")?);
    let mut first = String::new();
    stdout.read_line(&mut first).map_err(|e| e.to_string())?;
    let url = serde_json::from_str::<Value>(&first)
        .ok()
        .and_then(|v| v["url"].as_str().map(str::to_owned))
        .ok_or_else(|| format!("The assistant's engine did not start. See {}", paths.logs.join("opencode.log").display()))?;
    // Keep reading so the server never blocks on a full pipe.
    std::thread::spawn(move || {
        let mut sink = Vec::new();
        let _ = stdout.read_to_end(&mut sink);
    });

    let http: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(30))).build().into();
    let patient: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
    let auth = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("opencode:{password}")));
    let client = Client { base: url, auth, dir: paths.data.to_string_lossy().into_owned(), http, patient };
    client.warm_up()?;
    Ok(Server { child, _stdin: stdin, client })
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
    CONFIG.extract(&paths.oc_config).map_err(|e| format!("Could not write the assistant's skills: {e}"))
}

impl Client {
    fn call(&self, method: &str, path: &str, body: Option<&Value>, wait: bool) -> Result<Value, String> {
        let url = format!("{}{}", self.base, path);
        let http = if wait { &self.patient } else { &self.http };
        let empty = json!({});
        let result = match method {
            "GET" => http.get(&url).header("Authorization", &self.auth).header("x-opencode-directory", &self.dir).call(),
            "DELETE" => http.delete(&url).header("Authorization", &self.auth).header("x-opencode-directory", &self.dir).call(),
            "PATCH" => http.patch(&url).header("Authorization", &self.auth).header("x-opencode-directory", &self.dir).send_json(body.unwrap_or(&empty)),
            _ => http.post(&url).header("Authorization", &self.auth).header("x-opencode-directory", &self.dir).send_json(body.unwrap_or(&empty)),
        };
        let mut response = result.map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string().map_err(|e| e.to_string())?;
        let value = if text.trim().is_empty() { Value::Null } else { serde_json::from_str(&text).unwrap_or(Value::String(text)) };
        if status >= 400 {
            return Err(format!("{method} {path} failed ({status}): {value}"));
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

    /// Skills and agents load in the background after the first request. Wait until ours are there.
    fn warm_up(&self) -> Result<(), String> {
        let mut last = String::new();
        for _ in 0..120 {
            match self.get("/api/agent") {
                Ok(agents) if agents.as_array().is_some_and(|a| a.iter().any(|x| x["id"] == AGENT || x["name"] == AGENT)) => return Ok(()),
                Ok(_) => last = "the assistant's skills did not load".into(),
                Err(e) => last = e,
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        Err(format!("The assistant's engine started but is not ready: {last}"))
    }

    /// Is the person signed in with ChatGPT in the app's own OpenCode?
    pub fn signed_in(&self) -> Result<bool, String> {
        // The integration list also loads late, so an early "not found" means "ask again".
        let mut last = String::new();
        for _ in 0..40 {
            match self.get(&format!("/api/integration/{PROVIDER}")) {
                Ok(v) => return Ok(v["connections"].as_array().is_some_and(|c| !c.is_empty())),
                Err(e) => last = e,
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        Err(last)
    }

    /// The model to use: OpenCode's default when it is a ChatGPT model, else the first one listed.
    pub fn model(&self) -> Result<String, String> {
        // For test runs: a cheaper model, so testing does not spend the subscription's quota.
        if let Ok(model) = std::env::var("JSA_MODEL") {
            return Ok(model);
        }
        let default = self.get("/api/model/default")?;
        if default["providerID"] == PROVIDER
            && let Some(id) = default["id"].as_str()
        {
            return Ok(id.to_owned());
        }
        let models = self.get("/api/model")?;
        models
            .as_array()
            .and_then(|list| list.iter().find(|m| m["providerID"] == PROVIDER && m["enabled"] != false))
            .and_then(|m| m["id"].as_str().map(str::to_owned))
            .ok_or_else(|| "No ChatGPT model is available. Check that you are signed in.".to_string())
    }

    /// Start the ChatGPT sign-in. Returns the attempt id and the page to open in the browser.
    pub fn sign_in_start(&self) -> Result<(String, String), String> {
        let v = self.post(&format!("/api/integration/{PROVIDER}/connect/oauth"), json!({ "methodID": "chatgpt-token-sharing" }))?;
        match (v["attemptID"].as_str(), v["url"].as_str()) {
            (Some(id), Some(url)) => Ok((id.to_owned(), url.to_owned())),
            _ => Err(format!("Unexpected sign-in reply: {v}")),
        }
    }

    /// `pending`, `complete`, `failed` or `expired`.
    pub fn sign_in_status(&self, attempt: &str) -> Result<String, String> {
        let v = self.get(&format!("/api/integration/{PROVIDER}/connect/oauth/{attempt}"))?;
        Ok(v["status"].as_str().unwrap_or("pending").to_owned())
    }

    pub fn create_session(&self, title: &str, model: &str, metadata: Value) -> Result<String, String> {
        self.create_session_as(AGENT, title, model, metadata)
    }

    /// A conversation with one of the app's agents (`assistant`, `finder`, `applier`).
    pub fn create_session_as(&self, agent: &str, title: &str, model: &str, metadata: Value) -> Result<String, String> {
        let v = self.post(
            "/api/session",
            json!({
                "title": title,
                "agent": agent,
                "model": { "providerID": PROVIDER, "id": model, "variant": std::env::var("JSA_VARIANT").unwrap_or_else(|_| "medium".into()) },
                "location": { "directory": self.dir },
                "metadata": metadata,
            }),
        )?;
        v["id"].as_str().map(str::to_owned).ok_or_else(|| format!("No session id in {v}"))
    }

    /// Switches a conversation to another model for what comes next.
    pub fn set_session_model(&self, session: &str, model: &str) -> Result<(), String> {
        let variant = std::env::var("JSA_VARIANT").unwrap_or_else(|_| "medium".into());
        self.post(&format!("/api/session/{session}/model"), json!({ "model": { "providerID": PROVIDER, "id": model, "variant": variant } })).map(|_| ())
    }

    /// The ChatGPT models the person can use: (id, name).
    pub fn models(&self) -> Result<Vec<(String, String)>, String> {
        let v = self.get("/api/model")?;
        Ok(v.as_array()
            .map(|list| {
                list.iter()
                    .filter(|m| m["providerID"] == PROVIDER && m["enabled"] != false)
                    .filter_map(|m| {
                        let id = m["id"].as_str()?.to_owned();
                        let name = m["name"].as_str().map_or_else(|| id.clone(), str::to_owned);
                        Some((id, name))
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    pub fn delete_session(&self, session: &str) -> Result<(), String> {
        self.delete(&format!("/api/session/{session}")).map(|_| ())
    }

    /// Stop whatever the assistant is doing in a session.
    pub fn interrupt(&self, session: &str) -> Result<(), String> {
        self.post(&format!("/api/session/{session}/interrupt"), json!({})).map(|_| ())
    }

    /// Every top-level conversation in this app's data folder, and no other folder: with
    /// `JSA_SHARED_LOGIN` the server holds the developer's other projects too.
    pub fn list_sessions(&self) -> Result<Vec<String>, String> {
        let mut ids = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let request = self.http.get(format!("{}/api/session", self.base)).header("Authorization", &self.auth).header("x-opencode-directory", &self.dir);
            let request = match &cursor {
                Some(c) => request.query("cursor", c),
                None => request.query("directory", &self.dir).query("parentID", "null").query("limit", "200"),
            };
            let mut response = request.call().map_err(|e| e.to_string())?;
            let status = response.status().as_u16();
            let page: Value = response.body_mut().read_json().map_err(|e| e.to_string())?;
            if status >= 400 {
                return Err(format!("GET /api/session failed ({status}): {page}"));
            }
            let items = page["data"].as_array().cloned().unwrap_or_default();
            // The filter is checked again here, so a server that ignored it deletes nothing else.
            ids.extend(
                items
                    .iter()
                    .filter(|s| s["location"]["directory"] == self.dir.as_str() && s["parentID"].is_null())
                    .filter_map(|s| s["id"].as_str().map(str::to_owned)),
            );
            match page["cursor"]["next"].as_str() {
                Some(next) if !items.is_empty() => cursor = Some(next.to_owned()),
                _ => return Ok(ids),
            }
        }
    }

    pub fn prompt(&self, session: &str, text: &str, skill: &str) -> Result<(), String> {
        self.prompt_with(session, text, &[skill])
    }

    /// A prompt that loads several skills together.
    pub fn prompt_with(&self, session: &str, text: &str, skills: &[&str]) -> Result<(), String> {
        let skills: Vec<Value> = skills.iter().map(|id| json!({ "id": id })).collect();
        self.post(&format!("/api/session/{session}/prompt"), json!({ "text": text, "skills": skills })).map(|_| ())
    }

    /// Blocks until the session has nothing left to do. Questions keep it busy, so no timeout.
    pub fn wait(&self, session: &str) -> Result<(), String> {
        self.call("POST", &format!("/api/experimental/session/{session}/wait"), Some(&json!({})), true).map(|_| ())
    }

    /// How the last run of a session ended: `succeeded`, `failed` or `interrupted`.
    pub fn outcome(&self, session: &str) -> Result<String, String> {
        let v = self.get(&format!("/api/session/{session}/message?order=desc&limit=5"))?;
        let items = v.as_array().or_else(|| v["items"].as_array()).cloned().unwrap_or_default();
        Ok(items.iter().find(|m| m["type"] == "idle").and_then(|m| m["outcome"].as_str()).unwrap_or("succeeded").to_owned())
    }

    pub fn reply_form(&self, session: &str, form: &str, answer: Value) -> Result<(), String> {
        self.post(&format!("/api/session/{session}/form/{form}/reply"), json!({ "answer": answer })).map(|_| ())
    }

    /// Questions waiting for an answer, across all sessions.
    pub fn pending_forms(&self) -> Result<Vec<Value>, String> {
        let v = self.get("/api/form")?;
        Ok(v.as_array().or_else(|| v["items"].as_array()).cloned().unwrap_or_default())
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
            if let Some(event) = line.strip_prefix("data:").and_then(|d| serde_json::from_str::<Value>(d.trim()).ok()) {
                on_event(event);
            }
        }
        Ok(())
    }
}

//! The browser helper (OpenCode Browse): is it ready, and how OpenCode starts it.
//!
//! Browse keeps its relay token, pairings and relay state under the XDG folders
//! (`$XDG_DATA_HOME/browse`, `$XDG_STATE_HOME/browse`, ...), falling back to `~/.local/share`,
//! `~/.local/state`, `~/.config` and `~/.cache` on macOS and Windows alike. The app points OpenCode's
//! XDG variables at its own folders, and OpenCode passes its environment on to the helper, so the
//! helper is given the person's own folders back. It then finds the relay and pairing the person's
//! browser extension already uses.
//!
//! The relay belongs to the person and may be shared with any other agent they set Browse up for, so
//! on quit the app stops it ([`stop_relay`]) only when the app started it. `browse mcp` is OpenCode's
//! child on a pipe: it ends when OpenCode is stopped (`opencode::Server` is dropped) and its stdin
//! closes. The extension's native host belongs to Chrome.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use crate::paths::sidecar;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowseStatus {
    /// The helper is not in this install.
    Missing,
    /// The helper runs but no browser is connected. `paired`: one was before, so it is closed or
    /// its extension is off; otherwise [`connect`] sets the extension up.
    NotConnected {
        paired: bool,
    },
    Connected,
}

/// The relay's process, when this app started it.
static STARTED: Mutex<Option<u64>> = Mutex::new(None);

/// Whether the person's browser is connected, for something that needs it now. Browse's relay only
/// runs once a tool was called, and the extension can only connect to a running relay, so it is
/// started here first. A browser paired before gets a moment to come back (Browse says for how
/// long: at most 35 seconds after the relay started).
pub fn status() -> BrowseStatus {
    let Some(mut v) = read_status() else {
        return BrowseStatus::Missing;
    };
    if v["relay"]["running"] == false {
        let mut started = STARTED.lock().unwrap_or_else(|e| e.into_inner());
        run_quietly(&["tabs"]);
        v = read_status().unwrap_or(Value::Null);
        *started = v["relay"]["pid"].as_u64();
    }
    // A little longer than Browse's own wait, then no longer: still away is not connected.
    let until = Instant::now() + Duration::from_secs(40);
    while v["extension"]["reconnecting"] == true {
        if Instant::now() >= until {
            return BrowseStatus::NotConnected { paired: true };
        }
        std::thread::sleep(Duration::from_secs(1));
        v = read_status().unwrap_or(Value::Null);
    }
    if v["connected"] == true {
        BrowseStatus::Connected
    } else {
        BrowseStatus::NotConnected {
            paired: v["pairingState"] == "paired-offline",
        }
    }
}

/// Stops the relay if this app started it and it is still the one running, so nothing of the app's
/// stays behind when it closes.
pub fn stop_relay() {
    let started = STARTED.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some(pid) = started else { return };
    if read_status().and_then(|v| v["relay"]["pid"].as_u64()) != Some(pid) {
        return;
    }
    let pid = pid.to_string();
    if cfg!(windows) {
        quiet(hidden(&mut Command::new("taskkill")).args(["/F", "/PID", &pid]));
    } else {
        quiet(Command::new("kill").arg(&pid));
    }
}

/// Connects the person's browser: opens the extension's Chrome Web Store page when no browser has
/// it, and pairs it once it is there. The extension alone is not enough: a browser pairs with
/// Browse once, through a link only Browse can open. Waits up to three minutes for the person.
/// `bin` is where Browse puts the copy of itself it makes; the person's own agents, PATH and
/// `~/.local/bin` stay as they are.
pub fn connect(bin: &Path) -> BrowseStatus {
    let Some(mut cmd) = command() else {
        return BrowseStatus::Missing;
    };
    cmd.args(["install", "--agent", "none", "--yes", "--no-modify-path"])
        .args(["--wait-seconds", "180"])
        .env("XDG_BIN_HOME", bin);
    quiet(&mut cmd);
    status()
}

fn command() -> Option<Command> {
    let mut cmd = Command::new(sidecar("browse")?);
    hidden(cmd.envs(environment()));
    Some(cmd)
}

/// Opens no console window on Windows.
pub(crate) fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

fn read_status() -> Option<Value> {
    let out = command()?.args(["status", "--json"]).output().ok()?;
    Some(serde_json::from_slice(&out.stdout).unwrap_or(Value::Null))
}

fn run_quietly(args: &[&str]) {
    if let Some(mut cmd) = command() {
        quiet(cmd.args(args));
    }
}

/// Runs a command that may start the relay. No pipes: the relay outlives the command and could
/// hold them open, and the app would wait for them forever.
fn quiet(cmd: &mut Command) {
    let _ = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// The `mcp.servers.browse` entry for OpenCode's config, or `None` when the helper is missing.
/// `codemode: false` makes the agent call each browser tool directly, so every call is its own
/// permission check and submit-gate decision.
pub fn mcp_entry() -> Option<Value> {
    let bin = sidecar("browse")?;
    let mut env: Map<String, Value> = environment()
        .into_iter()
        .map(|(k, v)| (k, Value::String(v)))
        .collect();
    // OpenCode passes its own environment on: Browse gets neither its password nor the logins'.
    for secret in ["OPENCODE_PASSWORD", "JSA_DEADBOLT"] {
        env.insert(secret.into(), Value::String(String::new()));
    }
    Some(json!({
        "type": "local",
        "command": [bin.to_string_lossy(), "mcp", "--tools", "plain"],
        "environment": env,
        "codemode": false,
    }))
}

/// The person's own XDG folders: what this app was started with, else Browse's defaults.
fn environment() -> Vec<(String, String)> {
    // The same home Browse uses.
    let order = if cfg!(windows) {
        ["USERPROFILE", "HOME"]
    } else {
        ["HOME", "USERPROFILE"]
    };
    let home = order
        .into_iter()
        .find_map(|name| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        })
        .unwrap_or_default();
    [
        ("XDG_DATA_HOME", ".local/share"),
        ("XDG_STATE_HOME", ".local/state"),
        ("XDG_CONFIG_HOME", ".config"),
        ("XDG_CACHE_HOME", ".cache"),
    ]
    .into_iter()
    .map(|(name, fallback)| {
        let own = std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());
        let path = own.unwrap_or_else(|| {
            fallback
                .split('/')
                .fold(home.clone(), |p, part| p.join(part))
        });
        (name.to_owned(), path.to_string_lossy().into_owned())
    })
    .collect()
}

//! The browser helper (OpenCode Browse): is it ready, and how OpenCode starts it.
//!
//! Browse keeps its relay token, pairings and relay state under the XDG folders
//! (`$XDG_DATA_HOME/browse`, `$XDG_STATE_HOME/browse`, ...), falling back to `~/.local/share`,
//! `~/.local/state`, `~/.config` and `~/.cache` on macOS and Windows alike. The app points OpenCode's
//! XDG variables at its own folders, and OpenCode passes its environment on to the helper, so the
//! helper is given the person's own folders back. It then finds the relay and pairing the person's
//! browser extension already uses.
//!
//! Nothing of Browse's is left running by the app on quit. `browse status` is a short command, and
//! `browse mcp` is OpenCode's child on a pipe: it ends when OpenCode is stopped (`opencode::Server`
//! is dropped) and its stdin closes. The relay it talks to is the person's own, shared with any
//! other agent they set Browse up for, so the app never stops it; Browse has no command that stops
//! the relay short of uninstalling. The extension's native host belongs to Chrome.

use std::path::PathBuf;
use std::process::Command;

use serde_json::{Map, Value, json};

use crate::paths::sidecar;

pub const STORE_URL: &str =
    "https://chromewebstore.google.com/detail/mfnicocicmmlkpjnaffgihfjhdgjkdjg";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowseStatus {
    /// The helper is not in this install.
    Missing,
    /// The helper runs but no browser is connected. Open `store_url` to add the extension.
    NotConnected {
        store_url: &'static str,
        next_step: Option<String>,
    },
    Connected,
}

pub fn status() -> BrowseStatus {
    let Some(bin) = sidecar("browse") else {
        return BrowseStatus::Missing;
    };
    let mut cmd = Command::new(bin);
    cmd.args(["status", "--json"]).envs(environment());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let Ok(out) = cmd.output() else {
        return BrowseStatus::Missing;
    };
    let v: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
    if v["connected"] == true {
        BrowseStatus::Connected
    } else {
        BrowseStatus::NotConnected {
            store_url: STORE_URL,
            next_step: v["nextStep"].as_str().map(str::to_owned),
        }
    }
}

/// The `mcp.servers.browse` entry for OpenCode's config, or `None` when the helper is missing.
/// `codemode: false` makes the agent call each browser tool directly, so every call is its own
/// permission check and submit-gate decision.
pub fn mcp_entry() -> Option<Value> {
    let bin = sidecar("browse")?;
    let env: Map<String, Value> = environment()
        .into_iter()
        .map(|(k, v)| (k, Value::String(v)))
        .collect();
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

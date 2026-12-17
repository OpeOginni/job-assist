//! Claude Code, for the Claude account. OpenCode's Claude Agent runs the person's own Claude Code
//! with its sign-in, so the app finds Claude Code, signs it in when it is not, and lets OpenCode
//! find it too.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde_json::Value;

/// Where to get Claude Code.
pub const INSTALL_PAGE: &str = "https://code.claude.com/docs/en/setup";

/// The folders to look in: the app's PATH, then the folders Claude Code's installers use. An app
/// opened from the Finder or the Start menu does not get the PATH a terminal has.
fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".local").join("bin"));
        dirs.push(home.join(".claude").join("local"));
        dirs.push(home.join(".npm-global").join("bin"));
    }
    if cfg!(windows) {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("npm"));
        }
    } else {
        dirs.push("/opt/homebrew/bin".into());
        dirs.push("/usr/local/bin".into());
    }
    dirs
}

/// The PATH for OpenCode, so its Claude Agent finds Claude Code, also once it is installed
/// while the app runs.
pub fn path_env() -> OsString {
    std::env::join_paths(search_dirs()).unwrap_or_default()
}

/// Claude Code's program, when it is installed.
pub fn find() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["claude.exe", "claude.cmd"]
    } else {
        &["claude"]
    };
    search_dirs()
        .into_iter()
        .flat_map(|dir| names.iter().map(move |n| dir.join(n)))
        .find(|p| p.is_file())
}

fn command(bin: &Path) -> Command {
    let mut cmd = Command::new(bin);
    cmd.stdin(Stdio::null());
    crate::browse::hidden(&mut cmd);
    cmd
}

/// Is Claude Code signed in? (`claude auth status` answers in JSON.)
pub fn signed_in(bin: &Path) -> bool {
    command(bin)
        .args(["auth", "status", "--json"])
        .stderr(Stdio::null())
        .output()
        .ok()
        .and_then(|out| serde_json::from_slice::<Value>(&out.stdout).ok())
        .is_some_and(|v| v["loggedIn"] == true)
}

/// Starts Claude Code's own sign-in with a Claude plan. It opens the browser and waits there.
pub fn start_sign_in(bin: &Path) -> std::io::Result<Child> {
    command(bin)
        .args(["auth", "login", "--claudeai"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

/// The real thing, on a computer whose Claude Code is signed in: the app's OpenCode finds it,
/// connects Claude, and offers only the names for the newest models. The connection stays in
/// the scratch folder, so `JSA_MODEL=claude-agent/sonnet` runs other real tests on Claude after.
/// `JSA_DATA_DIR=<scratch> cargo test -p job-search-assistant real_claude -- --ignored --nocapture`
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "starts the engine and needs a signed-in Claude Code"]
    fn real_claude() {
        assert!(
            std::env::var_os("JSA_DATA_DIR").is_some(),
            "set JSA_DATA_DIR to a scratch folder"
        );
        let bin = find().expect("Claude Code is installed");
        assert!(signed_in(&bin), "Claude Code is signed in");
        let paths = crate::paths::Paths::new();
        let server = crate::opencode::start(&paths).unwrap();
        let client = server.client.clone();
        client
            .connect_external("claude-agent", "claude-login")
            .unwrap();
        assert!(
            client
                .connected_providers()
                .unwrap()
                .iter()
                .any(|p| p == "claude-agent")
        );
        client.wait_for_models("claude-agent", std::time::Duration::from_secs(30));
        let claude = |client: &crate::opencode::Client| -> Vec<String> {
            client
                .models()
                .unwrap()
                .into_iter()
                .filter(|(m, _)| m.provider == "claude-agent")
                .map(|(m, name)| format!("{} ({name})", m.id))
                .collect()
        };
        let models = claude(&client);
        println!("Claude models: {models:?}");
        assert!(!models.is_empty() && models.len() <= 4);
        // After a restart, Claude is still connected and its models come back.
        drop(server);
        let server = crate::opencode::start(&paths).unwrap();
        let client = server.client.clone();
        client.wait_for_models("claude-agent", std::time::Duration::from_secs(30));
        assert_eq!(claude(&client), models);
    }
}

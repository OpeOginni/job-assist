//! Job site logins: the accounts the assistant makes on application sites, and any the person adds,
//! kept in a Deadbolt vault of the app's own (DECISIONS.md, section 11).
//!
//! The store, its settings and its daemon are the app's alone (`DEADBOLT_HOME` and the XDG folders
//! below point into the app's system folder), so a Deadbolt the person installs is never touched.
//! The app makes the store on first start and keeps its passphrase in a file only the person's
//! account can read. Passwords reach a web page only through the submit gate's `site_password`
//! tool, which reads them from here itself: the agent never sees one.

use crate::paths::{Paths, sidecar};
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// The vault's name in the store.
pub const VAULT: &str = "job-sites";
/// Deadbolt's exit code when the store is locked.
const LOCKED: i32 = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct Login {
    /// Deadbolt's short id.
    pub id: String,
    /// The company the assistant made the account for; empty for one the person added.
    pub company: String,
    /// The host the login is for, such as `acme.wd3.myworkdayjobs.com`.
    pub site: String,
    pub username: String,
}

#[derive(Clone)]
pub struct Logins {
    bin: PathBuf,
    dir: PathBuf,
}

impl Logins {
    /// `None` when this install has no Deadbolt (Windows, for now).
    pub fn new(paths: &Paths) -> Option<Logins> {
        Some(Logins {
            bin: sidecar("deadbolt")?,
            dir: paths.logins.clone(),
        })
    }

    /// A store that is never opened, for the development scenes.
    #[cfg(debug_assertions)]
    pub fn unopened(paths: &Paths) -> Logins {
        Logins {
            bin: PathBuf::from("deadbolt"),
            dir: paths.logins.clone(),
        }
    }

    fn key(&self) -> PathBuf {
        self.dir.join("key")
    }

    /// Where Deadbolt keeps everything, all inside the app's folder. `DEADBOLT_NO_UI` keeps its
    /// windows shut, and the app updates it, not Deadbolt itself.
    fn environment(&self) -> Vec<(&'static str, String)> {
        let at = |name: &str| self.dir.join(name).to_string_lossy().into_owned();
        vec![
            ("DEADBOLT_HOME", at("store")),
            ("XDG_CONFIG_HOME", at("config")),
            ("XDG_STATE_HOME", at("state")),
            ("DEADBOLT_NO_UI", "1".into()),
            ("DEADBOLT_NO_UPDATE_CHECK", "1".into()),
        ]
    }

    fn command(&self, args: &[&str], input: Option<&str>) -> Result<(i32, String, String), String> {
        let mut cmd = Command::new(&self.bin);
        cmd.args(args)
            .envs(self.environment())
            .env_remove("DEADBOLT_PASSPHRASE")
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Could not start Deadbolt: {e}"))?;
        if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
            // A Deadbolt that exits without reading (a bad argument) closes the pipe: its own
            // error, read below, says why.
            let _ = stdin.write_all(format!("{text}\n").as_bytes());
        }
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        Ok((
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ))
    }

    fn passphrase(&self) -> Result<String, String> {
        std::fs::read_to_string(self.key())
            .map(|k| k.trim().to_owned())
            .map_err(|e| format!("Could not read the logins' key: {e}"))
    }

    /// Runs a Deadbolt command, unlocking the store first when it has locked itself (after a
    /// while unused, or when the computer slept).
    fn run(&self, args: &[&str], input: Option<&str>) -> Result<String, String> {
        let (mut code, mut out, mut err) = self.command(args, input)?;
        if code == LOCKED {
            self.unlock()?;
            (code, out, err) = self.command(args, input)?;
        }
        if code == 0 {
            Ok(out)
        } else {
            Err(err.strip_prefix("error: ").unwrap_or(&err).to_owned())
        }
    }

    fn unlock(&self) -> Result<(), String> {
        let (code, _, err) = self.command(
            &["unlock", "--timeout", "15m", "--passphrase-stdin"],
            Some(&self.passphrase()?),
        )?;
        if code == 0 {
            Ok(())
        } else {
            Err(format!("Could not unlock the job site logins: {err}"))
        }
    }

    /// Makes the store and its vault on first use. Later calls only check the key is there.
    pub fn ensure(&self) -> Result<(), String> {
        let key = self.key();
        let store = self.dir.join("store");
        if store.exists() {
            return if key.is_file() {
                Ok(())
            } else {
                Err(format!(
                    "The job site logins in {} have lost their key.",
                    self.dir.display()
                ))
            };
        }
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        // The key is written before the store, readable only by the person's account: a store
        // without its key is lost. A key left by a set-up that failed is used again.
        if !key.is_file() {
            let passphrase = format!(
                "{}{}",
                uuid::Uuid::new_v4().simple(),
                uuid::Uuid::new_v4().simple()
            );
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut file = options.open(&key).map_err(|e| e.to_string())?;
            file.write_all(passphrase.as_bytes())
                .and_then(|_| file.sync_all())
                .map_err(|e| e.to_string())?;
        }
        // The recovery kit is not kept: the key file already opens the store.
        let (code, _, err) = self.command(
            &[
                "init",
                VAULT,
                "--device-name",
                crate::paths::APP_NAME,
                "--json",
                "--passphrase-stdin",
            ],
            Some(&self.passphrase()?),
        )?;
        if code != 0 {
            let _ = std::fs::remove_dir_all(&store);
            return Err(format!("Could not set up the job site logins: {err}"));
        }
        Ok(())
    }

    pub fn list(&self) -> Result<Vec<Login>, String> {
        let out = self.run(&["ls", "--type", "login", "-v", VAULT], None)?;
        Ok(out.lines().filter_map(parse_line).collect())
    }

    /// The page to sign in on: where the account was made, or the site for one the person added.
    pub fn address(&self, id: &str) -> Result<String, String> {
        let out = self.run(&["get", id, "-f", "url", "-v", VAULT], None)?;
        Ok(out.trim().to_owned())
    }

    pub fn password(&self, id: &str) -> Result<String, String> {
        let out = self.run(&["get", id, "-v", VAULT], None)?;
        Ok(out.strip_suffix('\n').unwrap_or(&out).to_owned())
    }

    /// Saves a login the person already has, for the assistant to sign in with.
    pub fn add(&self, site: &str, username: &str, password: &str) -> Result<(), String> {
        let host = host(site).ok_or("Enter the site's address, such as linkedin.com.")?;
        let username = username.trim();
        if username.is_empty() || password.is_empty() {
            return Err("Enter the email or username and the password.".into());
        }
        // `-` would make Deadbolt read the username from the password's input, and the listing
        // is split on tabs.
        if username == "-" || username.contains(['\t', '\n', '\r']) {
            return Err("That username cannot be saved.".into());
        }
        if self.list()?.iter().any(|l| l.site == host) {
            return Err(format!("There is already a login for {host}."));
        }
        if password.contains(['\n', '\r']) {
            return Err("A password cannot have line breaks.".into());
        }
        self.run(
            &[
                "new",
                "login",
                &format!("username={username}"),
                &format!("url=https://{host}"),
                "password=-",
                &format!("--name={host}"),
                "-v",
                VAULT,
            ],
            Some(password),
        )
        .map(|_| ())
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        self.run(&["rm", id, "-v", VAULT], None).map(|_| ())
    }

    /// What the submit gate needs to read and save logins itself: OpenCode gets it as
    /// `JSA_DEADBOLT`.
    pub fn plugin_config(&self) -> Value {
        let env: serde_json::Map<String, Value> = self
            .environment()
            .into_iter()
            .map(|(k, v)| (k.to_owned(), Value::String(v)))
            .collect();
        json!({
            "bin": self.bin.to_string_lossy(),
            "env": env,
            "key": self.key().to_string_lossy(),
            "vault": VAULT,
        })
    }

    /// Stops the app's Deadbolt daemon, which locks the store.
    pub fn stop(&self) {
        let _ = self.command(&["debug", "daemon", "stop"], None);
    }
}

/// `ls` prints `id<TAB>label<TAB>username` for a login. The assistant names the logins it makes
/// `<company> · <host>`; the person's are named by the host alone.
fn parse_line(line: &str) -> Option<Login> {
    let mut parts = line.split('\t');
    let id = parts.next()?.trim();
    let label = parts.next()?.trim();
    let (company, site) = label.rsplit_once(" · ").unwrap_or(("", label));
    if id.is_empty() || site.is_empty() {
        return None;
    }
    Some(Login {
        id: id.to_owned(),
        company: company.trim().to_owned(),
        site: site.trim().to_owned(),
        username: parts.next().unwrap_or_default().trim().to_owned(),
    })
}

/// The host a person means by "linkedin.com" or a full address: what logins are named by.
pub fn host(site: &str) -> Option<String> {
    let site = site.trim();
    if site.is_empty() {
        return None;
    }
    let with_scheme = if site.contains("://") {
        site.to_owned()
    } else {
        format!("https://{site}")
    };
    let url = url::Url::parse(&with_scheme).ok()?;
    if !matches!(url.scheme(), "https" | "http") {
        return None;
    }
    let host = url.host_str()?.trim_end_matches('.').to_lowercase();
    host.contains('.').then_some(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_from_what_people_type() {
        assert_eq!(host("linkedin.com").as_deref(), Some("linkedin.com"));
        assert_eq!(
            host("https://Acme.wd3.myworkdayjobs.com/en-US/careers/login").as_deref(),
            Some("acme.wd3.myworkdayjobs.com")
        );
        assert_eq!(host(" www.indeed.com/ ").as_deref(), Some("www.indeed.com"));
        assert_eq!(host(""), None);
        assert_eq!(host("localhost"), None);
        assert_eq!(host("ftp://files.example.com"), None);
    }

    #[test]
    fn listing_lines() {
        assert_eq!(
            parse_line("e8e1\tacme.myworkdayjobs.com\tamara@example.com"),
            Some(Login {
                id: "e8e1".into(),
                company: String::new(),
                site: "acme.myworkdayjobs.com".into(),
                username: "amara@example.com".into()
            })
        );
        assert_eq!(
            parse_line("5ae2\tAcme Ltd · acme.wd3.myworkdayjobs.com\ta@b.c"),
            Some(Login {
                id: "5ae2".into(),
                company: "Acme Ltd".into(),
                site: "acme.wd3.myworkdayjobs.com".into(),
                username: "a@b.c".into()
            })
        );
        assert_eq!(parse_line(""), None);
    }

    /// Against the real Deadbolt, in a scratch folder: `JSA_DEADBOLT_BIN=<path> cargo test
    /// logins::tests::real_store -- --ignored`. Leaves nothing running.
    #[test]
    #[ignore]
    fn real_store() {
        let root =
            std::env::temp_dir().join(format!("jsa-logins-{}", uuid::Uuid::new_v4().simple()));
        let paths = Paths::under(root.join("data"), root.clone());
        let logins = Logins::new(&paths).expect("deadbolt");
        logins.ensure().unwrap();
        logins.ensure().unwrap();
        // Locked before anything is saved, adding unlocks it too.
        logins.command(&["lock"], None).unwrap();
        logins
            .add("linkedin.com", "amara@example.com", "pa ss=word")
            .unwrap();
        assert!(logins.add("https://linkedin.com/login", "x", "y").is_err());
        assert!(logins.add("indeed.com", "-", "y").is_err());
        assert!(logins.add("indeed.com", "a\tb", "y").is_err());
        let list = logins.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].site, "linkedin.com");
        assert_eq!(logins.address(&list[0].id).unwrap(), "https://linkedin.com");
        assert_eq!(list[0].username, "amara@example.com");
        // Locked behind the app's back, it unlocks itself.
        logins.command(&["lock"], None).unwrap();
        assert_eq!(logins.password(&list[0].id).unwrap(), "pa ss=word");
        logins.remove(&list[0].id).unwrap();
        assert!(logins.list().unwrap().is_empty());
        logins.stop();
        let _ = std::fs::remove_dir_all(root);
    }
}

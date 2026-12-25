use crate::state::State;
use semver::Version;
use std::time::Duration;

pub const INSTALLED: &str = concat!("v", env!("CARGO_PKG_VERSION"));

#[derive(Debug, PartialEq)]
pub enum Status {
    Idle,
    Checking,
    Current,
    Available(Version),
    Failed,
}

impl Status {
    pub fn label(&self) -> String {
        match self {
            Self::Idle => "Check for updates".into(),
            Self::Checking => "Checking for updates…".into(),
            Self::Current => "J*b Assist is up to date".into(),
            Self::Available(v) => format!("Get v{v}"),
            Self::Failed => "Couldn't check for updates".into(),
        }
    }
}

pub fn check(s: &mut State, manual: bool) {
    let Some(handle) = s.handle.clone() else {
        return;
    };
    if s.update == Status::Checking {
        return;
    }
    s.update = Status::Checking;
    std::thread::spawn(move || {
        let result = latest().unwrap_or(if manual { Status::Failed } else { Status::Idle });
        handle.update(move |s, _| s.update = result);
    });
}

fn latest() -> Option<Status> {
    let release: serde_json::Value =
        ureq::get("https://api.github.com/repos/OpeOginni/job-assist/releases/latest")
            .header("User-Agent", "Jb-Assist")
            .config()
            .timeout_global(Some(Duration::from_secs(10)))
            .build()
            .call()
            .ok()?
            .body_mut()
            .read_json()
            .ok()?;
    compare(release["tag_name"].as_str()?)
}

fn compare(tag: &str) -> Option<Status> {
    let remote = Version::parse(tag.strip_prefix('v')?).ok()?;
    if !remote.pre.is_empty() || !remote.build.is_empty() {
        return None;
    }
    let local = Version::parse(env!("CARGO_PKG_VERSION")).ok()?;
    Some(if remote > local {
        Status::Available(remote)
    } else {
        Status::Current
    })
}

#[test]
fn only_newer_stable_releases_offer_a_download() {
    assert_eq!(compare(INSTALLED), Some(Status::Current));
    assert_eq!(compare("v0.0.0"), Some(Status::Current));
    assert!(matches!(compare("v999.10.0"), Some(Status::Available(_))));
    assert_eq!(compare("v999.10.0-beta.1"), None);
    assert_eq!(compare("v1.0.0/other"), None);
}

//! Where the app keeps things. The person's data is a folder they can see (DECISIONS.md,
//! section 3); OpenCode's own files stay in the system's app-data folder.

use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "J*b Assist";
/// Filesystem-safe folder name (`*` is illegal in Windows paths).
const DATA_DIR_NAME: &str = "Jb Assist";
const LEGACY_DATA_DIR_NAME: &str = "Job Search Assistant";
const DIR_NAME: &str = "JobSearchAssistant";
/// The data folder's subfolder for files only the app and its assistant use. The CV, profile,
/// answers and jobs stay at the top, where the person looks.
pub const APP_FILES: &str = "App files";
/// The files that live in [`APP_FILES`], moved there from the top on start.
const APP_FILE_NAMES: &[&str] = &[
    "cv.raw.txt",
    "cv.tidy.txt",
    "profile.suggested.json",
    "chat.json",
    "chat-action.json",
    "chat-context.json",
    "browse-found.json",
    "known-jobs.json",
    "sources.json",
    "seen.json",
    "settings.json",
    "found.json",
];

#[derive(Clone, Debug)]
pub struct Paths {
    /// The person's data. This is the folder the agent works in.
    pub data: PathBuf,
    /// Skills, agents and plugins, rewritten from the app on every launch.
    pub oc_config: PathBuf,
    /// OpenCode's own data, state and cache, kept apart from any OpenCode the person has.
    pub oc_home: PathBuf,
    /// The job site logins: the app's own Deadbolt store, its settings and its key.
    pub logins: PathBuf,
    pub logs: PathBuf,
}

impl Paths {
    pub fn new() -> Paths {
        // Tests keep everything under one folder.
        if let Some(root) = std::env::var_os("JSA_DATA_DIR").map(PathBuf::from) {
            return Paths::under(root.join("data"), root);
        }
        let data = dirs::home_dir()
            .map(|home| {
                let next = home.join(DATA_DIR_NAME);
                let legacy = home.join(LEGACY_DATA_DIR_NAME);
                if !next.exists() && legacy.is_dir() {
                    legacy
                } else {
                    next
                }
            })
            .unwrap_or_else(|| PathBuf::from(DATA_DIR_NAME));
        let root = dirs::data_dir()
            .map(|d| d.join(DIR_NAME))
            .unwrap_or_else(|| PathBuf::from(DIR_NAME));
        Paths::under(data, root)
    }

    pub(crate) fn under(data: PathBuf, root: PathBuf) -> Paths {
        Paths {
            data,
            oc_config: root.join("opencode").join("config"),
            oc_home: root.join("opencode").join("home"),
            logins: root.join("deadbolt"),
            logs: root.join("logs"),
        }
    }

    pub fn ensure(&self) -> std::io::Result<()> {
        for dir in [
            &self.data.join("jobs"),
            &self.data.join(APP_FILES),
            &self.oc_config,
            &self.oc_home,
            &self.logs,
        ] {
            std::fs::create_dir_all(dir)?;
        }
        // Folders made before there was one for the app's own files. A file that can't move now (open
        // elsewhere on Windows) is tried again next start rather than stopping the app.
        for name in APP_FILE_NAMES {
            let (old, new) = (self.data.join(name), self.data.join(APP_FILES).join(name));
            if old.is_file()
                && !new.exists()
                && let Err(e) = std::fs::rename(&old, &new)
            {
                eprintln!("could not move {} into {APP_FILES}: {e}", old.display());
            }
        }
        Ok(())
    }

    /// A file only the app and its assistant use, in [`APP_FILES`]. One the app keeps for itself
    /// that could not be moved there yet is used where it is, so its history is not lost while it
    /// waits for the next start. The assistant's files are always in [`APP_FILES`], where the
    /// skills look.
    pub fn app_file(&self, name: &str) -> PathBuf {
        let old = self.data.join(name);
        if ["seen.json", "settings.json", "chat.json"].contains(&name) && old.is_file() {
            return old;
        }
        self.data.join(APP_FILES).join(name)
    }

    /// The Assistant's saved chats, beside the logins: outside the data folder, because the agents
    /// may read all of that one and a chat is for nobody but the person.
    pub fn chats(&self) -> PathBuf {
        self.logins.with_file_name("chats")
    }

    pub fn job_dir(&self, id: &str) -> PathBuf {
        self.data.join("jobs").join(id)
    }

    /// Deletes a job's folder, and only when `id` names a folder directly inside `jobs/`.
    pub fn remove_job(&self, id: &str) -> Result<(), String> {
        if !job_id_ok(id) {
            return Err(format!("{id:?} is not a job folder"));
        }
        let jobs = self.data.join("jobs");
        let dir = self.job_dir(id);
        let real = dir.canonicalize().map_err(|e| e.to_string())?;
        if real.parent() != Some(jobs.canonicalize().map_err(|e| e.to_string())?.as_path()) {
            return Err(format!("{} is not inside the jobs folder", dir.display()));
        }
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())
    }
}

/// A job id is one folder name: not empty, no path separators, and not `.`, `..` or hidden.
pub fn job_id_ok(id: &str) -> bool {
    !id.is_empty() && !id.starts_with('.') && !id.contains(['/', '\\', ':', '\0'])
}

/// A helper program shipped with the app (`opencode`, `browse`, `deadbolt`).
/// Order: an override for development, the folder the app runs from, then, in development
/// builds only, the pinned copy `scripts/fetch-sidecars.sh` downloaded into the repository, and
/// last a copy the developer already has installed.
pub fn sidecar(name: &str) -> Option<PathBuf> {
    let exe = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let env = format!("JSA_{}_BIN", name.to_uppercase());
    if let Some(path) = std::env::var_os(env)
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        return Some(path);
    }
    let beside = std::env::current_exe()
        .ok()
        .and_then(|p| p.canonicalize().ok());
    let beside = beside
        .as_deref()
        .and_then(Path::parent)
        .map(|d| d.join(&exe))
        .filter(|p| p.is_file());
    #[cfg(debug_assertions)]
    let beside = beside
        .or_else(|| workspace_sidecar(&exe).filter(|p| p.is_file()))
        .or_else(|| {
            let home = dirs::home_dir()?;
            [
                home.join(".opencode").join("bin").join(&exe),
                home.join(".local").join("bin").join(&exe),
            ]
            .into_iter()
            .find(|p| p.is_file())
        });
    beside
}

/// The target `scripts/fetch-sidecars.sh` names this build's helpers by, on the systems it
/// downloads them for.
#[cfg(any(debug_assertions, test))]
const SIDECAR_TARGET: Option<&str> = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("aarch64-apple-darwin")
} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
    Some("x86_64-apple-darwin")
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some("x86_64-pc-windows-msvc")
} else {
    None
};

/// Where `scripts/fetch-sidecars.sh` puts a helper: `sidecars/<target>/` in the repository.
#[cfg(any(debug_assertions, test))]
fn workspace_sidecar(exe: &str) -> Option<PathBuf> {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent()?;
    Some(workspace.join("sidecars").join(SIDECAR_TARGET?).join(exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_are_windows_safe() {
        const ILLEGAL: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
        assert_eq!(APP_NAME, "J*b Assist");
        for name in [DATA_DIR_NAME, LEGACY_DATA_DIR_NAME, DIR_NAME] {
            assert!(
                !name.chars().any(|c| ILLEGAL.contains(&c)),
                "{name:?} contains a Windows-illegal character"
            );
        }
    }

    #[test]
    fn development_builds_find_the_fetched_helpers() {
        let Some(target) = SIDECAR_TARGET else {
            assert_eq!(workspace_sidecar("opencode"), None);
            return;
        };
        let path = workspace_sidecar("opencode").unwrap();
        let root = path.ancestors().nth(3).unwrap();
        assert_eq!(path, root.join("sidecars").join(target).join("opencode"));
        assert!(
            root.join("Cargo.lock").is_file(),
            "{} is not the workspace",
            root.display()
        );
        let script = std::fs::read_to_string(root.join("scripts/fetch-sidecars.sh")).unwrap();
        assert!(
            script.contains(&format!("\n  {target})")),
            "fetch-sidecars.sh has no {target}"
        );
    }

    #[test]
    fn app_files_move_into_their_folder() {
        let root =
            std::env::temp_dir().join(format!("jsa-paths-{}", uuid::Uuid::new_v4().simple()));
        let paths = Paths::under(root.join("data"), root.clone());
        std::fs::create_dir_all(&paths.data).unwrap();
        for name in ["seen.json", "profile.json", "cv.raw.txt"] {
            std::fs::write(paths.data.join(name), name).unwrap();
        }
        paths.ensure().unwrap();
        assert_eq!(
            std::fs::read_to_string(paths.app_file("seen.json")).unwrap(),
            "seen.json"
        );
        assert!(
            paths.app_file("cv.raw.txt").exists()
                && !paths.data.join("seen.json").exists()
                && !paths.data.join("cv.raw.txt").exists()
        );
        assert!(
            paths.data.join("profile.json").exists(),
            "the person's own files stay at the top"
        );
        let _ = std::fs::remove_dir_all(root);
    }
}

//! Where the app keeps things. The person's data is a folder they can see (DECISIONS.md,
//! section 3); OpenCode's own files stay in the system's app-data folder.

use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "J*b Assist";
/// Filesystem-safe folder name (`*` is illegal in Windows paths).
const DATA_DIR_NAME: &str = "Jb Assist";
const LEGACY_DATA_DIR_NAME: &str = "Job Search Assistant";
const DIR_NAME: &str = "JobSearchAssistant";

#[derive(Clone, Debug)]
pub struct Paths {
    /// The person's data. This is the folder the agent works in.
    pub data: PathBuf,
    /// Skills, agents and plugins, rewritten from the app on every launch.
    pub oc_config: PathBuf,
    /// OpenCode's own data, state and cache, kept apart from any OpenCode the person has.
    pub oc_home: PathBuf,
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

    fn under(data: PathBuf, root: PathBuf) -> Paths {
        Paths {
            data,
            oc_config: root.join("opencode").join("config"),
            oc_home: root.join("opencode").join("home"),
            logs: root.join("logs"),
        }
    }

    pub fn ensure(&self) -> std::io::Result<()> {
        for dir in [
            &self.data.join("jobs"),
            &self.oc_config,
            &self.oc_home,
            &self.logs,
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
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

/// A helper program shipped with the app (`opencode`, `browse`).
/// Order: an override for development, the folder the app runs from, then a copy the
/// developer already has installed.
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
    if let Some(path) = beside
        .as_deref()
        .and_then(Path::parent)
        .map(|d| d.join(&exe))
        .filter(|p| p.is_file())
    {
        return Some(path);
    }
    let home = dirs::home_dir()?;
    [
        home.join(".opencode").join("bin").join(&exe),
        home.join(".local").join("bin").join(&exe),
    ]
    .into_iter()
    .find(|p| p.is_file())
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
}

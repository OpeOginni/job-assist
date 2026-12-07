//! The person's data as plain files the skills can read. See DECISIONS.md, section 3.

use std::path::Path;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::paths::Paths;

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Profile {
    pub target_roles: Vec<String>,
    pub locations: Vec<String>,
    pub seniority: String,
    pub companies: Vec<String>,
    pub avoid: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Job {
    pub id: String,
    pub url: String,
    pub company: String,
    pub title: String,
    pub location: String,
    pub description: String,
    /// `pasted`, or the feed it came from.
    pub source: String,
    pub status: String,
    pub added: String,
    pub history: Vec<HistoryEntry>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct HistoryEntry {
    pub date: String,
    pub status: String,
    pub note: String,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Score {
    pub company: String,
    pub title: String,
    pub location: String,
    pub score: f32,
    pub summary: String,
    pub requirements: Vec<Requirement>,
    pub concerns: Vec<String>,
    pub gaps: Vec<String>,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Requirement {
    pub requirement: String,
    pub importance: String,
    pub basis: String,
    pub posting_quote: Option<String>,
    #[serde(rename = "match")]
    pub matched: String,
    pub evidence: String,
    pub cv_line: Option<u32>,
    pub answer_id: Option<String>,
}

/// One question the person answered. Skills read these before asking again, and a document
/// may cite an answer as the source of a claim.
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Answer {
    pub id: String,
    pub question: String,
    pub answer: String,
    pub date: String,
    pub job_id: Option<String>,
}

impl Score {
    /// The band is computed here so the number and the label can never disagree.
    pub fn band(&self) -> &'static str {
        match self.score {
            s if s >= 4.5 => "Strong match",
            s if s >= 4.0 => "Worth applying",
            s if s >= 3.0 => "Maybe",
            _ => "Skip",
        }
    }

    pub fn check(&self) -> Result<(), String> {
        if self.error.is_some() {
            return Ok(());
        }
        if !(1.0..=5.0).contains(&self.score) {
            return Err(format!("\"score\" must be between 1.0 and 5.0, got {}", self.score));
        }
        if self.title.trim().is_empty() || self.summary.trim().is_empty() {
            return Err("\"title\" and \"summary\" must not be empty".into());
        }
        Ok(())
    }
}

pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // Write beside the target and rename, so a crash never leaves half a file.
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

impl Paths {
    pub fn load_profile(&self) -> Profile {
        read_json(&self.data.join("profile.json")).unwrap_or_default()
    }

    pub fn save_profile(&self, profile: &Profile) -> Result<(), String> {
        write_json(&self.data.join("profile.json"), profile)
    }

    /// The CV as the person wrote it.
    pub fn load_cv(&self) -> String {
        std::fs::read_to_string(self.data.join("cv.txt")).unwrap_or_default()
    }

    /// Saves the CV twice: as written, and with numbered lines (`cv.md`) so a generated
    /// document can point at the exact line a claim comes from.
    pub fn save_cv(&self, text: &str) -> Result<(), String> {
        let numbered: String = text.lines().enumerate().map(|(i, line)| format!("[{}] {}\n", i + 1, line.trim_end())).collect();
        std::fs::write(self.data.join("cv.txt"), text).map_err(|e| e.to_string())?;
        std::fs::write(self.data.join("cv.md"), numbered).map_err(|e| e.to_string())
    }

    pub fn load_answers(&self) -> Vec<Answer> {
        read_json(&self.data.join("answers.json")).unwrap_or_default()
    }

    pub fn add_answer(&self, question: &str, answer: &str, job_id: Option<String>) -> Result<(), String> {
        let mut answers = self.load_answers();
        let id = format!("a{}", answers.len() + 1);
        answers.push(Answer { id, question: question.into(), answer: answer.into(), date: today(), job_id });
        write_json(&self.data.join("answers.json"), &answers)
    }

    pub fn save_job(&self, job: &Job) -> Result<(), String> {
        write_json(&self.job_dir(&job.id).join("job.json"), job)
    }

    pub fn load_score(&self, job_id: &str) -> Result<Score, String> {
        read_json(&self.job_dir(job_id).join("score.json"))
    }

    /// Every job, newest first.
    pub fn load_jobs(&self) -> Vec<(Job, Option<Score>)> {
        let Ok(entries) = std::fs::read_dir(self.data.join("jobs")) else { return Vec::new() };
        let mut jobs: Vec<(Job, Option<Score>)> = entries
            .flatten()
            .filter_map(|entry| read_json::<Job>(&entry.path().join("job.json")).ok())
            .map(|job| {
                let score = self.load_score(&job.id).ok();
                (job, score)
            })
            .collect();
        jobs.sort_by(|a, b| b.0.added.cmp(&a.0.added).then(b.0.id.cmp(&a.0.id)));
        jobs
    }
}

pub fn split_list(text: &str) -> Vec<String> {
    text.split([',', '\n']).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

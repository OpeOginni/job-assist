//! The person's data as plain files the skills can read. See DECISIONS.md, section 3.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use serde_json::Value;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::paths::Paths;

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Profile {
    pub target_roles: Vec<String>,
    /// Other names employers use for the same roles ("Registered Nurse" for "Staff Nurse").
    /// Postings are matched against these too.
    pub other_titles: Vec<String>,
    pub locations: Vec<String>,
    pub seniority: String,
    pub companies: Vec<String>,
    pub avoid: Vec<String>,
    /// Job sites to watch: the https links of search results pages the person saved, on any site.
    /// Pages on LinkedIn, Indeed and Google, and the bare names an older version saved
    /// ("linkedin", "indeed"), are skipped (DECISIONS.md, section 1a).
    pub sites: Vec<String>,
}

impl Profile {
    /// The roles and their other names, for matching postings.
    pub fn all_titles(&self) -> Vec<String> {
        self.target_roles
            .iter()
            .chain(&self.other_titles)
            .cloned()
            .collect()
    }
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
    pub status: Status,
    pub added: String,
    pub history: Vec<HistoryEntry>,
    /// Where the application form is, when the feed says.
    pub apply_url: String,
    /// Kept at the top of the Jobs list.
    pub pinned: bool,
    /// The conversation that filled the application form, so handing it over or submitting it
    /// happens in the same conversation and browser tab.
    pub apply_session: String,
    /// The form was given to the person or the assistant to send at least once, so it may have
    /// gone. It is never sent automatically after that.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub send_tried: bool,
    /// Conversations about the job that older versions kept, deleted with it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sessions: Vec<String>,
    /// Optional employer logo image URL, supplied by the assistant when reading the posting.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub logo_url: String,
}

/// Where a job stands, kept in `job.json` as the snake_case name.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Found,
    Scored,
    Unreadable,
    Failed,
    /// CV and letter ready.
    Ready,
    /// The form is filled and waits for the person.
    Filled,
    Sent,
    // Set by the person.
    Applied,
    Interview,
    Offer,
    Rejected,
    NotForMe,
    /// Pasted, not checked yet. A status this version does not know reads as this too.
    #[default]
    #[serde(other)]
    New,
}

impl Job {
    pub fn marked_applied(&self) -> bool {
        self.status == Status::Applied
            || self
                .history
                .iter()
                .any(|entry| entry.status == Status::Applied.as_str())
    }
}

impl Status {
    /// Statuses a person sets by hand, with the menu's words.
    pub const HAND: [(Status, &str); 5] = [
        (Status::Applied, "Applied"),
        (Status::Interview, "Interview"),
        (Status::Offer, "Offer"),
        (Status::Rejected, "Rejected"),
        (Status::NotForMe, "Not for me"),
    ];

    /// Says where an application stands, set by the person or by applying, rather than where
    /// checking the job got to.
    pub fn hand_set(self) -> bool {
        !matches!(
            self,
            Status::New | Status::Found | Status::Scored | Status::Unreadable | Status::Failed
        )
    }

    /// The name `job.json` and the history use.
    pub fn as_str(self) -> &'static str {
        match self {
            Status::New => "new",
            Status::Found => "found",
            Status::Scored => "scored",
            Status::Unreadable => "unreadable",
            Status::Failed => "failed",
            Status::Ready => "ready",
            Status::Filled => "filled",
            Status::Sent => "sent",
            Status::Applied => "applied",
            Status::Interview => "interview",
            Status::Offer => "offer",
            Status::Rejected => "rejected",
            Status::NotForMe => "not_for_me",
        }
    }

    /// In words, for lists.
    pub fn words(self) -> &'static str {
        match self {
            Status::New => "Not checked yet",
            Status::Found => "Found, not checked yet",
            Status::Scored => "Checked",
            Status::Unreadable => "Needs checking",
            Status::Failed => "Check did not finish",
            Status::Ready => "CV and letter ready",
            Status::Filled => "Form filled, waiting for you",
            Status::Sent | Status::Applied => "Sent",
            Status::Interview => "Interview",
            Status::Offer => "Offer",
            Status::Rejected => "Rejected",
            Status::NotForMe => "Not for me",
        }
    }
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
    pub logo_url: Option<String>,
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
            _ => "Not a fit",
        }
    }

    pub fn check(&self) -> Result<(), String> {
        if let Some(error) = &self.error {
            // The reason is what the person sees.
            if error.trim().is_empty() {
                return Err("\"error\" must say why the posting could not be read".into());
            }
            return Ok(());
        }
        if !(1.0..=5.0).contains(&self.score) {
            return Err(format!(
                "\"score\" must be between 1.0 and 5.0, got {}",
                self.score
            ));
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
    write_text(path, &text)
}

/// Writes beside the target and renames, so a crash or quit never leaves half a file.
pub fn write_text(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    replace_file(path, text.as_bytes())
}

/// Like `write_json`, but only into a folder that is already there: a job deleted meanwhile is
/// not made again.
pub fn write_json_in_place<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    replace_file(path, text.as_bytes())
}

/// Writes a temporary file with a name no other write shares, then renames it over `path`.
/// Fails when the folder is gone.
pub fn replace_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = temp_name(path);
    if let Err(e) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("{}: {e}", path.display()));
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

fn temp_name(path: &Path) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(
        ".{}-{}.tmp",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    PathBuf::from(tmp)
}

/// A list file (`answers.json`, `seen.json`), empty when there is none yet. A file that cannot be
/// read is an error, never an empty list, so a bad read cannot wipe it on the next write.
fn read_list<T: DeserializeOwned>(path: &Path) -> Result<Vec<T>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Said when `profile.json` is there but cannot be read.
pub const PROFILE_UNREAD: &str = "Your saved job search could not be read, so nothing was changed. The file (profile.json, in your folder) is as it was.";

/// Held around every read-change-write of a `job.json`, so two changes never undo each other.
static JOB_LOCK: Mutex<()> = Mutex::new(());
/// The same for `answers.json`.
static ANSWERS_LOCK: Mutex<()> = Mutex::new(());
/// The same for `seen.json`: a find, a chat search and a pasted link can all mark postings at once.
static SEEN_LOCK: Mutex<()> = Mutex::new(());
/// The same for `profile.json`: a CV import fills it on a thread while the person can save edits.
static PROFILE_LOCK: Mutex<()> = Mutex::new(());

fn lock(m: &Mutex<()>) -> MutexGuard<'_, ()> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Paths {
    /// The profile to read from. One that cannot be read shows as empty: before changing it, use
    /// [`Self::profile_to_change`].
    pub fn load_profile(&self) -> Profile {
        self.profile_to_change().unwrap_or_default()
    }

    /// The profile to change and save again: empty only when there is none yet. One that cannot be
    /// read is an error, so saving can never replace it with an empty one.
    pub fn profile_to_change(&self) -> Result<Profile, String> {
        let path = self.data.join("profile.json");
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).map_err(|_| PROFILE_UNREAD.to_owned()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Profile::default()),
            Err(_) => Err(PROFILE_UNREAD.to_owned()),
        }
    }

    /// Keeps a copy of the profile as it is on disk, beside it, before the person saves over one
    /// the app could not read. Copies made before are never replaced.
    pub fn keep_unread_profile(&self) -> Result<(), String> {
        let path = self.data.join("profile.json");
        if !path.exists() {
            return Ok(());
        }
        let copy = (1..)
            .map(|n| self.data.join(format!("profile (not read {n}).json")))
            .find(|p| !p.exists())
            .expect("there is always a next number");
        std::fs::copy(&path, copy)
            .map(drop)
            .map_err(|e| format!("The old file could not be kept: {e}"))
    }

    /// Saves the whole profile, over one that could not be read too. To change part of it, use
    /// [`Self::update_profile`].
    pub fn save_profile(&self, profile: &Profile) -> Result<(), String> {
        let _guard = lock(&PROFILE_LOCK);
        write_json(&self.data.join("profile.json"), profile)
    }

    /// Reads, changes and writes `profile.json` while no other change can, so two changes never
    /// undo each other. `change` says whether it changed anything; nothing is written when it did
    /// not. A profile that cannot be read is an error, as in [`Self::profile_to_change`].
    pub fn update_profile(
        &self,
        change: impl FnOnce(&mut Profile) -> bool,
    ) -> Result<Profile, String> {
        let _guard = lock(&PROFILE_LOCK);
        let mut profile = self.profile_to_change()?;
        if change(&mut profile) {
            write_json(&self.data.join("profile.json"), &profile)?;
        }
        Ok(profile)
    }

    /// The CV as the person wrote it.
    pub fn load_cv(&self) -> String {
        std::fs::read_to_string(self.data.join("cv.txt")).unwrap_or_default()
    }

    /// Saves the CV twice: as written, and with numbered lines (`cv.md`) so a generated
    /// document can point at the exact line a claim comes from.
    pub fn save_cv(&self, text: &str) -> Result<(), String> {
        let numbered: String = text
            .lines()
            .enumerate()
            .map(|(i, line)| format!("[{}] {}\n", i + 1, line.trim_end()))
            .collect();
        write_text(&self.data.join("cv.txt"), text)?;
        write_text(&self.data.join("cv.md"), &numbered)
    }

    pub fn load_answers(&self) -> Vec<Answer> {
        read_json(&self.data.join("answers.json")).unwrap_or_default()
    }

    fn last_answer(&self, answers: &[Answer]) -> Result<u64, String> {
        let file = self.app_file("last-answer.json");
        let saved: u64 = if file.try_exists().map_err(|e| e.to_string())? {
            read_json(&file)?
        } else {
            0
        };
        Ok(answers
            .iter()
            .filter_map(|a| a.id.strip_prefix('a')?.parse().ok())
            .fold(saved, u64::max))
    }

    /// Keeps an answer. A file that cannot be read is an error, never an empty list, so a bad
    /// read cannot wipe the answers. The same answer to the same question for the same job is
    /// kept once.
    pub fn add_answer(
        &self,
        question: &str,
        answer: &str,
        job_id: Option<String>,
    ) -> Result<Option<String>, String> {
        let _guard = lock(&ANSWERS_LOCK);
        let path = self.data.join("answers.json");
        let mut answers: Vec<Answer> = read_list(&path)?;
        if answers
            .iter()
            .any(|a| a.question == question && a.answer == answer && a.job_id == job_id)
        {
            return Ok(None);
        }
        let next = self
            .last_answer(&answers)?
            .checked_add(1)
            .ok_or("No more answer IDs available.")?;
        write_json(&self.app_file("last-answer.json"), &next)?;
        let id = format!("a{next}");
        answers.push(Answer {
            id: id.clone(),
            question: question.into(),
            answer: answer.into(),
            date: today(),
            job_id,
        });
        write_json(&path, &answers).map(|_| Some(id))
    }

    /// Changes a saved answer's words, or removes it with `None`. A file that cannot be read is
    /// an error, as in [`Self::add_answer`].
    pub fn change_answer(&self, id: &str, words: Option<&str>) -> Result<(), String> {
        let _guard = lock(&ANSWERS_LOCK);
        let path = self.data.join("answers.json");
        let mut answers: Vec<Answer> = read_list(&path)?;
        match words {
            Some(words) => {
                let answer = answers.iter_mut().find(|a| a.id == id);
                answer.ok_or("That answer was deleted.")?.answer = words.to_owned();
            }
            None => {
                // Older installs have no counter, and a CV may still cite the deleted ID.
                write_json(
                    &self.app_file("last-answer.json"),
                    &self.last_answer(&answers)?,
                )?;
                answers.retain(|a| a.id != id);
            }
        }
        write_json(&path, &answers)
    }

    pub fn save_job(&self, job: &Job) -> Result<(), String> {
        if !crate::paths::job_id_ok(&job.id) {
            return Err(format!("{:?} is not a job folder", job.id));
        }
        let _guard = lock(&JOB_LOCK);
        write_json(&self.job_dir(&job.id).join("job.json"), job)
    }

    /// Reads, changes and writes a job's `job.json` while no other change can. Fails when the
    /// job is gone, and never makes its folder again.
    pub fn update_job(&self, id: &str, change: impl FnOnce(&mut Job)) -> Result<Job, String> {
        let _guard = lock(&JOB_LOCK);
        let mut job = self.load_job(id)?;
        change(&mut job);
        write_json_in_place(&self.job_dir(id).join("job.json"), &job)?;
        Ok(job)
    }

    /// The job in folder `id`. Its id is the folder's name, whatever `job.json` says, so a copied
    /// or edited file can never point the app at another folder.
    pub fn load_job(&self, id: &str) -> Result<Job, String> {
        if !crate::paths::job_id_ok(id) {
            return Err(format!("{id:?} is not a job folder"));
        }
        let mut job: Job = read_json(&self.job_dir(id).join("job.json"))?;
        job.id = id.to_owned();
        Ok(job)
    }

    /// A free folder name for a new job: employer and role, or `Job` while they are unknown.
    pub fn new_job_id(&self, company: &str, title: &str) -> String {
        loop {
            let id = job_folder_name(company, title);
            if !self.job_dir(&id).exists() {
                return id;
            }
        }
    }

    /// A job added before its employer and role were known gets a readable name once they are.
    /// Returns the new id when the folder was renamed.
    pub fn rename_job(&self, job: &mut Job) -> Result<Option<String>, String> {
        let placeholder = job
            .id
            .strip_prefix("Job-")
            .is_some_and(|rest| rest.len() == 4);
        if !placeholder || (slug(&job.company).is_empty() && slug(&job.title).is_empty()) {
            return Ok(None);
        }
        let old = job.id.clone();
        let new = self.new_job_id(&job.company, &job.title);
        let _guard = lock(&ANSWERS_LOCK);
        let mut answers: Vec<Answer> = read_list(&self.data.join("answers.json"))?;
        let _jobs = lock(&JOB_LOCK);
        std::fs::rename(self.job_dir(&old), self.job_dir(&new)).map_err(|e| e.to_string())?;
        job.id = new.clone();
        let result =
            write_json_in_place(&self.job_dir(&new).join("job.json"), job).and_then(|_| {
                let mut changed = false;
                for answer in answers
                    .iter_mut()
                    .filter(|a| a.job_id.as_deref() == Some(old.as_str()))
                {
                    answer.job_id = Some(new.clone());
                    changed = true;
                }
                if changed {
                    write_json(&self.data.join("answers.json"), &answers)?;
                }
                Ok(())
            });
        if let Err(e) = result {
            std::fs::rename(self.job_dir(&new), self.job_dir(&old))
                .map_err(|err| format!("{e}. Could not restore {old}: {err}"))?;
            job.id = old;
            return Err(e);
        }
        Ok(Some(new))
    }

    /// `Job posting.txt`, for the person to read. Only written when the posting text is known.
    pub fn write_posting(&self, job: &Job) -> Result<(), String> {
        if job.description.trim().is_empty() {
            return Ok(());
        }
        let mut text = String::new();
        for line in [&job.title, &job.company, &job.location, &job.url] {
            if !line.trim().is_empty() {
                text.push_str(line.trim());
                text.push('\n');
            }
        }
        text.push('\n');
        text.push_str(job.description.trim());
        text.push('\n');
        std::fs::write(self.job_dir(&job.id).join("Job posting.txt"), text)
            .map_err(|e| e.to_string())
    }

    pub fn load_seen(&self) -> Vec<String> {
        read_json(&self.app_file("seen.json")).unwrap_or_default()
    }

    /// Adds these postings to `seen.json`, so a deleted job is not found again.
    pub fn mark_seen<'a>(&self, urls: impl IntoIterator<Item = &'a str>) -> Result<(), String> {
        let _guard = lock(&SEEN_LOCK);
        let mut seen: Vec<String> = read_list(&self.app_file("seen.json"))?;
        let before = seen.len();
        for key in urls.into_iter().map(jsa_feeds::dedupe_key) {
            if !seen.contains(&key) {
                seen.push(key);
            }
        }
        if seen.len() == before {
            return Ok(());
        }
        write_json(&self.app_file("seen.json"), &seen)
    }

    /// Jobs whose files hold every word of the query, ignoring case, newest first.
    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        let words: Vec<String> = query.split_whitespace().map(lower).collect();
        if words.is_empty() {
            return Vec::new();
        }
        self.load_jobs()
            .into_iter()
            .filter_map(|(job, _)| {
                let dir = self.job_dir(&job.id);
                // In the order a match is reported: what was sent first.
                let texts: Vec<(&'static str, String)> = [
                    ("what was sent", "What was sent.txt"),
                    ("what was sent", "application.json"),
                    ("your cover letter", "letter.json"),
                    ("your CV", "cv.json"),
                    ("the posting", "Job posting.txt"),
                    ("the posting", "job.json"),
                ]
                .into_iter()
                .filter_map(|(label, name)| {
                    readable_text(&dir.join(name)).map(|text| (label, text))
                })
                .collect();
                let all = lower(
                    &texts
                        .iter()
                        .map(|(_, t)| t.as_str())
                        .collect::<Vec<_>>()
                        .join(" "),
                );
                if !words.iter().all(|w| all.contains(w.as_str())) {
                    return None;
                }
                // The file holding the most of the words; the earlier one on a tie.
                let (label, text) = texts.iter().rev().max_by_key(|(_, t)| {
                    let t = lower(t);
                    words.iter().filter(|w| t.contains(w.as_str())).count()
                })?;
                let (snippet, matches) = snippet(text, &words);
                Some(SearchHit {
                    job_id: job.id,
                    file: label,
                    snippet,
                    matches,
                })
            })
            .collect()
    }
}

/// One job found by [`Paths::search`].
#[derive(Clone, Debug, PartialEq)]
pub struct SearchHit {
    pub job_id: String,
    /// "what was sent", "your cover letter", "your CV" or "the posting".
    pub file: &'static str,
    /// About 120 characters around the first match.
    pub snippet: String,
    /// Byte ranges of the query's words in `snippet`.
    pub matches: Vec<std::ops::Range<usize>>,
}

/// Lowercase one character at a time, so character positions stay the same.
fn lower(text: &str) -> String {
    text.chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect()
}

/// A file's words for searching: the text of a text file, the string values of a JSON file,
/// with runs of white space made single spaces.
fn readable_text(path: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(path).ok()?;
    let text = if path.extension().is_some_and(|e| e == "json") {
        let mut parts = Vec::new();
        collect_strings(&serde_json::from_str(&raw).ok()?, &mut parts);
        parts.join(" · ")
    } else {
        raw
    };
    Some(text.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn collect_strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(s) if !s.trim().is_empty() => out.push(s.clone()),
        Value::Array(items) => items.iter().for_each(|v| collect_strings(v, out)),
        Value::Object(map) => map.values().for_each(|v| collect_strings(v, out)),
        _ => {}
    }
}

/// About 120 characters of `text` around the first word found, and where each word sits in it.
fn snippet(text: &str, words: &[String]) -> (String, Vec<std::ops::Range<usize>>) {
    let chars: Vec<char> = text.chars().collect();
    let low: Vec<char> = lower(text).chars().collect();
    let find = |word: &[char], from: usize| {
        (from..=low.len().saturating_sub(word.len())).find(|&i| low[i..].starts_with(word))
    };
    let words: Vec<Vec<char>> = words.iter().map(|w| w.chars().collect()).collect();
    let first = words.iter().filter_map(|w| find(w, 0)).min().unwrap_or(0);
    let mut start = first.saturating_sub(40);
    let end = (start + 120).min(chars.len());
    start = end.saturating_sub(120).min(start);
    // Start and end on a word boundary when one is near.
    let start = if start == 0 {
        0
    } else {
        (start..first)
            .find(|&i| chars[i - 1] == ' ')
            .unwrap_or(start)
    };
    let end = if end == chars.len() {
        end
    } else {
        (first..end)
            .rev()
            .find(|&i| chars[i] == ' ')
            .filter(|&i| i > first + 20)
            .unwrap_or(end)
    };
    let prefix = if start > 0 { "…" } else { "" };
    let mut snippet: String = prefix.to_owned();
    snippet.extend(&chars[start..end]);
    if end < chars.len() {
        snippet.push('…');
    }
    // Byte offset in `snippet` of character `i` of `text`.
    let byte =
        |i: usize| prefix.len() + chars[start..i].iter().map(|c| c.len_utf8()).sum::<usize>();
    let mut matches = Vec::new();
    for word in &words {
        let mut from = start;
        while let Some(i) = find(word, from).filter(|&i| i + word.len() <= end) {
            matches.push(byte(i)..byte(i + word.len()));
            from = i + word.len().max(1);
        }
    }
    matches.sort_by_key(|r| r.start);
    (snippet, matches)
}

/// A job's folder name: employer and role in letters, digits and dashes, then four random
/// characters, such as `Stripe-Data-Analyst-3f2a`. `Job-3f2a` while both are unknown.
pub fn job_folder_name(company: &str, title: &str) -> String {
    let mut name = [slug(company), slug(title)]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if name.len() > 60 {
        name.truncate(60);
        name = name.trim_end_matches('-').to_owned();
    }
    if name.is_empty() {
        name = "Job".into();
    }
    let random = uuid::Uuid::new_v4().simple().to_string();
    format!("{name}-{}", &random[..4])
}

/// Words of `text` in ASCII letters and digits, joined by dashes. Accented Latin letters lose
/// their accents; other letters are dropped.
fn slug(text: &str) -> String {
    let mut ascii = String::new();
    for c in text.chars() {
        match c {
            c if c.is_ascii_alphanumeric() => ascii.push(c),
            'à'..='å' | 'ā' | 'ă' | 'ą' => ascii.push('a'),
            'À'..='Å' | 'Ā' | 'Ă' | 'Ą' => ascii.push('A'),
            'æ' => ascii.push_str("ae"),
            'Æ' => ascii.push_str("AE"),
            'ç' | 'ć' | 'č' => ascii.push('c'),
            'Ç' | 'Ć' | 'Č' => ascii.push('C'),
            'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' => ascii.push('e'),
            'È'..='Ë' | 'Ē' | 'Ė' | 'Ę' | 'Ě' => ascii.push('E'),
            'ì'..='ï' | 'ī' | 'ı' => ascii.push('i'),
            'Ì'..='Ï' | 'Ī' | 'İ' => ascii.push('I'),
            'ñ' | 'ń' | 'ň' => ascii.push('n'),
            'Ñ' | 'Ń' | 'Ň' => ascii.push('N'),
            'ò'..='ö' | 'ø' | 'ō' | 'ő' => ascii.push('o'),
            'Ò'..='Ö' | 'Ø' | 'Ō' | 'Ő' => ascii.push('O'),
            'œ' => ascii.push_str("oe"),
            'Œ' => ascii.push_str("OE"),
            'ß' => ascii.push_str("ss"),
            'ś' | 'š' | 'ş' => ascii.push('s'),
            'Ś' | 'Š' | 'Ş' => ascii.push('S'),
            'ù'..='ü' | 'ū' | 'ů' | 'ű' => ascii.push('u'),
            'Ù'..='Ü' | 'Ū' | 'Ů' | 'Ű' => ascii.push('U'),
            'ý' | 'ÿ' => ascii.push('y'),
            'Ý' => ascii.push('Y'),
            'ź' | 'ż' | 'ž' => ascii.push('z'),
            'Ź' | 'Ż' | 'Ž' => ascii.push('Z'),
            'ł' => ascii.push('l'),
            'Ł' => ascii.push('L'),
            'đ' | 'ð' => ascii.push('d'),
            'Đ' | 'Ð' => ascii.push('D'),
            'þ' => ascii.push_str("th"),
            'Þ' => ascii.push_str("Th"),
            c if c.is_alphabetic() => {}
            _ => ascii.push(' '),
        }
    }
    ascii.split_whitespace().collect::<Vec<_>>().join("-")
}

/// What the applying agent wrote about one application form (`application.json`, see the
/// `ja-apply` skill). Unknown keys are kept when the app writes it back.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Application {
    pub url: String,
    /// `filled`, `needs_person`, `handed_over`, `submitted` or `failed`.
    pub state: String,
    pub fields: Vec<SentField>,
    pub left_for_you: Vec<LeftField>,
    pub screenshot: Option<String>,
    /// `person` or `assistant`.
    pub submitted_by: Option<String>,
    pub submitted_at: Option<String>,
    pub confirmation: Option<String>,
    #[serde(flatten)]
    pub other: serde_json::Map<String, Value>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct SentField {
    pub label: String,
    pub value: String,
    pub kind: String,
    pub source: String,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct LeftField {
    pub label: String,
    pub reason: String,
}

/// Turns the job's `application.json` into `What was sent.txt`: the date, the link, every field
/// with its value, then what was left for the person.
pub fn write_what_was_sent(job_dir: &Path) -> Result<(), String> {
    let app: Application = read_json(&job_dir.join("application.json"))?;
    let date = app
        .submitted_at
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(today);
    let mut text = format!("Date: {date}\nLink: {}\n", app.url);
    match app.submitted_by.as_deref() {
        Some("assistant") => text.push_str("Submitted by: the assistant\n"),
        Some("person") => text.push_str("Submitted by: you\n"),
        _ => {}
    }
    if let Some(c) = app
        .confirmation
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
    {
        text.push_str(&format!("Confirmation: {c}\n"));
    }
    text.push('\n');
    for field in &app.fields {
        text.push_str(&format!("{}: {}\n", field.label.trim(), field.value.trim()));
    }
    if !app.left_for_you.is_empty() {
        text.push_str("\nLeft for you:\n");
        for left in &app.left_for_you {
            text.push_str(&format!("{}: {}\n", left.label.trim(), left.reason.trim()));
        }
    }
    replace_file(&job_dir.join("What was sent.txt"), text.as_bytes())
}

impl Paths {
    pub fn load_score(&self, job_id: &str) -> Result<Score, String> {
        read_json(&self.job_dir(job_id).join("score.json"))
    }

    /// Every job, newest first.
    pub fn load_jobs(&self) -> Vec<(Job, Option<Score>)> {
        let Ok(entries) = std::fs::read_dir(self.data.join("jobs")) else {
            return Vec::new();
        };
        let mut jobs: Vec<(Job, Option<Score>)> = entries
            .flatten()
            .filter_map(|entry| self.load_job(entry.file_name().to_str()?).ok())
            .map(|job| {
                let score = self.load_score(&job.id).ok();
                (job, score)
            })
            .collect();
        jobs.sort_by(|a, b| b.0.added.cmp(&a.0.added).then(b.0.id.cmp(&a.0.id)));
        jobs
    }
}

/// The town of an address: "Lagos" of "Lagos, Nigeria". Lists are kept as text split on commas, so the
/// whole address would become two places and widen the search to the country.
pub fn town(address: &str) -> String {
    address.split(',').next().unwrap_or_default().trim().into()
}

pub fn split_list(text: &str) -> Vec<String> {
    text.split([',', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_paths() -> Paths {
        let root =
            std::env::temp_dir().join(format!("jsa-store-{}", uuid::Uuid::new_v4().simple()));
        let paths = Paths {
            data: root.join("data"),
            oc_config: root.join("opencode/config"),
            oc_home: root.join("opencode/home"),
            logins: root.join("deadbolt"),
            logs: root.join("logs"),
        };
        paths.ensure().unwrap();
        paths
    }

    fn allowed(id: &str) -> bool {
        !id.is_empty()
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    }

    #[test]
    fn folder_names() {
        let id = job_folder_name("Stripe", "Data Analyst");
        assert!(
            id.starts_with("Stripe-Data-Analyst-") && id.len() == "Stripe-Data-Analyst-".len() + 4,
            "{id}"
        );
        let id = job_folder_name("Société Générale", "Ingénieur (H/F) – Zürich · 日本");
        assert!(
            id.starts_with("Societe-Generale-Ingenieur-H-F-Zurich-"),
            "{id}"
        );
        assert!(allowed(&id), "{id}");
        assert!(job_folder_name("", "").starts_with("Job-"));
        assert!(job_folder_name("日本", "").starts_with("Job-"));
        let long = job_folder_name(
            "A very long employer name that goes on",
            "Senior Principal Staff Engineer of Things",
        );
        assert!(
            allowed(&long) && long.len() <= 65 && !long.contains("--"),
            "{long}"
        );
    }

    #[test]
    fn rename_follows_employer_and_role() {
        let paths = temp_paths();
        let id = paths.new_job_id("", "");
        let mut job = Job {
            id: id.clone(),
            url: "https://example.com/1".into(),
            ..Job::default()
        };
        paths.save_job(&job).unwrap();
        paths.add_answer("Visa?", "No", Some(id.clone())).unwrap();
        assert_eq!(
            paths.rename_job(&mut job).unwrap(),
            None,
            "nothing known yet"
        );
        job.company = "Acme".into();
        job.title = "Data Analyst".into();
        let file = paths.data.join("answers.json");
        let answers = std::fs::read(&file).unwrap();
        std::fs::write(&file, "[").unwrap();
        assert!(paths.rename_job(&mut job).is_err());
        assert_eq!(job.id, id);
        assert!(paths.load_job(&id).is_ok());
        std::fs::write(&file, answers).unwrap();
        let new = paths.rename_job(&mut job).unwrap().unwrap();
        assert!(new.starts_with("Acme-Data-Analyst-"), "{new}");
        assert!(!paths.job_dir(&id).exists());
        assert_eq!(paths.load_job(&new).unwrap().id, new);
        assert_eq!(
            paths.load_answers()[0].job_id.as_deref(),
            Some(new.as_str())
        );
        assert_eq!(
            paths.rename_job(&mut job).unwrap(),
            None,
            "a readable name stays"
        );
    }

    #[test]
    fn job_ids_come_from_folders() {
        let paths = temp_paths();
        let real = Job {
            id: "Acme-Data-Analyst-0001".into(),
            title: "Data Analyst".into(),
            ..Job::default()
        };
        paths.save_job(&real).unwrap();
        let keep = paths.data.join("keep.txt");
        std::fs::write(&keep, "the person's file").unwrap();
        let outside =
            std::env::temp_dir().join(format!("jsa-outside-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&outside).unwrap();
        // job.json files whose id points somewhere else, each in its own folder.
        let bad = [
            "",
            "..",
            "../foo",
            outside.to_str().unwrap(),
            "Acme-Data-Analyst-0001",
        ];
        for (i, id) in bad.iter().enumerate() {
            let dir = paths.job_dir(&format!("Bad-{i}"));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join("job.json"),
                serde_json::to_string(&Job {
                    id: (*id).into(),
                    ..Job::default()
                })
                .unwrap(),
            )
            .unwrap();
        }
        let ids: Vec<String> = paths
            .load_jobs()
            .into_iter()
            .map(|(job, _)| job.id)
            .collect();
        assert_eq!(ids.len(), 6);
        for (i, _) in bad.iter().enumerate() {
            assert!(ids.contains(&format!("Bad-{i}")), "{ids:?}");
        }
        // A duplicated folder deletes only itself.
        paths.remove_job("Bad-4").unwrap();
        assert!(
            paths.job_dir("Acme-Data-Analyst-0001").exists() && !paths.job_dir("Bad-4").exists()
        );
        for id in [
            "",
            ".",
            "..",
            "../foo",
            "/tmp/x",
            outside.to_str().unwrap(),
            "a/b",
            "a\\b",
        ] {
            assert!(paths.remove_job(id).is_err(), "{id:?}");
            assert!(paths.load_job(id).is_err(), "{id:?}");
        }
        assert!(keep.exists() && paths.data.join("jobs").exists() && outside.exists());
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn what_was_sent() {
        let paths = temp_paths();
        let dir = paths.job_dir("Acme-Data-Analyst-0001");
        std::fs::create_dir_all(&dir).unwrap();
        let sample = r#"{
          "url": "https://jobs.example.com/acme/123/apply",
          "state": "submitted",
          "fields": [
            { "label": "Email", "value": "amara.okafor@example.com", "kind": "text", "source": "cv:2" },
            { "label": "Right to work in the UK", "value": "No", "kind": "choice", "source": "answer:a7" },
            { "label": "CV / Resume", "value": "cv.pdf", "kind": "file", "source": "file:cv.pdf" }
          ],
          "left_for_you": [{ "label": "I agree to the privacy policy", "reason": "Legal tick-box: yours to tick." }],
          "screenshot": "jobs/123/application.png",
          "submitted_by": "person",
          "submitted_at": "2026-12-01",
          "confirmation": "Thanks"
        }"#;
        std::fs::write(dir.join("application.json"), sample).unwrap();
        write_what_was_sent(&dir).unwrap();
        let text = std::fs::read_to_string(dir.join("What was sent.txt")).unwrap();
        assert_eq!(
            text,
            "Date: 2026-12-01\nLink: https://jobs.example.com/acme/123/apply\nSubmitted by: you\nConfirmation: Thanks\n\nEmail: amara.okafor@example.com\nRight to work in the UK: No\nCV / Resume: cv.pdf\n\nLeft for you:\nI agree to the privacy policy: Legal tick-box: yours to tick.\n"
        );
    }

    #[test]
    fn seen_list() {
        let paths = temp_paths();
        let url = "https://boards.greenhouse.io/acme/jobs/12345";
        paths.mark_seen([url]).unwrap();
        paths
            .mark_seen([
                url,
                "https://job-boards.greenhouse.io/acme/jobs/12345?utm_source=x",
            ])
            .unwrap();
        assert_eq!(
            paths.load_seen(),
            [jsa_feeds::dedupe_key(url)],
            "same posting, other link"
        );
    }

    #[test]
    fn old_job_files_still_load() {
        let paths = temp_paths();
        let dir = paths.job_dir("Acme-Analyst-0001");
        std::fs::create_dir_all(&dir).unwrap();
        for (written, status) in [
            ("not_for_me", Status::NotForMe),
            ("scored", Status::Scored),
            ("", Status::New),
            ("replied", Status::New),
        ] {
            let text = format!(
                r#"{{"id":"x","status":"{written}","sessions":["ses_1"],"apply_session":"ses_2"}}"#
            );
            std::fs::write(dir.join("job.json"), text).unwrap();
            let job = paths.load_job("Acme-Analyst-0001").unwrap();
            assert_eq!((job.status, job.apply_session.as_str()), (status, "ses_2"));
            assert_eq!(job.sessions, ["ses_1"]);
        }
        assert_eq!(
            serde_json::to_value(Status::NotForMe).unwrap(),
            "not_for_me"
        );
    }

    #[test]
    fn search_reads_the_files() {
        let paths = temp_paths();
        let job = Job {
            id: "Acme-Data-Analyst-0001".into(),
            company: "Acme".into(),
            title: "Data Analyst".into(),
            description: "We need SQL and Tableau.".into(),
            added: "2026-12-01".into(),
            ..Job::default()
        };
        paths.save_job(&job).unwrap();
        paths.write_posting(&job).unwrap();
        let dir = paths.job_dir(&job.id);
        std::fs::write(
            dir.join("What was sent.txt"),
            "Date: 2026-12-02\nSalary expectation: 55,000 EUR\nNotice period: one month\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("letter.json"),
            r#"{"paragraphs":["I love SQL dashboards."]}"#,
        )
        .unwrap();
        let other = Job {
            id: "Beta-Engineer-0002".into(),
            company: "Beta".into(),
            title: "Engineer".into(),
            added: "2026-12-03".into(),
            ..Job::default()
        };
        paths.save_job(&other).unwrap();
        // A folder without job.json is not a job.
        std::fs::create_dir_all(paths.job_dir("stray")).unwrap();
        std::fs::write(paths.job_dir("stray").join("cv.json"), "salary").unwrap();

        let hits = paths.search("SALARY acme");
        assert_eq!(hits.len(), 1);
        let hit = &hits[0];
        assert_eq!(
            (hit.job_id.as_str(), hit.file),
            ("Acme-Data-Analyst-0001", "what was sent")
        );
        assert_eq!(&hit.snippet[hit.matches[0].clone()], "Salary");
        assert!(hit.snippet.chars().count() <= 122, "{}", hit.snippet);

        let hits = paths.search("tableau");
        assert_eq!((hits.len(), hits[0].file), (1, "the posting"));
        assert_eq!(&hits[0].snippet[hits[0].matches[0].clone()], "Tableau");
        assert_eq!(paths.search("sql dashboards")[0].file, "your cover letter");
        assert!(paths.search("salary nowhere").is_empty());
        assert!(paths.search("  ").is_empty());
        assert_eq!(paths.search("engineer").len(), 1);
        assert!(paths.job_dir("stray").exists());
        assert!(
            std::fs::read_to_string(paths.job_dir(&job.id).join("Job posting.txt"))
                .unwrap()
                .starts_with("Data Analyst\nAcme\n")
        );
    }

    #[test]
    fn snippet_marks_each_word() {
        let text = format!(
            "{} the café owner said Café twice {}",
            "x ".repeat(80),
            "y ".repeat(80)
        );
        let (snippet, matches) = snippet(&text, &["café".into()]);
        assert!(
            snippet.starts_with('…') && snippet.ends_with('…'),
            "{snippet}"
        );
        assert_eq!(
            matches
                .iter()
                .map(|r| &snippet[r.clone()])
                .collect::<Vec<_>>(),
            ["café", "Café"]
        );
    }

    #[test]
    fn answers_are_never_wiped_or_doubled() {
        let paths = temp_paths();
        let file = paths.data.join("answers.json");
        paths
            .add_answer("Why?", "Because", Some("j1".into()))
            .unwrap();
        paths
            .add_answer("Why?", "Because", Some("j1".into()))
            .unwrap();
        assert_eq!(
            paths.load_answers().len(),
            1,
            "a retried direction is kept once"
        );
        paths
            .add_answer("Why?", "Because", Some("j2".into()))
            .unwrap();
        paths.add_answer("SQL?", "Yes", None).unwrap();
        assert_eq!(
            paths
                .load_answers()
                .iter()
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            ["a1", "a2", "a3"]
        );

        // After a deletion, new ids follow the highest one, never an id still in use.
        let mut answers = paths.load_answers();
        answers.remove(0);
        write_json(&file, &answers).unwrap();
        paths.add_answer("More?", "No", None).unwrap();
        assert_eq!(
            paths
                .load_answers()
                .iter()
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            ["a2", "a3", "a4"]
        );

        paths.change_answer("a3", Some("Yes, daily")).unwrap();
        paths.change_answer("a2", None).unwrap();
        assert_eq!(
            paths
                .load_answers()
                .iter()
                .map(|a| (a.id.as_str(), a.answer.as_str()))
                .collect::<Vec<_>>(),
            [("a3", "Yes, daily"), ("a4", "No")]
        );

        std::fs::remove_file(paths.app_file("last-answer.json")).unwrap();
        paths.change_answer("a4", None).unwrap();
        assert_eq!(
            paths.add_answer("New?", "Yes", None).unwrap().as_deref(),
            Some("a5")
        );

        // A file that cannot be read is an error and stays as it is.
        std::fs::write(&file, "[{ broken").unwrap();
        assert!(paths.add_answer("Again?", "Yes", None).is_err());
        assert!(paths.change_answer("a3", None).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "[{ broken");
    }

    #[test]
    fn writes_never_share_a_temporary_file() {
        let paths = temp_paths();
        let job = Job {
            id: "Acme-Analyst-1a2b".into(),
            ..Job::default()
        };
        paths.save_job(&job).unwrap();
        let path = paths.job_dir(&job.id).join("job.json");
        assert_ne!(temp_name(&path), temp_name(&path));

        // Many changes at once: none is lost, and no temporary file is left behind.
        std::thread::scope(|scope| {
            for i in 0..16 {
                let paths = &paths;
                let id = job.id.clone();
                scope.spawn(move || {
                    paths
                        .update_job(&id, |j| {
                            j.history.push(HistoryEntry {
                                note: format!("change {i}"),
                                ..HistoryEntry::default()
                            })
                        })
                        .unwrap()
                });
            }
        });
        assert_eq!(paths.load_job(&job.id).unwrap().history.len(), 16);
        let names: Vec<String> = std::fs::read_dir(paths.job_dir(&job.id))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["job.json"]);

        // A job deleted meanwhile is not made again.
        std::fs::remove_dir_all(paths.job_dir(&job.id)).unwrap();
        assert!(paths.update_job(&job.id, |j| j.pinned = true).is_err());
        assert!(write_json_in_place(&paths.job_dir(&job.id).join("cv.json"), &1).is_err());
        assert!(!paths.job_dir(&job.id).exists());
    }

    #[test]
    fn profile_changes_are_never_lost() {
        let paths = temp_paths();
        std::thread::scope(|scope| {
            for i in 0..16 {
                let paths = &paths;
                scope.spawn(move || {
                    paths
                        .update_profile(|p| {
                            p.companies.push(format!("Company {i}"));
                            true
                        })
                        .unwrap()
                });
            }
        });
        assert_eq!(paths.load_profile().companies.len(), 16);

        // Nothing written when nothing changed, and an unreadable file stays as it is.
        let file = paths.data.join("profile.json");
        std::fs::remove_file(&file).unwrap();
        paths.update_profile(|_| false).unwrap();
        assert!(!file.exists());
        std::fs::write(&file, "{ broken").unwrap();
        assert_eq!(paths.update_profile(|_| true).unwrap_err(), PROFILE_UNREAD);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");
    }

    #[test]
    fn an_unreadable_posting_says_why() {
        let unreadable = |error: &str| Score {
            error: Some(error.into()),
            ..Score::default()
        };
        assert!(unreadable("The page asks to sign in.").check().is_ok());
        assert!(unreadable("").check().is_err());
        assert!(unreadable("  ").check().is_err());
    }
}

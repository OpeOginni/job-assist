//! Changes to the person's profile lists that come from the Assistant: what they asked for is
//! made at once and can be undone, what the assistant suggests waits for them to pick.

use rune::TextEdit;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::find;
use crate::state::State;
use crate::store::{self, Profile};

/// A list on the Profile screen.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum List {
    Roles,
    OtherTitles,
    Locations,
    Avoid,
    Companies,
    Sites,
}

impl List {
    pub const ALL: [List; 6] = [
        List::Roles,
        List::OtherTitles,
        List::Locations,
        List::Avoid,
        List::Companies,
        List::Sites,
    ];

    /// Its name on the Profile screen.
    pub fn name(self) -> &'static str {
        match self {
            List::Roles => "Roles",
            List::OtherTitles => "Also called",
            List::Locations => "Where",
            List::Avoid => "Avoid",
            List::Companies => "Employers to follow",
            List::Sites => "Job sites to watch",
        }
    }

    /// Its name in `chat-action.json`, after `add_` or `remove_`.
    fn key(self) -> &'static str {
        match self {
            List::Roles => "roles",
            List::OtherTitles => "other_titles",
            List::Locations => "locations",
            List::Avoid => "avoid",
            List::Companies => "companies",
            List::Sites => "sites",
        }
    }

    pub fn of(self, p: &Profile) -> &Vec<String> {
        match self {
            List::Roles => &p.target_roles,
            List::OtherTitles => &p.other_titles,
            List::Locations => &p.locations,
            List::Avoid => &p.avoid,
            List::Companies => &p.companies,
            List::Sites => &p.sites,
        }
    }

    fn of_mut(self, p: &mut Profile) -> &mut Vec<String> {
        match self {
            List::Roles => &mut p.target_roles,
            List::OtherTitles => &mut p.other_titles,
            List::Locations => &mut p.locations,
            List::Avoid => &mut p.avoid,
            List::Companies => &mut p.companies,
            List::Sites => &mut p.sites,
        }
    }

    /// Where the list holds this, ignoring case; a site also by its name ("reed.co.uk").
    pub fn find(self, list: &[String], value: &str) -> Option<usize> {
        let site = |x: &str| match self {
            List::Sites => find::page_host(x),
            _ => None,
        };
        list.iter()
            .position(|x| x.eq_ignore_ascii_case(value))
            .or_else(|| {
                let wanted = value.trim().trim_start_matches("www.");
                list.iter()
                    .position(|x| site(x).is_some_and(|h| h.eq_ignore_ascii_case(wanted)))
            })
    }

    /// How an entry reads on screen: a site by its name, anything else as it is.
    pub fn label(self, value: &str) -> String {
        match self {
            List::Sites => find::page_host(value).unwrap_or_else(|| value.to_owned()),
            _ => value.to_owned(),
        }
    }
}

/// One entry to put in a list, or take out.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Item {
    pub list: List,
    pub value: String,
    #[serde(default)]
    pub remove: bool,
}

/// A change to the profile: list entries, and the level when that changes too.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Change {
    pub items: Vec<Item>,
    /// `junior`, `mid`, `senior`, or empty for any level.
    pub level: Option<String>,
    /// The level this change replaces: set once it is made, and in an undo.
    pub level_was: Option<String>,
}

/// The most entries one message may change, so a slip of the assistant stays small.
const MAX_ITEMS: usize = 40;

impl Change {
    /// The change in what the assistant wrote: `add_roles`, `remove_companies`, `seniority`.
    pub fn from_value(v: &Value) -> Change {
        let mut items = Vec::new();
        for list in List::ALL {
            for (verb, remove) in [("add", false), ("remove", true)] {
                let named = v[format!("{verb}_{}", list.key())].as_array();
                for text in named.into_iter().flatten().filter_map(Value::as_str) {
                    // The lists are kept as text split on commas; a link may hold one.
                    let values = match list {
                        List::Sites => vec![text.trim().to_owned()],
                        List::Locations => vec![store::town(text)],
                        _ => store::split_list(text),
                    };
                    items.extend(values.into_iter().filter(|value| !value.is_empty()).map(
                        |value| Item {
                            list,
                            value,
                            remove,
                        },
                    ));
                }
            }
        }
        items.truncate(MAX_ITEMS);
        Change {
            items,
            level: v["seniority"]
                .as_str()
                .map(|l| l.trim().to_lowercase())
                .filter(|l| ["junior", "mid", "senior", ""].contains(&l.as_str())),
            level_was: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.level.is_none()
    }

    /// Leaves out employers whose job boards the app cannot read: following them would do
    /// nothing. Returns their names.
    pub fn leave_out_unreadable(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        self.items.retain(|i| {
            let useless = i.list == List::Companies
                && !i.remove
                && jsa_feeds::find_boards(&i.value).is_empty();
            if useless {
                out.push(i.value.clone());
            }
            !useless
        });
        out
    }

    /// Only the entries that would still change something: a suggestion made earlier may have
    /// been followed by hand since.
    pub fn still_new(&self, p: &Profile) -> Vec<usize> {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.list.find(i.list.of(p), &i.value).is_some() == i.remove)
            .map(|(n, _)| n)
            .collect()
    }

    /// Makes the change to a profile. Returns what really changed.
    fn make(&self, p: &mut Profile) -> Change {
        let mut done = Change::default();
        for item in &self.items {
            let list = item.list.of_mut(p);
            match (item.list.find(list, &item.value), item.remove) {
                (Some(at), true) => done.items.push(Item {
                    value: list.remove(at),
                    ..item.clone()
                }),
                (None, false) if allowed(item) => {
                    list.push(item.value.clone());
                    done.items.push(item.clone());
                }
                _ => {}
            }
        }
        // An undo takes back only the level it set: one picked since stays.
        let since = self.level_was.as_ref().is_some_and(|l| *l != p.seniority);
        if let Some(level) = self.level.as_ref().filter(|l| **l != p.seniority && !since) {
            done.level_was = Some(std::mem::replace(&mut p.seniority, level.clone()));
            done.level = Some(level.clone());
        }
        done
    }

    /// What takes the change back.
    pub fn undo(&self) -> Change {
        Change {
            items: self
                .items
                .iter()
                .rev()
                .map(|i| Item {
                    remove: !i.remove,
                    ..i.clone()
                })
                .collect(),
            level: self.level_was.clone(),
            level_was: self.level.clone(),
        }
    }
}

/// A site must be an https link that is not on this computer or its network: the app opens it in
/// the person's browser every day. Nor may it be LinkedIn, which is never searched every day.
fn allowed(item: &Item) -> bool {
    item.list != List::Sites
        || (find::page_host(&item.value).is_some_and(|h| h.contains('.'))
            && !crate::chat::is_local(&item.value)
            && !find::only_when_asked(&item.value))
}

/// Makes a change to the saved profile and shows it on the Profile screen. Edits the person has
/// not saved yet stay, in the changed lists too. Returns what really changed.
pub fn apply(s: &mut State, change: &Change) -> Result<Change, String> {
    let mut p = s.paths.profile_to_change()?;
    let done = change.make(&mut p);
    if done.is_empty() {
        return Ok(done);
    }
    s.paths.save_profile(&p)?;
    for list in List::ALL {
        if !done.items.iter().any(|i| i.list == list) {
            continue;
        }
        let (edit, saved) = match list {
            List::Roles => (&mut s.roles, &mut s.saved.roles),
            List::OtherTitles => (&mut s.other_titles, &mut s.saved.other_titles),
            List::Locations => (&mut s.locations, &mut s.saved.locations),
            List::Avoid => (&mut s.avoid, &mut s.saved.avoid),
            List::Companies => (&mut s.companies, &mut s.saved.companies),
            List::Sites => {
                s.sites = p.sites.clone();
                continue;
            }
        };
        let mut shown = store::split_list(&edit.text);
        for item in done.items.iter().filter(|i| i.list == list) {
            match (list.find(&shown, &item.value), item.remove) {
                (Some(at), true) => drop(shown.remove(at)),
                (None, false) => shown.push(item.value.clone()),
                _ => {}
            }
        }
        *edit = TextEdit::new(shown.join(", "));
        *saved = list.of(&p).join(", ");
    }
    if done.level.is_some() {
        if s.seniority.text == s.saved.seniority {
            s.seniority = TextEdit::new(&p.seniority);
        }
        s.saved.seniority = p.seniority;
    }
    s.check_companies();
    Ok(done)
}

/// A change shown under a message in the chat.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Card {
    pub change: Change,
    pub state: CardState,
    /// The entries of a suggestion the person unticked.
    pub off: Vec<usize>,
    /// The ones left unticked when they took the rest: turned down, like a declined card.
    pub left_out: Vec<Item>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum CardState {
    /// The assistant suggests it; nothing has changed.
    #[default]
    Asked,
    Done,
    Declined,
    Undone,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::Paths;
    use serde_json::json;

    fn state(p: Profile) -> State {
        let root =
            std::env::temp_dir().join(format!("jsa-profile-{}", uuid::Uuid::new_v4().simple()));
        let paths = Paths::under(root.join("data"), root.clone());
        paths.ensure().unwrap();
        paths.save_profile(&p).unwrap();
        State::open(paths, None)
    }

    fn list(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    /// A `profile.json` that cannot be read used to be replaced by an empty one with only the
    /// change in it.
    #[test]
    fn an_unreadable_profile_is_never_replaced() {
        let mut s = state(Profile::default());
        let file = s.paths.data.join("profile.json");
        let broken = r#"{ "target_roles": ["Teacher"], "locations": ["#;
        std::fs::write(&file, broken).unwrap();
        let on_disk = || std::fs::read_to_string(&file).unwrap();

        let change = Change::from_value(&json!({ "add_locations": ["Leeds"] }));
        assert!(apply(&mut s, &change).is_err());
        crate::state::add_employer(&mut s, "Monzo");
        crate::state::toggle_site(&mut s, "https://www.reed.co.uk/jobs/nurse-jobs");
        assert!(s.sites.is_empty() && s.profile_note.is_some());
        assert_eq!(on_disk(), broken);

        // The person is told, and what they save by hand keeps the old file beside it.
        let mut s = State::open(s.paths.clone(), None);
        assert!(s.error.is_some() && s.profile_unread);
        s.locations = TextEdit::new("Leeds");
        crate::state::save_profile(&mut s);
        assert_eq!(s.paths.load_profile().locations, ["Leeds"]);
        let kept = s.paths.data.join("profile (not read 1).json");
        assert_eq!(std::fs::read_to_string(kept).unwrap(), broken);

        // No file yet is an empty profile, not an error.
        std::fs::remove_file(&file).unwrap();
        assert!(!apply(&mut s, &change).unwrap().is_empty());
    }

    /// Undoing an old change of level used to take back a level picked since.
    #[test]
    fn undo_keeps_a_level_picked_since() {
        let mut s = state(Profile {
            seniority: "junior".into(),
            ..Profile::default()
        });
        let change = Change::from_value(&json!({ "seniority": "mid" }));
        let done = apply(&mut s, &change).unwrap();
        s.seniority = TextEdit::new("senior");
        crate::state::save_profile(&mut s);
        assert!(apply(&mut s, &done.undo()).unwrap().is_empty());
        assert_eq!(s.paths.load_profile().seniority, "senior");
        assert_eq!(s.seniority.text, "senior");

        // Picked and not saved yet: it stays on the screen too.
        let done = apply(&mut s, &change).unwrap();
        s.seniority = TextEdit::new("");
        apply(&mut s, &done.undo()).unwrap();
        assert_eq!(s.paths.load_profile().seniority, "senior");
        assert!(s.seniority.text.is_empty() && s.profile_changed());
    }

    #[test]
    fn linkedin_is_not_saved_as_a_site_to_watch() {
        let mut s = state(Profile::default());
        let link = "https://www.linkedin.com/jobs/search/?keywords=nurse";
        let change = Change::from_value(&json!({ "add_sites": [link] }));
        assert!(apply(&mut s, &change).unwrap().is_empty());
        s.site_link = TextEdit::new(link);
        crate::state::add_site_page(&mut s);
        assert!(s.sites.is_empty() && s.paths.load_profile().sites.is_empty());
    }

    #[test]
    fn every_list_is_added_to_removed_from_and_undone() {
        let before = Profile {
            target_roles: list(&["Staff Nurse"]),
            companies: list(&["Monzo", "Wise"]),
            sites: list(&["https://www.reed.co.uk/jobs/nurse-jobs"]),
            seniority: "junior".into(),
            ..Profile::default()
        };
        let mut s = state(before.clone());
        let change = Change::from_value(&json!({
            "add_roles": ["staff nurse", "Ward Manager"],
            "add_other_titles": ["Registered Nurse, RGN"],
            "add_locations": ["Leeds, UK"],
            "remove_companies": ["monzo", "Never There"],
            "add_sites": ["https://www.jobs.nhs.uk/candidate/search/results?keyword=nurse"],
            "remove_sites": ["reed.co.uk"],
            "seniority": "senior",
        }));
        let done = apply(&mut s, &change).unwrap();
        let p = s.paths.load_profile();
        assert_eq!(p.target_roles, ["Staff Nurse", "Ward Manager"]);
        assert_eq!(p.other_titles, ["Registered Nurse", "RGN"]);
        assert_eq!(p.locations, ["Leeds"]);
        assert_eq!(p.companies, ["Wise"]);
        assert_eq!(p.sites.len(), 1);
        assert!(p.sites[0].contains("jobs.nhs.uk"));
        assert_eq!(p.seniority, "senior");
        assert_eq!(s.companies.text, "Wise");
        assert!(!s.profile_changed());

        apply(&mut s, &done.undo()).unwrap();
        let mut p = s.paths.load_profile();
        p.companies.sort();
        assert_eq!(p.companies, before.companies);
        assert_eq!(p.target_roles, before.target_roles);
        assert_eq!(p.sites, before.sites);
        assert_eq!((p.other_titles.len(), p.seniority.as_str()), (0, "junior"));
    }

    #[test]
    fn suggested_employers_are_ones_the_app_can_read() {
        let mut change = Change::from_value(&json!({
            "add_companies": ["Monzo", "Nobody Hires Here Ltd"],
            "add_roles": ["Nobody Hires Here Ltd"],
        }));
        assert_eq!(change.leave_out_unreadable(), ["Nobody Hires Here Ltd"]);
        assert_eq!(change.items.len(), 2);
    }

    #[test]
    fn only_public_https_sites_are_added() {
        let mut s = state(Profile::default());
        let change = Change::from_value(&json!({ "add_sites": [
            "http://jobs.example.com/a", "https://localhost/x", "https://192.168.1.1/jobs",
            "file:///jobs.html", "reed.co.uk"
        ]}));
        assert!(apply(&mut s, &change).unwrap().is_empty());
        assert!(s.paths.load_profile().sites.is_empty());
    }

    #[test]
    fn unsaved_edits_stay_in_a_changed_list() {
        let mut s = state(Profile {
            target_roles: list(&["Data Analyst"]),
            ..Profile::default()
        });
        s.roles = TextEdit::new("Data Analyst, BI Analyst");
        let change = Change::from_value(&json!({ "add_roles": ["Reporting Analyst"] }));
        apply(&mut s, &change).unwrap();
        assert_eq!(s.roles.text, "Data Analyst, BI Analyst, Reporting Analyst");
        assert_eq!(s.saved.roles, "Data Analyst, Reporting Analyst");
        assert!(s.profile_changed(), "BI Analyst is still to save");
    }
}

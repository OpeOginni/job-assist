//! Profile: the CV and what the person is looking for, each field saying what it is used for.

use rune::{El, TextEdit, col, row};

use super::icons;
use super::look::{self, Look, On, READ_W, Tone, space, ty};
use super::notices;
use crate::state::{self, State};

pub fn page(s: &State, t: &Look) -> El {
    let cv = look::sheet(t).key("cv").child(look::section(
        "cv-section",
        "Your CV",
        Some("Every job is compared against this, and the assistant only claims what it says. Paste the whole thing as text."),
        col().key("cv-field").w_full().child(look::text_area(&s.cv, "Your CV", "Paste the text of your CV here", 12, |s: &mut State| &mut s.cv, t)),
        t,
    ));

    let fields = col()
        .w_full()
        .gap(space::L)
        .child(field("Roles you want", "Jobs with titles like these score higher.", "Data analyst, Reporting analyst", &s.roles, |s| &mut s.roles, t))
        .child(field("Where you can work", "Cities, countries, or Remote.", "Remote, Lagos, London", &s.locations, |s| &mut s.locations, t))
        .child(field("Level", "How senior a role you are after.", "Junior, mid or senior", &s.seniority, |s| &mut s.seniority, t))
        .child(field("Companies you would like to work for", "Optional. Helps the assistant point out jobs you would like.", "Optional", &s.companies, |s| &mut s.companies, t))
        .child(field("Things to avoid", "The assistant warns you when a job involves these.", "Sales roles, night shifts", &s.avoid, |s| &mut s.avoid, t));
    let targets = look::sheet(t).key("targets").child(look::section(
        "targets-section",
        "What you are looking for",
        Some("The assistant uses these to judge each job. Separate several with commas."),
        fields,
        t,
    ));

    let content = col()
        .key("profile")
        .w_full()
        .max_w(READ_W)
        .self_center()
        .pl(space::XL)
        .pr(space::XL)
        .pt(space::L + space::S)
        .pb(space::XL)
        .gap(space::L)
        .child(look::page_header("Profile", "What the assistant knows about you. It uses this to judge jobs and, later, to write your applications.", Some(save_bar(s, t)), t).mb(space::S))
        .children(notices(s, t))
        .children(s.profile_note.as_ref().map(|e| look::notice(&icons::CIRCLE_ALERT, Tone::Bad, e, None, None, t)))
        .child(cv)
        .child(targets);
    col().key("profile-page").w_full().h_full().min_h(0.0).child(look::scroll_area("profile-scroll", content, t))
}

/// Save, and whether there is anything left to save. Sits in the header so it is always in reach.
fn save_bar(s: &State, t: &Look) -> El {
    let changed = s.profile_changed();
    let status = match (&s.profile_note, changed) {
        (Some(_), _) => look::status(Tone::Bad, false, &icons::CIRCLE_ALERT, "Not saved", t),
        (None, true) => look::status(Tone::Caution, false, &icons::CLOCK, "Unsaved changes", t),
        (None, false) => look::status(Tone::Good, false, &icons::CIRCLE_CHECK, "All changes saved", t),
    };
    let save = look::primary("Save changes").icon(&icons::SAVE).build(t).on_press(|s: &mut State| state::save_profile(s));
    row().gap(space::M).center_y().child(status).children((changed || s.profile_note.is_some()).then_some(save))
}

fn field(label: &str, about: &str, example: &str, edit: &TextEdit, get: fn(&mut State) -> &mut TextEdit, t: &Look) -> El {
    col()
        .key(format!("field-{label}"))
        .w_full()
        .gap(4.0)
        .child(look::words(label, ty::BODY_STRONG, t.c.ink))
        .child(look::meta(about, t))
        .child(look::input(edit, label, example, On::Sheet).build(get, None, t).mt(space::S - 4.0))
}

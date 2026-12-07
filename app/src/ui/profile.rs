//! Profile: the CV and what the person is looking for, each field saying what it is used for.

use rune::{El, FileDialogOptions, TextEdit, Tx, col, row};

use super::icons;
use super::look::{self, Brand, Look, On, READ_W, Tone, space, ty};
use super::notices;
use crate::find::SITES;
use crate::opencode;
use crate::state::{self, State};

pub fn page(s: &State, t: &Look) -> El {
    let cv = look::sheet(t).key("cv").child(look::section(
        "cv-section",
        "Your CV",
        Some("Every job is compared against this, and the assistant only claims what it says. Choose your CV file, or paste the whole thing as text."),
        col()
            .w_full()
            .gap(space::M)
            .child(choose_file(s, On::Sheet, t))
            .child(col().key("cv-field").w_full().child(look::text_area(&s.cv, "Your CV", "Paste the text of your CV here", 12, |s: &mut State| &mut s.cv, t))),
        t,
    ));

    let fields = col()
        .w_full()
        .gap(space::L)
        .child(field(
            "Roles you want",
            "Jobs with titles like these score higher.",
            "Data analyst, Reporting analyst",
            &s.roles,
            |s| &mut s.roles,
            t,
        ))
        .child(field(
            "Where you can work",
            "Cities, countries, or Remote.",
            "Remote, Lagos, London",
            &s.locations,
            |s| &mut s.locations,
            t,
        ))
        .child(field(
            "Level",
            "How senior a role you are after.",
            "Junior, mid or senior",
            &s.seniority,
            |s| &mut s.seniority,
            t,
        ))
        .child(field(
            "Companies you would like to work for",
            "Find jobs looks at their job boards every day.",
            "Monzo, Wise",
            &s.companies,
            |s| &mut s.companies,
            t,
        ))
        .child(field(
            "Things to avoid",
            "The assistant warns you when a job involves these.",
            "Sales roles, night shifts",
            &s.avoid,
            |s| &mut s.avoid,
            t,
        ));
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
        .child(targets)
        .child(employers(s, t))
        .child(sites(s, t))
        .child(accounts(s, t))
        .child(row().w_full().child(look::secondary("Open my folder", On::Canvas).icon(&icons::FOLDER_OPEN).small().build(t).on_press(|s: &mut State| state::reveal_data(s))));
    col()
        .key("profile-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(look::scroll_area("profile-scroll", content, t))
}

/// "Choose a file": a PDF, Word or text file, read into the CV box. Also used by the first-run step.
pub fn choose_file(s: &State, on: On, t: &Look) -> El {
    let button = if s.importing {
        look::secondary("Reading your CV", on).busy(true).build(t)
    } else {
        look::secondary("Choose a file", on)
            .icon(&icons::UPLOAD)
            .build(t)
            .on_press_tx(|_: &mut State, tx: &mut Tx| {
                let options = FileDialogOptions {
                    title: "Choose your CV".into(),
                    ..Default::default()
                }
                .filter("CV (PDF, Word or text)", &["pdf", "docx", "txt", "md"]);
                tx.open_file(options, |s: &mut State, picked, _| match picked {
                    Ok(Some(path)) => state::import_file(s, &path),
                    Ok(None) => {}
                    Err(e) => s.import_note = Some(format!("The file could not be opened: {e}")),
                });
            })
    };
    row()
        .w_full()
        .gap(space::M)
        .center_y()
        .flex_wrap()
        .child(button)
        .child(match &s.import_note {
            Some(e) => look::status(Tone::Bad, false, &icons::CIRCLE_ALERT, e, t),
            None if s.importing => look::hint(
                "The assistant tidies its lines without changing a word. This takes a minute.",
                t,
            )
            .w_fit()
            .shrink(),
            None => look::hint("PDF, Word (.docx) or text.", t).w_fit().shrink(),
        })
}

/// Employers worth following, suggested by the assistant, each with an Add button.
fn employers(s: &State, t: &Look) -> El {
    let suggest = if s.suggesting {
        look::secondary("Thinking of employers", On::Sheet)
            .busy(true)
            .small()
            .build(t)
    } else {
        look::secondary("Suggest employers", On::Sheet)
            .icon(&icons::SEARCH)
            .small()
            .build(t)
            .on_press(|s: &mut State| state::suggest_employers(s))
    };
    let mut rows = col().w_full();
    for (i, (name, reason)) in s.suggestions.iter().enumerate() {
        if i > 0 {
            rows = rows.child(look::rule(t));
        }
        let add = name.clone();
        rows = rows.child(
            row()
                .key(format!("suggested-{name}"))
                .w_full()
                .py(space::M)
                .gap(space::M)
                .center_y()
                .child(look::employer_tile(name, 32.0, t))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(look::line(name.clone(), ty::BODY_STRONG, t.c.ink))
                        .child(look::meta(reason.clone(), t)),
                )
                .child(
                    look::secondary("Add", On::Sheet)
                        .icon(&icons::PLUS)
                        .small()
                        .build(t)
                        .on_press(move |s: &mut State| state::add_employer(s, &add)),
                ),
        );
    }
    look::sheet(t).key("employers").child(look::section(
        "employers-section",
        "Employers to follow",
        Some("The assistant suggests employers that hire for your roles and whose job boards the app can read. Add the ones you like."),
        col().w_full().gap(space::S).child(row().child(suggest)).children((!s.suggestions.is_empty()).then_some(rows)),
        t,
    ))
}

/// The job sites searched in the person's own browser, each a tick-box.
fn sites(s: &State, t: &Look) -> El {
    let boxes = col().w_full().gap(space::M).children(SITES.iter().map(|(id, name, _)| {
        let id = *id;
        let ticked = s.sites.iter().any(|x| x == id);
        let brand = Brand::job_site(name);
        col()
            .key(format!("site-{id}"))
            .w_full()
            .gap(4.0)
            .child(
                row()
                    .gap(space::S)
                    .center_y()
                    .child(look::tick_box(name, ticked, t).on_press(move |s: &mut State| state::toggle_site(s, id)))
                    .children(brand.map(|b| look::brand_mark(b, look::ICON, t))),
            )
            .children((id == "linkedin").then(|| {
                look::meta("LinkedIn does not allow automated browsing and can restrict accounts that use it. We look once a day, slowly. Tick it only if you are fine with that.", t).pl(32.0)
            }))
    }));
    look::sheet(t).key("sites").child(look::section(
        "sites-section",
        "Also look on job sites, using your browser",
        Some("Find jobs opens these sites in your browser, where you are signed in, and only reads. It never applies, saves or messages anyone."),
        boxes,
        t,
    ))
}

/// The AI accounts the assistant runs on, and a way to connect another.
fn accounts(s: &State, t: &Look) -> El {
    let connected = opencode::connected_accounts(&s.connected);
    let mut rows = col().w_full();
    for (i, (id, name)) in connected.iter().enumerate() {
        if i > 0 {
            rows = rows.child(look::rule(t));
        }
        rows = rows.child(
            row()
                .key(format!("account-{id}"))
                .w_full()
                .py(space::S)
                .gap(space::M)
                .center_y()
                .child(look::tile(
                    look::provider_mark(id, look::ICON, t),
                    32.0,
                    t.c.well,
                ))
                .child(look::line((*name).to_owned(), ty::BODY_STRONG, t.c.ink).grow(1.0))
                .child(look::chip("Connected", Tone::Good, Some(&icons::CHECK), t)),
        );
    }
    let connect = match &s.phase {
        state::Phase::Ready => super::setup::connect(s, t),
        state::Phase::Starting => look::status(
            Tone::Quiet,
            true,
            &icons::CLOCK,
            "Getting ready, this takes a few seconds",
            t,
        ),
        state::Phase::Failed(_) => look::status(
            Tone::Bad,
            false,
            &icons::CIRCLE_ALERT,
            "The assistant could not start",
            t,
        ),
    };
    look::sheet(t).key("accounts").child(look::section(
        "accounts-section",
        "AI accounts",
        Some("The assistant runs on these. Connect another any time; its models show in the Assistant's model menu."),
        col().w_full().gap(space::L).children((!connected.is_empty()).then_some(rows)).child(connect),
        t,
    ))
}

/// Save, and whether there is anything left to save. Sits in the header so it is always in reach.
fn save_bar(s: &State, t: &Look) -> El {
    let changed = s.profile_changed();
    let status = match (&s.profile_note, changed) {
        (Some(_), _) => look::status(Tone::Bad, false, &icons::CIRCLE_ALERT, "Not saved", t),
        (None, true) => look::status(Tone::Caution, false, &icons::CLOCK, "Unsaved changes", t),
        (None, false) => look::status(
            Tone::Good,
            false,
            &icons::CIRCLE_CHECK,
            "All changes saved",
            t,
        ),
    };
    let save = look::primary("Save changes")
        .icon(&icons::SAVE)
        .build(t)
        .on_press(|s: &mut State| state::save_profile(s));
    row()
        .gap(space::M)
        .center_y()
        .child(status)
        .children((changed || s.profile_note.is_some()).then_some(save))
}

fn field(
    label: &str,
    about: &str,
    example: &str,
    edit: &TextEdit,
    get: fn(&mut State) -> &mut TextEdit,
    t: &Look,
) -> El {
    col()
        .key(format!("field-{label}"))
        .w_full()
        .gap(4.0)
        .child(look::words(label, ty::BODY_STRONG, t.c.ink))
        .child(look::meta(about, t))
        .child(
            look::input(edit, label, example, On::Sheet)
                .build(get, None, t)
                .mt(space::S - 4.0),
        )
}

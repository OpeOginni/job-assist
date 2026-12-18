//! Profile: the CV and what the person is looking for, each field saying what it is used for.

use rune::{El, FileDialogOptions, TextEdit, Tx, col, row};

use super::icons;
use super::look::{self, IconKind, Look, On, READ_W, Tone, space, ty};
use super::notices;
use crate::chat;
use crate::files;
use crate::find;
use crate::opencode;
use crate::state::{self, State};

/// The level choices and what each keeps in `profile.json` for the title filter.
const LEVELS: [(&str, &str); 4] = [
    ("Starting out", "junior"),
    ("Some experience", "mid"),
    ("Experienced", "senior"),
    ("Any level", ""),
];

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
            "Staff nurse, Primary school teacher",
            &s.roles,
            |s| &mut s.roles,
            None,
            t,
        ))
        .child(field(
            "Other names for these roles",
            "Employers call the same job different things. Jobs with these titles are found too.",
            "Registered nurse, Class teacher",
            &s.other_titles,
            |s| &mut s.other_titles,
            None,
            t,
        ))
        .child(field(
            "Where you can work",
            "Cities, countries, or Remote.",
            "Manchester, Lagos, Remote",
            &s.locations,
            |s| &mut s.locations,
            None,
            t,
        ))
        .child(level(s, t))
        .child(
            col()
                .w_full()
                .gap(space::S)
                .child(field(
                    "Companies you would like to work for",
                    "Find jobs looks at their job boards every day.",
                    "Bupa, Ocado, Moniepoint",
                    &s.companies,
                    |s| &mut s.companies,
                    Some(Box::new(|s: &mut State, _: &mut Tx| s.check_companies())),
                    t,
                ))
                .children(
                    s.company_checks
                        .iter()
                        .enumerate()
                        .map(|(i, (name, known))| company_check(i, name, *known, t)),
                ),
        )
        .child(field(
            "Things to avoid",
            "The assistant warns you when a job involves these.",
            "Night shifts, Sales roles",
            &s.avoid,
            |s| &mut s.avoid,
            None,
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
        .pt(space::M)
        .pb(space::XL)
        .gap(space::L)
        .children(notices(s, t))
        .child(cv)
        .child(documents(s, t))
        .child(targets)
        .child(employers(s, t))
        .child(sites(s, t))
        .children(logins(s, t))
        .child(super::answers::sheet(s, t))
        .child(accounts(s, t))
        .child(
            row().w_full().child(
                look::secondary("Open my folder", On::Canvas)
                    .icon(&icons::FOLDER_OPEN)
                    .small()
                    .build(t)
                    .on_press(|s: &mut State| state::reveal_data(s)),
            ),
        );
    // Stays in place while the rest scrolls, so Save is always in reach.
    let top = col()
        .key("profile-top")
        .w_full()
        .max_w(READ_W)
        .self_center()
        .px(space::XL)
        .pt(space::L + space::S)
        .pb(space::M)
        .gap(space::M)
        .child(look::page_header("Profile", "What the assistant knows about you. It uses this to judge jobs and, later, to write your applications.", Some(save_bar(s, t)), t))
        .children(s.profile_note.as_ref().map(|e| look::notice(&icons::CIRCLE_ALERT, Tone::Bad, e, None, None, t)));
    col()
        .key("profile-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(top)
        .child(look::rule(t))
        .child(look::scroll_area("profile-scroll", content, t))
}

/// The other documents the assistant can use, and the ones it made.
fn documents(s: &State, t: &Look) -> El {
    let mut rows = col()
        .key("document-list")
        .role("list")
        .label("Your documents")
        .w_full();
    for (i, name) in s.documents.iter().enumerate() {
        if i > 0 {
            rows = rows.child(look::rule(t));
        }
        let (open, delete) = (name.clone(), name.clone());
        rows = rows.child(
            row()
                .key(format!("document-{name}"))
                .role("listitem")
                .w_full()
                .py(space::S)
                .gap(space::S)
                .center_y()
                .child(look::glyph(&icons::FILE_TEXT, look::ICON_SMALL, t.c.hint))
                .child(look::line(name.clone(), ty::BODY, t.c.ink).grow(1.0))
                .child(
                    look::icon_button(
                        &icons::EXTERNAL_LINK,
                        format!("Open {name}"),
                        IconKind::Plain,
                        t,
                    )
                    .on_press(move |s: &mut State| files::open(s, &open)),
                )
                .child(
                    look::icon_button(
                        &icons::TRASH_2,
                        format!("Delete {name}"),
                        IconKind::Danger,
                        t,
                    )
                    .on_press(move |s: &mut State| files::remove(s, &delete)),
                ),
        );
    }
    let add = look::secondary("Add a document", On::Sheet)
        .icon(&icons::UPLOAD)
        .busy(s.adding_files)
        .build(t);
    let add = if s.adding_files {
        add
    } else {
        add.on_press_tx(|_: &mut State, tx: &mut Tx| files::pick(tx, false))
    };
    look::sheet(t).key("documents").child(look::section(
        "documents-section",
        "Your other documents",
        Some("Certificates, references, an older CV, a spreadsheet. The assistant can read these when you ask about them, and what it makes for you is kept here too."),
        col()
            .w_full()
            .gap(space::M)
            .children((!s.documents.is_empty()).then_some(rows))
            .child(
                row()
                    .w_full()
                    .gap(space::M)
                    .center_y()
                    .flex_wrap()
                    .child(add)
                    .child(match &s.files_note {
                        Some(e) => look::status(Tone::Bad, false, &icons::CIRCLE_ALERT, e, t),
                        None => look::hint("PDF, Word, text, CSV, HTML or a picture.", t)
                            .w_fit()
                            .shrink(),
                    }),
            ),
        t,
    ))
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

/// How much experience the jobs should ask for, as a choice. A level typed before there was a
/// choice still counts until another is picked.
fn level(s: &State, t: &Look) -> El {
    let now = s.seniority.text.trim();
    let picked = LEVELS
        .iter()
        .position(|(_, value)| now.eq_ignore_ascii_case(value));
    let choices = row()
        .w_full()
        .gap(space::S)
        .flex_wrap()
        .mt(space::S - 4.0)
        .children(LEVELS.iter().enumerate().map(|(i, (label, value))| {
            look::choice(label, picked == Some(i), t)
                .key(format!("level-{value}"))
                .on_press(move |s: &mut State| s.seniority = TextEdit::new(*value))
        }));
    col()
        .key("field-Level")
        .w_full()
        .gap(4.0)
        .child(look::words("Level", ty::BODY_STRONG, t.c.ink))
        .child(look::meta(
            "Jobs whose titles ask for another level are left out.",
            t,
        ))
        .child(choices)
        .children(picked.is_none().then(|| {
            look::meta(
                format!("Saved as \u{201c}{now}\u{201d}. Pick one to change it."),
                t,
            )
        }))
}

/// Whether the app can follow an employer, said plainly under the companies.
fn company_check(i: usize, name: &str, known: bool, t: &Look) -> El {
    let (tone, icon, words) = if !known {
        (
            Tone::Caution,
            &icons::CIRCLE_ALERT,
            format!("{name}: we can't follow them yet. Add their job search page below instead."),
        )
    } else {
        (
            Tone::Good,
            &icons::CIRCLE_CHECK,
            format!("{name}: we'll check their jobs daily."),
        )
    };
    row()
        .key(format!("company-{i}"))
        .w_full()
        .gap(6.0)
        .child(look::status_mark(tone, false, icon, t).mt(4.0))
        .child(look::words(words, ty::META, t.c.ink_2).shrink())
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

/// The results pages the person saved from job sites other than Indeed, which is always searched.
fn sites(s: &State, t: &Look) -> El {
    let mut pages = col().w_full();
    let saved = || s.sites.iter().filter(|x| find::page_host(x).is_some());
    for (i, link) in saved().enumerate() {
        if i > 0 {
            pages = pages.child(look::rule(t));
        }
        let remove = link.clone();
        pages = pages.child(
            row()
                .key(format!("page-{link}"))
                .w_full()
                .py(space::S)
                .gap(space::M)
                .center_y()
                .child(look::tile(
                    look::glyph(&icons::LINK, look::ICON, t.c.ink_2),
                    32.0,
                    t.c.well,
                ))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(look::line(
                            find::page_host(link).unwrap_or_else(|| link.clone()),
                            ty::BODY_STRONG,
                            t.c.ink,
                        ))
                        .child(look::line(link.clone(), ty::META, t.c.hint)),
                )
                .child(
                    look::icon_button(
                        &icons::TRASH_2,
                        "Stop reading this page",
                        look::IconKind::Danger,
                        t,
                    )
                    .on_press(move |s: &mut State| state::toggle_site(s, &remove)),
                ),
        );
    }
    let typed = s.site_link.text.trim();
    let add = look::secondary("Add", On::Sheet)
        .icon(&icons::PLUS)
        .build(t)
        .on_press(|s: &mut State| state::add_site_page(s));
    let paste = col()
        .key("site-link")
        .w_full()
        .gap(4.0)
        .child(look::words("Watch a search page", ty::BODY_STRONG, t.c.ink))
        .child(look::meta(
            "Search for your kind of job on any job site, such as NHS Jobs, Reed, Jobberman, MyJobMag or your council's jobs page, then paste the link of the results page. Find jobs reads it every day.",
            t,
        ))
        .child(
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .mt(space::S - 4.0)
                .child(
                    look::input(&s.site_link, "Link to a search results page", "https://www.jobs.nhs.uk/candidate/search/results?keyword=nurse", On::Sheet)
                        .leading(&icons::LINK)
                        .build(|s: &mut State| &mut s.site_link, Some(Box::new(|s: &mut State, _: &mut Tx| state::add_site_page(s))), t)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .children((!typed.is_empty() && find::page_host(typed).is_some()).then_some(add)),
        )
        .children((!typed.is_empty() && find::page_host(typed).is_none()).then(|| look::status(Tone::Caution, false, &icons::CIRCLE_ALERT, "Paste the whole link, starting with https://", t)));
    look::sheet(t).key("sites").child(look::section(
        "sites-section",
        "Job sites",
        Some("Once Chrome is connected, Find jobs looks on Indeed there every day, where you are signed in. It only reads; it never applies, saves or messages anyone. LinkedIn can restrict accounts for this kind of browsing, so it is searched only when you ask the Assistant for it."),
        col().w_full().gap(space::L).children((saved().next().is_some()).then_some(pages)).child(paste),
        t,
    ))
}

/// The job site logins in the app's Deadbolt vault, each password read only when the person
/// shows or copies it, and a way to add one. Nothing when this install has no Deadbolt.
fn logins(s: &State, t: &Look) -> Option<El> {
    s.logins.as_ref()?;
    let mut rows = col()
        .key("login-list")
        .role("list")
        .label("Job site logins")
        .w_full();
    for (i, login) in s.login_list.iter().enumerate() {
        if i > 0 {
            rows = rows.child(look::rule(t));
        }
        let shown = s
            .login_shown
            .as_ref()
            .filter(|(id, _)| *id == login.id)
            .map(|(_, password)| password.clone());
        let copied = s.login_copied.as_deref() == Some(login.id.as_str());
        let (open, show, copy, remove) = (
            login.id.clone(),
            login.id.clone(),
            login.id.clone(),
            login.id.clone(),
        );
        let (eye, eye_label) = if shown.is_some() {
            (&icons::EYE_OFF, "Hide the password")
        } else {
            (&icons::EYE, "Show the password")
        };
        let (copy_icon, copy_label) = if copied {
            (&icons::CHECK, "Password copied")
        } else {
            (&icons::COPY, "Copy the password")
        };
        let tools = row()
            .gap(6.0)
            .child(
                look::icon_button(
                    &icons::EXTERNAL_LINK,
                    "Open the sign-in page",
                    IconKind::Plain,
                    t,
                )
                .on_press(move |s: &mut State| state::open_login(s, &open)),
            )
            .child(
                look::icon_button(eye, eye_label, IconKind::Plain, t)
                    .on_press(move |s: &mut State| state::toggle_password(s, &show)),
            )
            .child(
                look::icon_button(copy_icon, copy_label, IconKind::Plain, t).on_press_tx(
                    move |s: &mut State, tx: &mut Tx| state::copy_password(s, &copy, tx),
                ),
            )
            .child(
                look::icon_button(&icons::TRASH_2, "Delete this login", IconKind::Danger, t)
                    .on_press(move |s: &mut State| state::remove_login(s, &remove)),
            );
        rows = rows.child(
            row()
                .key(format!("login-{}", login.id))
                .role("listitem")
                .w_full()
                .py(space::S)
                .gap(space::M)
                .center_y()
                .child(look::tile(
                    look::glyph(&icons::KEY_ROUND, look::ICON, t.c.ink_2),
                    32.0,
                    t.c.well,
                ))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(look::line(
                            if login.company.is_empty() {
                                login.site.clone()
                            } else {
                                login.company.clone()
                            },
                            ty::BODY_STRONG,
                            t.c.ink,
                        ))
                        .child(look::line(
                            if login.company.is_empty() {
                                login.username.clone()
                            } else {
                                format!("{} · {}", login.site, login.username)
                            },
                            ty::META,
                            t.c.ink_2,
                        ))
                        .children(shown.map(|password| look::words(password, ty::BODY, t.c.ink))),
                )
                .child(tools),
        );
    }
    let list = if s.login_list.is_empty() {
        look::hint(
            "None yet. When an application site needs an account, the assistant makes one with your email and saves it here.",
            t,
        )
    } else {
        rows
    };
    let ready = [&s.login_site, &s.login_user, &s.login_password]
        .iter()
        .all(|e| !e.text.trim().is_empty());
    let add = if s.login_adding {
        look::secondary("Adding", On::Sheet).busy(true).build(t)
    } else {
        look::secondary("Add", On::Sheet)
            .icon(&icons::PLUS)
            .build(t)
            .on_press(|s: &mut State| state::add_login(s))
    };
    let input = |e: El| e.grow(1.0).shrink().min_w(0.0);
    let form = col()
        .key("login-add")
        .w_full()
        .gap(4.0)
        .child(look::words("Add a login", ty::BODY_STRONG, t.c.ink))
        .child(look::meta(
            "For a site where you already have an account, such as linkedin.com. The assistant signs in with it when an application needs one.",
            t,
        ))
        .child(
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .mt(space::S - 4.0)
                .child(input(
                    look::input(&s.login_site, "Site", "Site address", On::Sheet)
                        .leading(&icons::LINK)
                        .build(|s: &mut State| &mut s.login_site, None, t),
                ))
                .child(input(
                    look::input(&s.login_user, "Email or username", "Email or username", On::Sheet)
                        .leading(&icons::USER_ROUND)
                        .build(|s: &mut State| &mut s.login_user, None, t),
                ))
                .child(input(
                    look::input(&s.login_password, "Password", "Password", On::Sheet)
                        .leading(&icons::KEY_ROUND)
                        .secure()
                        .build(
                            |s: &mut State| &mut s.login_password,
                            Some(Box::new(|s: &mut State, _: &mut Tx| state::add_login(s))),
                            t,
                        ),
                ))
                .children((ready || s.login_adding).then_some(add)),
        )
        .children(
            s.login_note
                .as_ref()
                .map(|e| look::status(Tone::Bad, false, &icons::CIRCLE_ALERT, e, t)),
        );
    Some(look::sheet(t).key("logins").child(look::section(
        "logins-section",
        "Job site logins",
        Some("Accounts the assistant made for you on application sites, and any you add so it can sign in. They stay on this computer, in a Deadbolt vault only the app opens."),
        col().w_full().gap(space::L).child(list).child(form),
        t,
    )))
}

/// The AI accounts the assistant runs on, several per provider when the person added more, with
/// the one in use marked and a way to switch, add another ChatGPT account, or connect another.
fn accounts(s: &State, t: &Look) -> El {
    let idle = matches!(s.sign_in, state::SignIn::Idle | state::SignIn::Failed(_));
    let mut rows = col().w_full();
    let mut first = true;
    for p in opencode::PROVIDERS
        .iter()
        .filter(|p| s.connected.iter().any(|c| c == p.id))
    {
        let mine: Vec<&opencode::Account> =
            s.accounts.iter().filter(|a| a.provider == p.id).collect();
        let several = mine.len() > 1;
        // (key, name, in use, account id to switch to)
        let entries: Vec<(String, String, bool, Option<String>)> = if mine.is_empty() {
            vec![(p.id.to_owned(), p.name.to_owned(), true, None)]
        } else {
            mine.iter()
                .enumerate()
                .map(|(i, a)| {
                    let name = match several {
                        true => format!("{} · Account {}", p.name, i + 1),
                        false => p.name.to_owned(),
                    };
                    (a.id.clone(), name, a.active, Some(a.id.clone()))
                })
                .collect()
        };
        for (key, name, active, id) in entries {
            if !first {
                rows = rows.child(look::rule(t));
            }
            first = false;
            let end = match (several, active, id) {
                (true, false, Some(id)) => {
                    let gone = id.clone();
                    row()
                        .gap(space::S)
                        .center_y()
                        .child(
                            look::secondary("Use this one", On::Sheet)
                                .small()
                                .build(t)
                                .key(format!("use-{key}"))
                                .on_press(move |s: &mut State| chat::use_account(s, &id)),
                        )
                        .child(
                            look::icon_button(
                                &icons::TRASH_2,
                                "Remove this account",
                                IconKind::Danger,
                                t,
                            )
                            .key(format!("remove-{key}"))
                            .on_press(move |s: &mut State| chat::remove_account(s, &gone)),
                        )
                }
                (true, true, _) => look::chip("In use", Tone::Good, Some(&icons::CHECK), t),
                _ => look::chip("Connected", Tone::Good, Some(&icons::CHECK), t),
            };
            rows = rows.child(
                row()
                    .key(format!("account-{key}"))
                    .w_full()
                    .py(space::S)
                    .gap(space::M)
                    .center_y()
                    .child(look::tile(
                        look::provider_mark(p.id, look::ICON, t),
                        32.0,
                        t.c.well,
                    ))
                    .child(look::line(name, ty::BODY_STRONG, t.c.ink).grow(1.0))
                    .child(end),
            );
        }
        // Another ChatGPT plan, say a work one: signed in to in the browser like the first.
        if matches!(p.connect, opencode::Connect::OAuth { .. }) {
            let id = p.id;
            let add = look::secondary(format!("Add another {} account", p.name), On::Sheet)
                .icon(&icons::PLUS)
                .small()
                .disabled(!idle)
                .build(t)
                .key(format!("add-{id}"));
            rows = rows.child(
                row()
                    .w_full()
                    .pb(space::S)
                    .pl(32.0 + space::M)
                    .child(if idle {
                        add.on_press(move |s: &mut State| state::connect_oauth(s, id))
                    } else {
                        add
                    }),
            );
        }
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
        col().w_full().gap(space::L).children((!s.connected.is_empty()).then_some(rows)).child(connect),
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
    change: Option<look::Submit<State>>,
    t: &Look,
) -> El {
    let input = look::input(edit, label, example, On::Sheet);
    let input = match change {
        Some(change) => input.build_live(get, change, None, t),
        None => input.build(get, None, t),
    };
    col()
        .key(format!("field-{label}"))
        .w_full()
        .gap(4.0)
        .child(look::words(label, ty::BODY_STRONG, t.c.ink))
        .child(look::meta(about, t))
        .child(input.mt(space::S - 4.0))
}

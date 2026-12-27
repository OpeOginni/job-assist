//! Profile: what the assistant knows about the person, in four parts under tabs: the CV and
//! documents, the job search, the saved answers, and accounts and settings.

use rune::{Align, El, FileDialogOptions, Side, TextEdit, Tx, col, row};

use super::icons;
use super::look::{self, IconKind, Look, On, READ_W, Tone, space, ty};
use super::notices;
use crate::chat;
use crate::files;
use crate::find;
use crate::opencode;
use crate::state::{self, ProfileTab, State};
use crate::store;
use crate::updates::{self, Status as Update};

/// The level choices and what each keeps in `profile.json` for the title filter.
const LEVELS: [(&str, &str); 4] = [
    ("Starting out", "junior"),
    ("Some experience", "mid"),
    ("Experienced", "senior"),
    ("Any", ""),
];

const TABS: [(ProfileTab, &str); 4] = [
    (ProfileTab::Cv, "CV and files"),
    (ProfileTab::Search, "Job search"),
    (ProfileTab::Answers, "Answers"),
    (ProfileTab::Accounts, "Settings"),
];

pub fn page(s: &State, t: &Look) -> El {
    let column = |e: El| {
        e.w_full()
            .max_w(READ_W)
            .self_center()
            .px(space::XL)
            .gap(space::L)
    };
    let part = match s.profile_tab {
        ProfileTab::Cv => vec![cv(s, t), documents(s, t)],
        ProfileTab::Search => vec![search(s, t)],
        ProfileTab::Answers => vec![super::answers::sheet(s, t)],
        ProfileTab::Accounts => [Some(accounts(s, t)), logins(s, t), Some(settings(s, t))]
            .into_iter()
            .flatten()
            .collect(),
    };
    let content = column(col().key("profile"))
        .pt(space::L)
        .pb(space::XL)
        .children(notices(s, t))
        .children(
            s.profile_note
                .as_ref()
                .map(|e| look::notice(&icons::CIRCLE_ALERT, Tone::Bad, e, None, None, t)),
        )
        .children(part);
    let tabs = look::tabs("Parts of your profile").children(TABS.map(|(tab, name)| {
        look::tab(name, s.profile_tab == tab, t)
            .key(format!("tab-{name}"))
            .on_press(move |s: &mut State| s.profile_tab = tab)
    }));
    // Stays in place while the rest scrolls, so Save is always in reach.
    let top = look::top_bar("profile-top", t).child(
        look::bar_column()
            // The first tab's words start where the sheets under them do.
            .pl(space::XL - space::S)
            .child(tabs)
            .child(rune::el().grow(1.0))
            .children(save_bar(s, t)),
    );
    col()
        .key("profile-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(top)
        .child(look::scroll_area(
            &format!("profile-scroll-{:?}", s.profile_tab),
            content,
            t,
        ))
        .children(login_menu(s, t))
}

/// The CV, folded to its first lines until the person asks to edit the text.
fn cv(s: &State, t: &Look) -> El {
    let over = s.drop_over == Some("cv");
    let empty = s.cv.text.trim().is_empty();
    let content = if s.cv_editing || empty {
        // Done folds it again once the text is saved; Save in the top bar keeps changes.
        let done = (!empty && s.cv.text == s.saved.cv).then(|| {
            look::secondary("Done", On::Sheet)
                .build(t)
                .key("cv-done")
                .on_press(|s: &mut State| s.cv_editing = false)
        });
        col()
            .w_full()
            .gap(space::M)
            .child(col().key("cv-field").w_full().child(look::text_area(
                &s.cv,
                "Your CV",
                "Paste the text of your CV here",
                14,
                |s: &mut State| &mut s.cv,
                t,
            )))
            .child(choose_file(s, done, t))
    } else {
        let edit = look::secondary("Edit text", On::Sheet)
            .icon(&icons::PENCIL)
            .build(t)
            .key("cv-edit")
            .on_press(|s: &mut State, tx: &mut Tx| {
                s.cv_editing = true;
                tx.focus_when_shown("cv-field", false);
            });
        col()
            .w_full()
            .gap(space::L)
            .child(cv_start(&s.cv.text, t))
            .child(choose_file(s, Some(edit), t))
    };
    drop_cv(look::sheet(t).key("cv"), "cv")
        .child(look::section(
            "cv-section",
            "Your CV",
            Some("Every job is compared with this, and the assistant only says what it backs up."),
            content,
            t,
        ))
        .children(over.then(|| look::drop_here("Drop your CV to read it", t)))
}

/// The first lines of a CV: the name, then the next two lines that are not a heading such as
/// "SUMMARY", which are usually how to reach the person and a line about them.
fn cv_start(text: &str, t: &Look) -> El {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let name = lines.next().unwrap_or_default();
    let mut rest = lines.filter(|l| !is_heading(l));
    let (reach, about) = (rest.next(), rest.next());
    row()
        .key("cv-start")
        .w_full()
        .gap(space::M)
        .items_start()
        .child(look::tile(
            look::glyph(&icons::FILE_USER, look::ICON, t.c.ink_2),
            40.0,
            t.c.well,
        ))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(look::line(name, ty::BODY_STRONG, t.c.ink))
                .children(reach.map(|l| look::line(l, ty::META, t.c.ink_2)))
                .children(about.map(|l| look::words(l, ty::BODY, t.c.ink_2).max_lines(2).mt(4.0))),
        )
}

/// A CV's section heading: a few words in capitals, such as "WORK EXPERIENCE".
fn is_heading(line: &str) -> bool {
    line.split_whitespace().count() <= 4
        && line.chars().any(char::is_alphabetic)
        && !line.chars().any(char::is_lowercase)
}

/// What the person is looking for: a line each, with the things they keep as tags.
fn search(s: &State, t: &Look) -> El {
    let lines = [
        line(
            "Roles",
            "",
            tags("Roles", &s.roles, |s| &mut s.roles, "Staff nurse", s, t),
            t,
        ),
        line(
            "Also called",
            "Other names employers use",
            tags(
                "Also called",
                &s.other_titles,
                |s| &mut s.other_titles,
                "Registered nurse",
                s,
                t,
            ),
            t,
        ),
        line(
            "Where",
            "Cities, countries or Remote",
            tags(
                "Where",
                &s.locations,
                |s| &mut s.locations,
                "Manchester",
                s,
                t,
            ),
            t,
        ),
        line("Level", "", level(s, t), t),
        line(
            "Avoid",
            "You get a warning when a job has these",
            tags("Avoid", &s.avoid, |s| &mut s.avoid, "Night shifts", s, t),
            t,
        ),
        line(
            EMPLOYERS,
            "Their jobs are checked every day",
            employers(s, t),
            t,
        ),
        line(
            "Job sites to watch",
            "Searched every day in your own Chrome",
            sites(s, t),
            t,
        ),
    ];
    let mut sheet = look::sheet(t).key("search").py(space::XS).gap(0.0);
    for (i, l) in lines.into_iter().enumerate() {
        if i > 0 {
            sheet = sheet.child(look::rule(t));
        }
        sheet = sheet.child(l);
    }
    sheet
}

/// A setting on one line: its name and a word about it on the left, the setting on the right.
fn line(name: &str, about: &str, setting: El, t: &Look) -> El {
    row()
        .key(format!("line-{name}"))
        .role("group")
        .label(name.to_owned())
        .w_full()
        .py(space::M + 2.0)
        .gap(space::L)
        .items_start()
        .child(
            col()
                .w(168.0)
                .pt(4.0)
                .child(look::words(name, ty::BODY_STRONG, t.c.ink))
                .children((!about.is_empty()).then(|| look::hint(about, t))),
        )
        .child(setting.grow(1.0).shrink().min_w(0.0))
}

type Field = fn(&mut State) -> &mut TextEdit;

const EMPLOYERS: &str = "Employers to follow";

/// How many tags a list shows before the rest fold away, and how many show then.
const FOLD_OVER: usize = 12;
const FOLDED: usize = 10;

/// How much of a list to show, and the button that shows the rest or folds it again. A list being
/// added to is open, so what was just added is in sight.
fn fold(name: &'static str, total: usize, s: &State, t: &Look) -> (usize, Option<El>) {
    if total <= FOLD_OVER || s.tag_adding == Some(name) {
        return (total, None);
    }
    let open = s.lists_open.contains(&name);
    let b = look::secondary(
        if open {
            "Show fewer".to_owned()
        } else {
            format!("Show all {total}")
        },
        On::Sheet,
    )
    .icon_end(if open {
        &icons::CHEVRON_UP
    } else {
        &icons::CHEVRON_DOWN
    })
    .small()
    .build(t)
    .key(format!("fold-{name}"))
    .on_press(
        move |s: &mut State| match s.lists_open.iter().position(|n| *n == name) {
            Some(at) => drop(s.lists_open.remove(at)),
            None => s.lists_open.push(name),
        },
    );
    (if open { total } else { FOLDED }, Some(b))
}

/// A list kept as comma separated text, shown as tags with an × each and "Add" at the end.
fn tags(name: &'static str, edit: &TextEdit, get: Field, example: &str, s: &State, t: &Look) -> El {
    let kept = store::split_list(&edit.text);
    let (show, more) = fold(name, kept.len(), s, t);
    let unknown = |words: &str| {
        name == EMPLOYERS
            && s.company_checks
                .iter()
                .any(|(n, known)| !known && n == words)
    };
    let tags = kept.iter().take(show).enumerate().map(|(i, words)| {
        let remove = look::tag_remove(words, t)
            .key(format!("tag-{name}-{i}"))
            .on_press(move |s: &mut State| {
                let mut kept = store::split_list(&get(s).text);
                if i < kept.len() {
                    kept.remove(i);
                }
                *get(s) = TextEdit::new(kept.join(", "));
                s.check_companies();
            });
        look::tag(words, unknown(words), Some(remove), t)
    });
    row()
        .w_full()
        .gap(6.0)
        .center_y()
        .flex_wrap()
        .children(tags)
        .children(more)
        .child(if s.tag_adding == Some(name) {
            adder(name, get, example, s, t)
        } else {
            add_button(name, t).on_press(move |s: &mut State, tx: &mut Tx| {
                s.tag_adding = Some(name);
                s.tag_text = TextEdit::default();
                tx.focus_when_shown("tag-text", false);
            })
        })
}

fn add_button(name: &str, t: &Look) -> El {
    look::secondary("Add", On::Sheet)
        .icon(&icons::PLUS)
        .small()
        .build(t)
        .key(format!("add-{name}"))
        .label(format!("Add to {name}"))
}

/// The box "Add" turns into. Return keeps what is typed and leaves the box open for the next
/// one; Escape closes it.
fn adder(name: &'static str, get: Field, example: &str, s: &State, t: &Look) -> El {
    let written = !s.tag_text.text.trim().is_empty();
    let done = look::secondary(if written { "Add" } else { "Done" }, On::Sheet)
        .small()
        .build(t)
        .key("tag-done")
        .self_center()
        .on_press(move |s: &mut State, tx: &mut Tx| keep_tag(s, get, tx));
    row()
        .key(format!("adding-{name}"))
        .gap(6.0)
        .center_y()
        .child(col().key("tag-text").w(200.0).child(
            look::input(&s.tag_text, format!("Add to {name}"), example, On::Sheet).build(
                |s: &mut State| &mut s.tag_text,
                Some(Box::new(move |s: &mut State, tx: &mut Tx| {
                    keep_tag(s, get, tx)
                })),
                t,
            ),
        ))
        .child(done)
        .on_key(|s: &mut State, ev: &rune::KeyEvent, _: &mut Tx| {
            let close = matches!(ev.key, rune::Key::Escape);
            if close {
                s.tag_adding = None;
            }
            close
        })
}

/// Adds what is typed to a list, or closes the box when nothing is.
fn keep_tag(s: &mut State, get: Field, tx: &mut Tx) {
    let mut kept = store::split_list(&get(s).text);
    let new = store::split_list(&s.tag_text.text);
    if new.is_empty() {
        s.tag_adding = None;
        return;
    }
    for words in new {
        if !kept.iter().any(|k| k.eq_ignore_ascii_case(&words)) {
            kept.push(words);
        }
    }
    *get(s) = TextEdit::new(kept.join(", "));
    s.tag_text = TextEdit::default();
    s.check_companies();
    tx.focus("tag-text", false);
}

/// How the app looks, and the person's own folder.
fn settings(s: &State, t: &Look) -> El {
    let available = matches!(s.update, Update::Available(_));
    let action = if available {
        s.update.label()
    } else {
        "Check for updates".into()
    };
    let update = look::secondary(action, On::Sheet)
        .icon(if available {
            &icons::EXTERNAL_LINK
        } else {
            &icons::REFRESH_CW
        })
        .small()
        .busy(s.update == Update::Checking)
        .build(t)
        .key("settings-update")
        .on_press(super::update_action);
    let about = match s.update {
        Update::Idle | Update::Available(_) => updates::INSTALLED.to_owned(),
        Update::Current => format!("{} · Up to date", updates::INSTALLED),
        _ => format!("{} · {}", updates::INSTALLED, s.update.label()),
    };
    let look_like = look::segmented("Appearance", t).children(
        [
            (chat::Theme::System, "Automatic"),
            (chat::Theme::Light, "Light"),
            (chat::Theme::Dark, "Dark"),
        ]
        .map(|(theme, name)| {
            look::segment(name, s.theme == theme, t)
                .key(format!("theme-{name}"))
                .on_press(move |s: &mut State| chat::set_theme(s, theme))
        }),
    );
    let submission = look::segmented("Application submission", t).children(
        [
            (false, "Notify me to submit"),
            (true, "Submit automatically"),
        ]
        .map(|(auto, label)| {
            look::segment(label, s.auto_submit == auto, t)
                .key(format!("auto-submit-{auto}"))
                .on_press(move |s: &mut State| s.set_auto_submit(auto))
        }),
    );
    let folder = row().child(
        look::secondary("Open my folder", On::Sheet)
            .icon(&icons::FOLDER_OPEN)
            .small()
            .build(t)
            .on_press(|s: &mut State| state::reveal_data(s)),
    );
    look::sheet(t)
        .key("settings")
        .py(space::XS)
        .gap(0.0)
        .child(line("Appearance", "", row().child(look_like), t))
        .child(look::rule(t))
        .child(line(
            "Applications",
            "",
            col().gap(space::S).child(row().child(submission)).child(look::hint(
                if s.auto_submit {
                    "When you start an application, the assistant can send it without another review. It pauses if it needs your help."
                } else {
                    "You'll get an alert in the app when the form is ready for review."
                },
                t,
            )),
            t,
        ))
        .child(look::rule(t))
        .child(line("App updates", &about, row().child(update), t))
        .child(look::rule(t))
        .child(line(
            "Your files",
            "Everything is kept on this computer",
            folder,
            t,
        ))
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
        add.on_press(|_: &mut State, tx: &mut Tx| files::pick(tx, false))
    };
    let over = s.drop_over == Some("documents");
    look::sheet(t)
        .key("documents")
        .on_drop_files(|s: &mut State, dropped: &[std::path::PathBuf], _: &mut Tx| {
            s.drop_over = None;
            files::add_all(s, dropped.to_vec(), false);
        })
        .on_drop_hover(|s: &mut State, over: bool, _: &mut Tx| {
            s.drop_over = over.then_some("documents");
        })
        .child(look::section(
        "documents-section",
        "Your other documents",
        Some("Certificates, references, an older CV. The assistant reads these when you ask about them, and keeps what it makes for you here."),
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
    .children(over.then(|| look::drop_here("Drop files to add them", t)))
}

/// Asks for the CV: a PDF, Word or text file, read into the CV box.
pub fn pick_cv(tx: &mut Tx) {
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
}

/// Makes a part of the screen take a dropped CV. `place` is its name in `drop_over`.
pub fn drop_cv(e: El, place: &'static str) -> El {
    e.on_drop_files(
        |s: &mut State, dropped: &[std::path::PathBuf], _: &mut Tx| {
            s.drop_over = None;
            if let Some(file) = dropped.first() {
                state::import_file(s, file);
            }
        },
    )
    .on_drop_hover(move |s: &mut State, over: bool, _: &mut Tx| {
        s.drop_over = over.then_some(place);
    })
}

/// `first` (Edit text or Done), "Choose a file", and what reading it came to.
fn choose_file(s: &State, first: Option<El>, t: &Look) -> El {
    let button = if s.importing {
        look::secondary("Reading your CV", On::Sheet)
            .busy(true)
            .build(t)
    } else {
        look::secondary("Choose a file", On::Sheet)
            .icon(&icons::UPLOAD)
            .build(t)
            .on_press(|_: &mut State, tx: &mut Tx| pick_cv(tx))
    };
    row()
        .w_full()
        .gap(space::M)
        .center_y()
        .flex_wrap()
        .children(first)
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
    let choices = look::segmented("Level", t).children(LEVELS.iter().enumerate().map(
        |(i, (label, value))| {
            look::segment(label, picked == Some(i), t)
                .key(format!("level-{value}"))
                .on_press(move |s: &mut State| s.seniority = TextEdit::new(*value))
        },
    ));
    col()
        .key("field-Level")
        .w_full()
        .gap(space::S)
        .child(choices)
        .children(picked.is_none().then(|| {
            look::meta(
                format!("Saved as \u{201c}{now}\u{201d}. Pick one to change it."),
                t,
            )
        }))
}

/// The employers the app cannot follow, in one plain line however many there are.
fn cannot_follow(s: &State, t: &Look) -> Option<El> {
    let names: Vec<&str> = s
        .company_checks
        .iter()
        .filter(|(_, known)| !known)
        .map(|(name, _)| name.as_str())
        .collect();
    let words = match names.as_slice() {
        [] => return None,
        [one] => {
            format!("We can't follow {one} yet. Add their jobs page to Job sites to watch instead.")
        }
        many => format!(
            "We can't follow the {} marked employers yet. Add their jobs pages to Job sites to watch instead.",
            many.len()
        ),
    };
    Some(
        row()
            .key("cannot-follow")
            .w_full()
            .gap(6.0)
            .child(look::status_mark(Tone::Caution, false, &icons::CIRCLE_ALERT, t).mt(2.0))
            .child(look::words(words, ty::META, t.c.ink_2).shrink()),
    )
}

/// The employers followed, the ones the app cannot follow, and the assistant's suggestions, each
/// with an Add button.
fn employers(s: &State, t: &Look) -> El {
    let suggest = if s.suggesting {
        look::secondary("Thinking of employers", On::Sheet)
            .busy(true)
            .small()
            .build(t)
    } else {
        look::secondary("Suggest some", On::Sheet)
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
                        .self_center()
                        .on_press(move |s: &mut State| state::add_employer(s, &add)),
                ),
        );
    }
    col()
        .w_full()
        .gap(space::S)
        .child(
            tags(
                EMPLOYERS,
                &s.companies,
                |s| &mut s.companies,
                "Moniepoint",
                s,
                t,
            )
            .child(suggest),
        )
        .children(cannot_follow(s, t))
        .children((!s.suggestions.is_empty()).then_some(rows))
}

/// The results pages the person saved from job sites, a box for another, and how the sites are
/// searched. Employers' own sites are always searched.
fn sites(s: &State, t: &Look) -> El {
    const NAME: &str = "Job sites to watch";
    let pages: Vec<(&String, String)> = s
        .sites
        .iter()
        .filter_map(|link| Some((link, find::page_host(link)?)))
        .collect();
    let (show, more) = fold(NAME, pages.len(), s, t);
    let kept = pages.into_iter().take(show).map(|(link, host)| {
        let gone = link.clone();
        let remove = look::tag_remove(&host, t)
            .key(format!("page-{link}"))
            .on_press(move |s: &mut State| state::toggle_site(s, &gone));
        look::tag(&host, false, Some(remove), t).help(link.clone())
    });
    let typed = s.site_link.text.trim();
    let never = find::never_opened(typed);
    let usable = find::watchable(typed);
    let add = look::secondary("Add", On::Sheet)
        .icon(&icons::PLUS)
        .build(t)
        .on_press(|s: &mut State| state::add_site_page(s));
    col()
        .key("site-link")
        .w_full()
        .gap(space::S)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .flex_wrap()
                .child(look::tag("Employers' own sites", false, None, t))
                .children(kept)
                .children(more),
        )
        .child(
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .child(
                    look::input(
                        &s.site_link,
                        "Link to a search results page",
                        "Paste the link of a search on any job site",
                        On::Sheet,
                    )
                    .leading(&icons::LINK)
                    .build(
                        |s: &mut State| &mut s.site_link,
                        Some(Box::new(|s: &mut State, _: &mut Tx| state::add_site_page(s))),
                        t,
                    )
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
                )
                .children(usable.then_some(add)),
        )
        .children((!typed.is_empty() && !usable).then(|| {
            look::status(
                Tone::Caution,
                false,
                &icons::CIRCLE_ALERT,
                &match never {
                    Some(site) => format!(
                        "The app doesn't open {site}. It finds the same jobs on employers' own sites, and you can still paste a link to one job."
                    ),
                    None => "Paste a public search link starting with https://".into(),
                },
                t,
            )
        }))
        .child(look::hint(
            "Save a search with your filters. The assistant checks it daily alongside employers' own sites.",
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
        let copy_id = login.id.clone();
        let copy = look::secondary(if copied { "Copied" } else { "Copy password" }, On::Sheet)
            .icon(if copied { &icons::CHECK } else { &icons::COPY })
            .small()
            .build(t)
            .key(format!("copy-{}", login.id))
            .on_press(move |s: &mut State, tx: &mut Tx| state::copy_password(s, &copy_id, tx));
        let menu = login.id.clone();
        let open = s.login_menu.as_deref() == Some(menu.as_str());
        let more = look::icon_button(
            &icons::ELLIPSIS,
            "More for this login",
            if open { IconKind::On } else { IconKind::Plain },
            t,
        )
        .key(format!("login-more-{}", login.id))
        .on_press(move |s: &mut State| {
            s.login_menu = (!open).then(|| menu.clone());
        });
        let not_opened = site_not_opened(&login.site).map(|site| {
            look::hint(
                format!("The app doesn't open {site}. It keeps this login for you to use."),
                t,
            )
        });
        rows = rows.child(
            row()
                .key(format!("login-{}", login.id))
                .role("listitem")
                .w_full()
                .py(space::S)
                .gap(space::M)
                .items_start()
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
                        .children(shown.map(|password| look::words(password, ty::BODY, t.c.ink)))
                        .children(not_opened),
                )
                .child(row().gap(6.0).mt(2.0).child(copy).child(more)),
        );
        if s.confirm_delete_login.as_deref() == Some(login.id.as_str()) {
            rows = rows.child(confirm_delete_login(login, t));
        }
    }
    let list = if s.login_list.is_empty() {
        look::hint(
            "None yet. When a site needs an account, the assistant makes one with your email and saves it here.",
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
        .child(look::meta(
            "For a site where you already have an account",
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
                    look::input(
                        &s.login_user,
                        "Email or username",
                        "Email or username",
                        On::Sheet,
                    )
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
    let typing = [&s.login_site, &s.login_user, &s.login_password]
        .iter()
        .any(|e| !e.text.is_empty());
    let form = if s.login_open || typing || s.login_note.is_some() {
        form
    } else {
        row().child(
            look::secondary("Add a login", On::Sheet)
                .icon(&icons::PLUS)
                .small()
                .build(t)
                .key("login-open")
                .on_press(|s: &mut State| s.login_open = true),
        )
    };
    Some(look::sheet(t).key("logins").child(look::section(
        "logins-section",
        "Job site logins",
        Some("The assistant signs in with these when an application needs an account. They are kept on this computer."),
        col().w_full().gap(space::L).child(list).child(form),
        t,
    )))
}

/// The open login's "More" menu: open its site, show or hide its password, delete it.
fn login_menu(s: &State, t: &Look) -> Option<El> {
    let id = s.login_menu.as_deref()?;
    let login = s.login_list.iter().find(|l| l.id == id)?;
    if s.profile_tab != ProfileTab::Accounts {
        return None;
    }
    let shown = s.login_shown.as_ref().is_some_and(|(i, _)| *i == login.id);
    let act = |key: &str, i, label: &str, danger, f: fn(&mut State, &str)| {
        let id = login.id.clone();
        look::menu_action(i, label, danger, t)
            .key(key.to_owned())
            .on_press(move |s: &mut State| {
                s.login_menu = None;
                f(s, &id);
            })
    };
    Some(
        look::menu(200.0, t)
            .key("login-menu")
            .role("menu")
            .label("More for this login")
            .anchored(
                format!("login-more-{}", login.id),
                Side::Bottom,
                Align::End,
                6.0,
            )
            .modal(true, |s: &mut State| s.login_menu = None)
            .child(act(
                "login-open",
                &icons::EXTERNAL_LINK,
                "Open site",
                false,
                state::open_login,
            ))
            .child(act(
                "login-show",
                if shown { &icons::EYE_OFF } else { &icons::EYE },
                if shown {
                    "Hide password"
                } else {
                    "Show password"
                },
                false,
                state::toggle_password,
            ))
            .child(look::rule(t))
            .child(act(
                "login-delete",
                &icons::TRASH_2,
                "Delete login",
                true,
                |s: &mut State, id: &str| s.confirm_delete_login = Some(id.to_owned()),
            )),
    )
}

/// Asks before a login is deleted: its password is kept nowhere else.
fn confirm_delete_login(login: &crate::logins::Login, t: &Look) -> El {
    let id = login.id.clone();
    let actions = row()
        .gap(space::S)
        .flex_wrap()
        .child(
            look::primary("Delete it")
                .icon(&icons::TRASH_2)
                .small()
                .build(t)
                .key("login-delete-yes")
                .on_press(move |s: &mut State| {
                    s.confirm_delete_login = None;
                    state::remove_login(s, &id);
                }),
        )
        .child(
            look::secondary("Keep it", On::Sheet)
                .small()
                .build(t)
                .key("login-delete-no")
                .on_press(|s: &mut State| s.confirm_delete_login = None),
        );
    look::notice(
        &icons::TRASH_2,
        Tone::Bad,
        "Delete this login?",
        Some(format!("The password for {} is kept only here. Once it's deleted, the app can't bring it back.", login.site)),
        Some(actions),
        t,
    )
    .key("confirm-delete-login")
}

/// The job sites the app no longer opens, by a login's host: LinkedIn and Indeed, in any country.
fn site_not_opened(host: &str) -> Option<&'static str> {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    // Any part of the host but the last, so "uk.indeed.com" and "indeed.co.uk" count.
    let named = |name: &str| host.split('.').rev().skip(1).any(|part| part == name);
    if named("linkedin") {
        Some("LinkedIn")
    } else if named("indeed") {
        Some("Indeed")
    } else {
        None
    }
}

/// The AI accounts the assistant runs on, several per provider when the person added more, with
/// the one in use marked and a way to switch to or remove the others. "Add an AI account" opens
/// the first-run account step over this screen.
fn accounts(s: &State, t: &Look) -> El {
    let mut rows = col()
        .key("account-list")
        .role("list")
        .label("AI accounts")
        .w_full();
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
                (true, true, _) => {
                    look::chip("In use", Tone::Good, Some(&icons::CHECK), t).self_center()
                }
                _ => look::chip("Connected", Tone::Good, Some(&icons::CHECK), t).self_center(),
            };
            rows = rows.child(
                row()
                    .key(format!("account-{key}"))
                    .role("listitem")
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
    }
    let add = match &s.phase {
        state::Phase::Ready => {
            // A sign-in left waiting in the browser: back to it, where its code shows.
            let waiting = matches!(s.sign_in, state::SignIn::Waiting { .. });
            row().child(
                look::secondary(
                    if waiting {
                        "Finish signing in"
                    } else {
                        "Add an AI account"
                    },
                    On::Sheet,
                )
                .icon(if waiting {
                    &icons::LOG_IN
                } else {
                    &icons::PLUS
                })
                .build(t)
                .key("add-account")
                .on_press(|s: &mut State| {
                    s.adding_account = true;
                    s.setup_open = true;
                }),
            )
        }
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
        Some("The assistant runs on these. You pick the model in the Assistant."),
        col()
            .w_full()
            .gap(space::L)
            .children((!s.connected.is_empty()).then_some(rows))
            .child(add),
        t,
    ))
}

/// Save, while there is something to save. Sits in the header so it is always in reach.
fn save_bar(s: &State, t: &Look) -> Option<El> {
    if !s.profile_changed() && s.profile_note.is_none() {
        return None;
    }
    Some(
        look::primary("Save")
            .build(t)
            .self_center()
            .key("save-profile")
            .on_press(|s: &mut State| state::save_profile(s)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::Paths;
    use rune::{Env, Runtime};

    #[test]
    fn linkedin_and_indeed_logins_are_named() {
        assert_eq!(site_not_opened("linkedin.com"), Some("LinkedIn"));
        assert_eq!(site_not_opened("www.LinkedIn.com."), Some("LinkedIn"));
        assert_eq!(site_not_opened("uk.indeed.com"), Some("Indeed"));
        assert_eq!(site_not_opened("indeed.co.uk"), Some("Indeed"));
        assert_eq!(site_not_opened("acme.wd3.myworkdayjobs.com"), None);
        assert_eq!(site_not_opened("notindeed.com"), None);
        assert_eq!(site_not_opened("indeed"), None);
    }

    /// A window on a scene, over a folder of its own.
    fn open(scene: &str) -> (Runtime<State>, std::path::PathBuf) {
        let root =
            std::env::temp_dir().join(format!("jsa-profile-{}", uuid::Uuid::new_v4().simple()));
        let paths = Paths::under(root.join("data"), root.clone());
        paths.ensure().unwrap();
        let mut s = State::open(paths, None);
        let found = super::super::scenes::SCENES
            .iter()
            .find(|(name, _)| *name == scene);
        found.unwrap_or_else(|| panic!("{scene}")).1(&mut s);
        let mut rt = Runtime::new(s, super::super::view, (1040.0, 690.0), Env::new(false, 2.0));
        rt.frame(1.0);
        (rt, root)
    }

    fn shown(rt: &Runtime<State>, key: &str) -> bool {
        rt.elements()
            .into_iter()
            .any(|e| e.key.as_deref() == Some(key))
    }

    fn click(rt: &mut Runtime<State>, key: &str) {
        let found = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key));
        let r = found
            .unwrap_or_else(|| panic!("{key} is not on screen"))
            .rect;
        let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..3 {
            rt.frame(0.016);
        }
    }

    #[test]
    fn submission_is_opt_in_and_survives_reopening() {
        let (mut rt, root) = open("profile-accounts");
        assert!(!rt.state.auto_submit);
        click(&mut rt, "auto-submit-true");
        assert!(rt.state.auto_submit);
        chat::set_theme(&mut rt.state, chat::Theme::Dark);
        assert!(State::open(rt.state.paths.clone(), None).auto_submit);
        click(&mut rt, "auto-submit-false");
        assert!(!State::open(rt.state.paths.clone(), None).auto_submit);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn application_alert_opens_the_right_job() {
        let (mut rt, root) = open("applications-need-you");
        let id = rt.state.jobs[0].0.id.clone();
        rt.state.notify_application(&id, "Needs verification");
        assert_eq!(rt.state.application_alerts.len(), 1);
        click(&mut rt, "view-application-alert");
        assert_eq!(rt.state.selected.as_ref(), Some(&id));
        assert!(rt.state.application_alerts.is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    /// A login's "More" opens its menu; Escape closes it.
    #[test]
    fn a_login_has_a_menu() {
        let (mut rt, root) = open("profile-logins");
        assert!(shown(&rt, "copy-b20c") && !shown(&rt, "login-menu"));
        click(&mut rt, "login-more-b20c");
        assert_eq!(rt.state.login_menu.as_deref(), Some("b20c"));
        assert!(shown(&rt, "login-delete"));
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        for _ in 0..3 {
            rt.frame(0.016);
        }
        assert!(rt.state.login_menu.is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    /// The CV shows its first lines; "Edit text" opens the text and Done folds it again.
    #[test]
    fn the_cv_folds() {
        let (mut rt, root) = open("profile");
        assert!(shown(&rt, "cv-start") && !shown(&rt, "cv-field"));
        click(&mut rt, "cv-edit");
        assert!(shown(&rt, "cv-field") && shown(&rt, "cv-done"));
        click(&mut rt, "cv-done");
        // Let the text box finish fading out.
        for _ in 0..60 {
            rt.frame(0.016);
        }
        assert!(shown(&rt, "cv-start") && !shown(&rt, "cv-field"));
        let _ = std::fs::remove_dir_all(root);
    }

    /// "Add an AI account" opens only the account step, with the way back to Settings.
    #[test]
    fn another_account_is_added_on_the_account_step() {
        let (mut rt, root) = open("profile-accounts");
        click(&mut rt, "add-account");
        assert!(rt.state.setup_open);
        assert!(shown(&rt, "connect-openai") && shown(&rt, "connect-claude-agent"));
        assert!(!shown(&rt, "finish-setup"), "not the end of first run");
        click(&mut rt, "back-to-settings");
        assert!(!rt.state.setup_open);
        assert_eq!(rt.state.profile_tab, ProfileTab::Accounts);
        let _ = std::fs::remove_dir_all(root);
    }
}

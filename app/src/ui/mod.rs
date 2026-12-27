//! What the person sees. Views are plain functions of the state.
//!
//! The window is warm paper: a sidebar (the screens, and what the assistant is busy with) sits
//! straight on it beside the open screen. On first run the setup steps take the whole window.
//! The look is "Paper and Ink"; see `STYLE.md` and `look.rs`.

mod answers;
mod applications;
mod apply;
mod assistant;
pub mod documents;
mod icons;
mod jobs;
pub mod look;
mod profile;
#[cfg(debug_assertions)]
pub mod scenes;
mod setup;

use rune::{Cx, El, HelpLook, Icon, Key, KeyEvent, Side, Tx, col, el, row, text};

use crate::browse::BrowseStatus;
use crate::chat;
use crate::state::{self, Phase, ProfileTab, Question, Screen, State};
use crate::updates::{self, Status as Update};
use look::{Look, On, Tone, space, ty};

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = Look::new(cx.system_dark());
    cx.help_look(
        HelpLook::system(t.dark)
            .fill(t.c.ink)
            .ink(t.c.on_ink)
            .radius(8.0)
            .delay(0.3)
            .on_focus(true),
    );
    // An open job needs the room: in a narrow window the rail shows only its icons meanwhile.
    let fold = matches!(s.screen, Screen::Jobs)
        && s.selected.is_some()
        && cx.window_width() < FOLD_RAIL_BELOW;
    let now = cx.unix_ms() as u64;
    let window = if s.setup_open {
        setup::page(s, &t)
    } else {
        if !s.chats.is_empty() {
            // So the times beside the chats stay true while nothing else happens.
            let fresh = s.chats.iter().any(|c| now < c.updated + 3_600_000);
            cx.wake_at_unix((now + if fresh { 60_000 } else { 3_600_000 }) as i64);
        }
        shell(s, fold, now, &t)
    };
    let mut overlays = match s.screen {
        _ if s.setup_open => Vec::new(),
        Screen::Assistant => assistant::overlays(s, &t),
        Screen::Jobs => jobs::overlays(s, &t),
        _ => Vec::new(),
    };
    if let Some(id) = s.deleting_chat.as_deref().filter(|_| !s.setup_open) {
        overlays.push(assistant::confirm_delete_chat(id, &t));
    }
    rune_kit::root(window, overlays)
}

/// Keys nothing on screen took. A text field that has the keyboard keeps what is typed.
pub fn window_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.setup_open {
        return false;
    }
    match (s.screen, &ev.key) {
        // Escape closes the open job, back to the whole list.
        (Screen::Jobs, Key::Escape) if s.selected.is_some() => jobs::close_job(s, tx),
        // With a question on screen, a number picks its answer and Return goes on.
        (screen, Key::Text(_) | Key::Enter) => {
            let asked = match screen {
                Screen::Assistant => s.chat_question(),
                Screen::Jobs => s.questions.iter().find(|q| {
                    s.selected.is_some()
                        && s.job_for_session(&q.session).map(|j| &j.id) == s.selected.as_ref()
                }),
                _ => None,
            };
            let Some(form) = asked.map(|q| q.form.clone()) else {
                return false;
            };
            match &ev.key {
                Key::Text(n) => match n.parse::<usize>() {
                    Ok(n @ 1..=9) => state::pick_answer(s, &form, n - 1),
                    _ => return false,
                },
                _ => state::next_answer(s, &form),
            }
        }
        _ => return false,
    }
    true
}

fn shell(s: &State, fold: bool, now: u64, t: &Look) -> El {
    let page = match s.screen {
        Screen::Jobs => jobs::page(s, t),
        Screen::Applications => applications::page(s, t),
        Screen::Profile => profile::page(s, t),
        Screen::Assistant => assistant::page(s, t),
    };
    let panel = col()
        .key("panel")
        .role("main")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(page);
    row()
        .key("window")
        .w_full()
        .h_full()
        .fill(t.c.canvas)
        .child(sidebar(s, fold, now, t))
        .child(panel)
}

/// What sits above every screen's content: a start failure, an error, and questions.
fn notices(s: &State, t: &Look) -> Vec<El> {
    let mut out = Vec::new();
    if !s.setup_open
        && let Some((id, message)) = s.application_alerts.first()
        && let Some((job, _)) = s.jobs.iter().find(|(job, _)| &job.id == id)
    {
        let open = id.clone();
        let dismiss = id.clone();
        let about = look::dotted([jobs::employer(job), jobs::job_name(job)]);
        out.push(
            look::sheet(t)
                .key(format!("application-alert-{id}"))
                .py(space::M)
                .child(
                    row()
                        .w_full()
                        .gap(space::S)
                        .center_y()
                        .child(
                            col()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .child(look::line(message, ty::BODY_STRONG, t.c.ink))
                                .child(look::line(about, ty::META, t.c.ink_2)),
                        )
                        .child(
                            look::secondary("View application", On::Sheet)
                                .small()
                                .build(t)
                                .key("view-application-alert")
                                .on_press(move |s: &mut State| s.open_job(&open)),
                        )
                        .child(
                            look::icon_button(
                                &icons::X,
                                "Dismiss notification",
                                look::IconKind::Plain,
                                t,
                            )
                            .key("dismiss-application-alert")
                            .on_press(move |s: &mut State| {
                                s.application_alerts.retain(|(job, _)| job != &dismiss)
                            }),
                        ),
                ),
        );
    }
    if let Phase::Failed(e) = &s.phase {
        out.push(look::sheet(t).key("start-failed").child(start_failed(e, t)));
    }
    if let Some(e) = &s.error {
        let close = look::secondary("Dismiss", On::Sheet)
            .icon(&icons::X)
            .small()
            .build(t)
            .on_press(|s: &mut State| s.error = None);
        out.push(
            look::sheet(t).key("error").py(space::L).child(
                row()
                    .w_full()
                    .gap(space::M)
                    .items_start()
                    .child(
                        look::notice(
                            &icons::CIRCLE_ALERT,
                            Tone::Bad,
                            e,
                            None,
                            setup_button(e, t),
                            t,
                        )
                        .grow(1.0)
                        .shrink(),
                    )
                    .child(close),
            ),
        );
    }
    // Searching the job sites needs the browser extension. Nothing shows for a Chrome that was
    // connected before and is only closed: a search says so when it needs it.
    if s.extension == Some(BrowseStatus::NotConnected { paired: false })
        && !s.setup_open
        && matches!(s.screen, Screen::Jobs | Screen::Assistant)
    {
        out.push(setup::extension_notice(s, t));
    }
    for q in &s.questions {
        match s.job_for_session(&q.session) {
            // A question about a job lives in that job, like a message in its own session.
            // Elsewhere it shows as one line that takes the person there.
            Some(job)
                if !s.setup_open
                    && s.screen == Screen::Jobs
                    && s.selected.as_deref() == Some(job.id.as_str()) => {}
            Some(job) => out.push(question_banner(&job.id, &jobs::job_name(job), t)),
            // One in the chat takes the composer's place there.
            None if s.screen == Screen::Assistant => {}
            None => out.push(chat_question_banner(t)),
        }
    }
    out
}

/// The assistant did not start: what to do about it, and the details for whoever helps.
pub(crate) fn start_failed(e: &str, t: &Look) -> El {
    let details = e.to_owned();
    let actions = row()
        .gap(space::S)
        .flex_wrap()
        .child(
            look::primary("Try again")
                .icon(&icons::REFRESH_CW)
                .build(t)
                .key("retry-start")
                .on_press(state::retry_start),
        )
        .child(
            look::secondary("Copy the details", On::Sheet)
                .icon(&icons::COPY)
                .build(t)
                .key("copy-details")
                .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(details.clone())),
        );
    look::notice(
        &icons::CIRCLE_ALERT,
        Tone::Bad,
        "The assistant could not start",
        Some("Your jobs and documents are safe. Try again, and if it keeps happening, restart your computer. The details help if you ask someone for help.".into()),
        Some(actions),
        t,
    )
}

/// "Open Setup", for a problem whose fix is there, such as connecting an AI account. Someone who
/// is signed in already goes to their accounts instead, where another can be connected.
pub(crate) fn setup_button(problem: &str, t: &Look) -> Option<El> {
    crate::opencode::opens_setup(problem).then(|| {
        look::primary("Open Setup")
            .icon_end(&icons::ARROW_RIGHT)
            .small()
            .build(t)
            .key("open-setup")
            .on_press(|s: &mut State| {
                s.error = None;
                if s.signed_in() {
                    s.screen = Screen::Profile;
                    s.profile_tab = ProfileTab::Accounts;
                } else {
                    s.setup_open = true;
                }
            })
    })
}

/// A question waiting in a job the person is not looking at: one line and a way there.
fn question_banner(job_id: &str, job: &str, t: &Look) -> El {
    let id = job_id.to_owned();
    banner(
        format!("question-banner-{job_id}"),
        format!("About {job}"),
        t,
        move |s| {
            s.setup_open = false;
            s.open_job(&id);
        },
    )
}

/// A question in the chat, seen from another screen.
fn chat_question_banner(t: &Look) -> El {
    banner(
        "question-banner-chat".into(),
        "In your chat".into(),
        t,
        |s| {
            s.screen = Screen::Assistant;
        },
    )
}

fn banner(key: String, about: String, t: &Look, go: impl Fn(&mut State) + 'static) -> El {
    let answer = look::primary("Answer")
        .icon_end(&icons::ARROW_RIGHT)
        .small()
        .build(t)
        .self_center()
        .on_press(move |s: &mut State| go(s));
    look::sheet(t).key(key).py(space::M).px(space::L).child(
        row()
            .w_full()
            .gap(space::M)
            .center_y()
            .child(look::tile(
                look::glyph(&icons::MESSAGE_CIRCLE_QUESTION_MARK, look::ICON, t.c.accent),
                32.0,
                t.c.accent_tint,
            ))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(look::line(
                        "The assistant has a question for you",
                        ty::BODY_STRONG,
                        t.c.ink,
                    ))
                    .child(look::line(about, ty::META, t.c.ink_2)),
            )
            .child(answer),
    )
}

/// The questions waiting in one job, shown inside its detail.
pub(crate) fn job_questions(s: &State, job_id: &str, t: &Look) -> Vec<El> {
    s.questions
        .iter()
        .filter(|q| {
            s.job_for_session(&q.session)
                .is_some_and(|job| job.id == job_id)
        })
        .map(|q| question(q, None, t))
        .collect()
}

// ---- Sidebar ------------------------------------------------------------------------------------

const SIDEBAR_W: f32 = 232.0;
/// On a Mac the window's own buttons sit at the rail's top left, at this spot on every macOS
/// version (AppKit's own spot moves between versions), in a band above the screens' names.
pub const TRAFFIC_LIGHTS: (f32, f32) = (16.0, 15.0);
const MAC: bool = cfg!(target_os = "macos");
/// Collapsed, the rail is as wide as the Mac's three buttons with their margin either side.
const SIDEBAR_W_COLLAPSED: f32 = if MAC { 88.0 } else { 64.0 };
/// The band at the rail's top: the Mac's buttons, and the one that collapses the rail.
const RAIL_BAND: f32 = if MAC { 44.0 } else { 50.0 };
/// Narrower than this, the rail folds to its icons while a job is open.
const FOLD_RAIL_BELOW: f32 = 1000.0;

/// `fold`: the window is too narrow for the whole rail beside an open job. That is the width's
/// doing, so the person's own choice is kept for when there is room again.
fn sidebar(s: &State, fold: bool, now: u64, t: &Look) -> El {
    let collapsed = s.sidebar_collapsed || fold;
    // The only numbers here are things that wait for the person.
    let waiting = s.jobs.iter().filter(|(j, _)| s.needs_person(j)).count();
    let nav = col()
        .key("nav")
        .role("list")
        .gap(NAV_GAP)
        // Many chats scroll among themselves, so every screen's name stays in reach.
        .shrink()
        .min_h(0.0)
        .child(nav_item(
            Screen::Jobs,
            "Jobs",
            &icons::BRIEFCASE,
            0,
            None,
            Vec::new(),
            s.screen == Screen::Jobs,
            collapsed,
            t,
        ))
        .children(assistant_nav(s, collapsed, now, t))
        .child(nav_item(
            Screen::Applications,
            "Applications",
            &icons::LIST_CHECKS,
            waiting,
            None,
            Vec::new(),
            s.screen == Screen::Applications,
            collapsed,
            t,
        ))
        .child(nav_item(
            Screen::Profile,
            "Profile",
            &icons::USER_ROUND,
            0,
            None,
            Vec::new(),
            s.screen == Screen::Profile,
            collapsed,
            t,
        ));

    // Folded by the width, the rail has no button to open it: only a wider window could.
    let toggle = (s.sidebar_collapsed || !fold).then(|| {
        look::rail_icon_button(
            if collapsed {
                &icons::PANEL_LEFT_OPEN
            } else {
                &icons::PANEL_LEFT_CLOSE
            },
            if collapsed {
                "Expand sidebar"
            } else {
                "Collapse sidebar"
            },
            t,
        )
        .key("sidebar-toggle")
        .help(if collapsed {
            "Expand sidebar"
        } else {
            "Collapse sidebar"
        })
        .help_side(Side::Right)
        .on_press(|s: &mut State| s.sidebar_collapsed = !s.sidebar_collapsed)
    });

    let band = row()
        .key("rail-band")
        .w_full()
        .h(RAIL_BAND)
        .center_y()
        .window_drag();
    // Beside the Mac's buttons while there is room, else under them.
    let header = match toggle {
        None => vec![band],
        Some(toggle) if collapsed && MAC => {
            vec![band, row().w_full().justify_center().child(toggle)]
        }
        Some(toggle) if collapsed => vec![band.justify_center().child(toggle)],
        Some(toggle) => vec![band.justify_end().child(toggle)],
    };

    look::rail(t)
        .key("sidebar")
        .role("navigation")
        .w(if collapsed {
            SIDEBAR_W_COLLAPSED
        } else {
            SIDEBAR_W
        })
        .px(if collapsed { space::S } else { 10.0 })
        .pb(space::M)
        .gap(space::S)
        .child(
            col()
                .w_full()
                .shrink()
                .min_h(0.0)
                .gap(if MAC && !collapsed { 0.0 } else { space::S })
                .children(header)
                .child(nav),
        )
        .child(el().grow(1.0))
        .children(engine_status(s, collapsed, t))
        .child(look::rule(t))
        .child(version_footer(s, collapsed, t))
}

fn update_action(s: &mut State, tx: &mut Tx) {
    if let Update::Available(version) = &s.update {
        let link = format!("https://github.com/OpeOginni/job-assist/releases/tag/v{version}");
        if let Err(e) = tx.open_url(&link) {
            s.error = Some(format!("Couldn't open the release: {e}"));
        }
    } else {
        updates::check(s, true);
    }
}

fn version_footer(s: &State, collapsed: bool, t: &Look) -> El {
    let available = matches!(s.update, Update::Available(_));
    let label = s.update.label();
    let tip = if available || s.update == Update::Checking {
        label.clone()
    } else {
        "Check for updates".into()
    };
    let icon = if available {
        &icons::EXTERNAL_LINK
    } else {
        &icons::REFRESH_CW
    };
    let button = look::rail_icon_button(icon, &tip, t)
        .key("update-action")
        .help(format!("{} · {tip}", updates::INSTALLED))
        .help_side(Side::Right)
        .on_press(update_action);
    if collapsed {
        return row().w_full().justify_center().child(button);
    }
    let mut footer = col().w_full().px(space::S).gap(space::XS);
    if s.update != Update::Idle {
        let status = look::line(
            label,
            ty::META,
            if available { t.c.accent } else { t.c.ink_2 },
        );
        footer = footer.child(if available {
            status
                .role("button")
                .focusable(true)
                .on_press(update_action)
        } else {
            status.role("status")
        });
    }
    footer.child(
        row()
            .w_full()
            .center_y()
            .child(look::line(updates::INSTALLED, ty::META, t.c.ink_2).grow(1.0))
            .child(button),
    )
}

/// How many chats the sidebar lists until the person asks for all of them.
const CHATS_SHOWN: usize = 10;
const CHAT_ROW: f32 = 28.0;
/// Between the sidebar's items.
const NAV_GAP: f32 = 2.0;
const CHAT_WAIT: &str = "Wait for the assistant to finish, or stop it first";

/// The Assistant's item, with "New chat" at its end, and the latest chats under it, pinned ones
/// first. They fold away. The open chat's row is the raised one while it is in sight, else the
/// Assistant's is, which then also says that it is working or waits for an answer.
fn assistant_nav(s: &State, collapsed: bool, now: u64, t: &Look) -> Vec<El> {
    let mut chats: Vec<_> = s.chats.iter().collect();
    // The rest stay the latest first.
    chats.sort_by_key(|c| !c.pinned);
    if !s.chats_all {
        chats.truncate(CHATS_SHOWN);
    }
    let open = !collapsed && !s.chats_folded && !chats.is_empty();
    let in_sight = open && chats.iter().any(|c| c.id == s.chat_id);
    let raised = s.screen == Screen::Assistant && !in_sight;
    let asks = s.chat_question().is_some();
    let item = |fold: Option<El>, end: Vec<El>| {
        nav_item(
            Screen::Assistant,
            "Assistant",
            &icons::MESSAGE_SQUARE,
            usize::from(asks && !in_sight),
            fold,
            end,
            raised,
            collapsed,
            t,
        )
    };
    if collapsed {
        // Only beside the conversation: on another screen a lone plus would not say what it adds.
        let add = (s.screen == Screen::Assistant).then(|| {
            row()
                .w_full()
                .justify_center()
                .child(new_chat_button(s, false, t))
        });
        return [item(None, Vec::new())].into_iter().chain(add).collect();
    }
    let fold = (!s.chats.is_empty()).then(|| {
        let label = match s.chats_folded {
            true => "Show chats",
            false => "Hide chats",
        };
        look::rail_fold(!s.chats_folded, label, raised, t)
            .key("fold-chats")
            // At once: rows fading out under the screens' names sliding up read as a mess.
            .on_press(|s: &mut State, tx: &mut Tx| {
                tx.instant();
                s.chats_folded = !s.chats_folded;
            })
    });
    let working = (s.chat_busy && !asks && !in_sight)
        .then(|| look::spinner(look::ICON_SMALL, t.c.ink_2, t).help(ANSWERING));
    let add = new_chat_button(s, raised, t);
    let item = item(fold, working.into_iter().chain([add]).collect())
        .pr(RAIL_END)
        .hover_group();
    if !open {
        return vec![item];
    }
    let rows = col()
        .w_full()
        .children(chats.iter().map(|c| chat_item(c, s, now, t)));
    let list = col()
        .key("chats")
        .role("list")
        .label("Your chats")
        .w_full()
        .h(chats.len() as f32 * CHAT_ROW)
        .shrink()
        .min_h(0.0)
        .child(look::scroll_area("chats-scroll", rows, t));
    let more = (s.chats.len() > CHATS_SHOWN).then(|| {
        let (i, label) = match s.chats_all {
            true => (&icons::CHEVRON_UP, "Show fewer"),
            false => (&icons::CHEVRON_DOWN, "Show all"),
        };
        look::rail_item(false, t)
            .key("all-chats")
            .role("button")
            .label(label)
            .h(CHAT_ROW)
            .pl(CHAT_INDENT)
            .pr(10.0)
            .center_y()
            .child(look::line(label, ty::META, t.c.hint).grow(1.0))
            .child(look::glyph(i, look::ICON_SMALL, t.c.hint))
            .on_press(|s: &mut State, tx: &mut Tx| {
                tx.instant();
                s.chats_all = !s.chats_all;
            })
    });
    let tail = el().h(space::XS);
    [item, list].into_iter().chain(more).chain([tail]).collect()
}

fn new_chat_button(s: &State, raised: bool, t: &Look) -> El {
    let b = look::rail_item_button(&icons::PLUS, "New chat", raised, t).key("new-chat");
    if !chat::can_switch(s) {
        return b
            .help(CHAT_WAIT)
            .focusable(false)
            .opacity(0.4)
            .aria_disabled(true);
    }
    b.on_press(|s: &mut State| {
        s.screen = Screen::Assistant;
        chat::new_chat(s);
    })
}

/// Lines a chat's name up with the Assistant's own, and its button with the one above.
const CHAT_INDENT: f32 = 36.0;
const RAIL_END: f32 = 5.0;

const ANSWERING: &str = "Answering";

/// A saved chat on one line, in the columns of the items above it: a mark under their icons while
/// the assistant works in it or waits for the person, its name, and how long ago it was. Pin and
/// delete take the time's place while the pointer or the keyboard is on it.
fn chat_item(c: &chat::ChatEntry, s: &State, now: u64, t: &Look) -> El {
    let open = c.id == s.chat_id;
    let raised = open && s.screen == Screen::Assistant;
    let (mark, state) = if open && s.chat_question().is_some() {
        let ask = &icons::MESSAGE_CIRCLE_QUESTION_MARK;
        let mark = look::glyph(ask, look::ICON_SMALL, t.c.accent);
        (Some(mark), "waiting for your answer")
    } else if open && s.chat_busy {
        let mark = look::spinner(look::ICON_SMALL, t.c.ink_2, t);
        (Some(mark), "answering")
    } else {
        (None, "")
    };
    let mut said = vec![c.title.clone(), state.to_owned()];
    if c.pinned {
        said.push("pinned".into());
    }
    let row = look::rail_item(raised, t)
        .key(format!("chat-{}", c.id))
        .role("listitem")
        .label(look::dotted(said))
        .h(CHAT_ROW)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .child(row().w(look::ICON).justify_center().children(mark))
        .child(
            look::line(
                c.title.clone(),
                if raised { ty::META_STRONG } else { ty::META },
                if raised { t.c.ink } else { t.c.ink_2 },
            )
            .grow(1.0),
        )
        .child(match c.pinned {
            true => look::glyph(&icons::PIN, look::ICON_SMALL, t.c.hint),
            false => look::line(chat::ago(c.updated, now), ty::AGO, t.c.hint),
        })
        .help_side(Side::Right);
    if !chat::can_switch(s) {
        // The open one still leads back to its conversation from another screen.
        return match open {
            true => row.on_press(|s: &mut State| s.screen = Screen::Assistant),
            false => row
                .help(CHAT_WAIT)
                .focusable(false)
                .opacity(0.4)
                .aria_disabled(true),
        };
    }
    let (id, pin, bin) = (c.id.clone(), c.id.clone(), c.id.clone());
    let (pin_icon, pin_label) = match c.pinned {
        true => (&icons::PIN_OFF, "Unpin"),
        false => (&icons::PIN, "Pin to the top"),
    };
    let actions = vec![
        look::rail_row_button(&icons::TRASH_2, "Delete this chat", raised, true, t)
            .key(format!("delete-{}", c.id))
            .on_press(move |s: &mut State| s.deleting_chat = Some(bin.clone())),
        look::rail_row_button(pin_icon, pin_label, raised, false, t)
            .key(format!("pin-{}", c.id))
            .on_press(move |s: &mut State| chat::pin_chat(s, &pin)),
    ];
    let asked = s.deleting_chat.as_ref() == Some(&c.id);
    let row = if asked && !raised {
        row.fill(t.c.rail_hover)
    } else {
        row
    };
    row.hover_group()
        .child(look::rail_row_actions(actions, raised, asked, t))
        .help(look::dotted([c.title.clone(), chat::day(c.updated)]))
        .on_press(move |s: &mut State| {
            s.screen = Screen::Assistant;
            chat::open_chat(s, &id);
        })
}

/// One of the sidebar's screens. `fold` follows its name, and `end` holds the buttons at its end.
#[allow(clippy::too_many_arguments)]
fn nav_item(
    screen: Screen,
    label: &'static str,
    i: &'static Icon,
    needs: usize,
    fold: Option<El>,
    end: Vec<El>,
    on: bool,
    collapsed: bool,
    t: &Look,
) -> El {
    let tip = match needs {
        0 => label.to_owned(),
        1 => format!("{label} (1 needs you)"),
        n => format!("{label} ({n} need you)"),
    };
    let item = look::rail_item(on, t)
        .key(format!("nav-{label}"))
        .role("listitem")
        .label(tip.clone())
        .h(CONTROL_ROW);
    let item = if collapsed {
        item.center()
            .child(look::glyph(
                i,
                look::ICON,
                if on { t.c.ink } else { t.c.ink_2 },
            ))
            .help(tip)
            .help_side(Side::Right)
    } else {
        item.px(10.0)
            .gap(10.0)
            .center_y()
            .child(look::glyph(
                i,
                look::ICON,
                if on { t.c.ink } else { t.c.ink_2 },
            ))
            .child(
                row()
                    .grow(1.0)
                    .gap(space::XS)
                    .center_y()
                    .child(
                        text(label)
                            .font(if on { ty::BODY_STRONG } else { ty::BODY })
                            .color(if on { t.c.ink } else { t.c.ink_2 })
                            .single_line(),
                    )
                    .children(fold),
            )
            .children((needs > 0 || !end.is_empty()).then(|| {
                row()
                    .gap(space::XS)
                    .center_y()
                    .children((needs > 0).then(|| look::need_count(needs, t)))
                    .children(end)
            }))
    };
    item.on_press(move |s: &mut State| s.screen = screen)
}

const CONTROL_ROW: f32 = 34.0;

/// What the assistant is busy with, at the foot of the sidebar. Nothing shows while it is ready
/// and idle.
fn engine_status(s: &State, collapsed: bool, t: &Look) -> Option<El> {
    let checking = s.running();
    let (tone, busy, i, words): (Tone, bool, &'static Icon, String) = match &s.phase {
        Phase::Failed(_) => (
            Tone::Bad,
            false,
            &icons::CIRCLE_ALERT,
            "Could not start".to_owned(),
        ),
        Phase::Starting => (Tone::Quiet, true, &icons::CLOCK, "Starting up".to_owned()),
        Phase::Ready if !s.signed_in() => (
            Tone::Caution,
            false,
            &icons::LOG_IN,
            "AI account needed".to_owned(),
        ),
        Phase::Ready if !s.questions.is_empty() => (
            Tone::Accent,
            false,
            &icons::MESSAGE_CIRCLE_QUESTION_MARK,
            "Question for you".to_owned(),
        ),
        Phase::Ready if checking == 1 => (
            Tone::Quiet,
            true,
            &icons::CLOCK,
            "Working on 1 job".to_owned(),
        ),
        Phase::Ready if checking > 1 => (
            Tone::Quiet,
            true,
            &icons::CLOCK,
            format!("Working on {checking} jobs"),
        ),
        Phase::Ready => return None,
    };
    let status = if collapsed {
        row()
            .key("engine-status")
            .role("status")
            .label(words.clone())
            .w_full()
            .h(36.0)
            .center()
            .radius(look::radius::CONTROL)
            .child(look::status_mark(tone, busy, i, t))
            .help(words)
            .help_side(Side::Right)
    } else {
        row()
            .key("engine-status")
            .role("status")
            .w_full()
            .h(36.0)
            .px(10.0)
            .center_y()
            .radius(look::radius::CONTROL)
            .child(look::status(tone, busy, i, &words, t))
    };
    let asking = s
        .questions
        .iter()
        .find_map(|q| s.job_for_session(&q.session))
        .map(|job| job.id.clone());
    if let (Phase::Ready, true, Some(id)) = (&s.phase, s.signed_in(), asking) {
        let open = status
            .role("button")
            .label("Question for you. Open the job it is about.")
            .focusable(true)
            .focus_ring(2.0, 0.0, t.c.accent)
            .hover_fill(t.c.rail_hover)
            .on_press(move |s: &mut State| {
                s.setup_open = false;
                s.open_job(&id);
            });
        return Some(open);
    }
    if matches!(s.phase, Phase::Ready) && s.signed_in() && !s.questions.is_empty() {
        return Some(
            status
                .role("button")
                .label("Question for you. Open the Assistant.")
                .focusable(true)
                .focus_ring(2.0, 0.0, t.c.accent)
                .hover_fill(t.c.rail_hover)
                .on_press(|s: &mut State| s.screen = Screen::Assistant),
        );
    }
    Some(if matches!(s.phase, Phase::Ready) && !s.signed_in() {
        status
            .role("button")
            .label("AI account needed. Open the setup steps.")
            .focusable(true)
            .focus_ring(2.0, 0.0, t.c.accent)
            .hover_fill(t.c.rail_hover)
            .on_press(|s: &mut State| s.setup_open = true)
    } else {
        status
    })
}

// ---- Questions ----------------------------------------------------------------------------------

/// A question from the assistant, one part at a time: the offered answers as rows, the person's own
/// words under them, and the way on. In the chat it takes the composer's place, with `stop` in its
/// toolbar and a way to skip it; in a job it sits in the detail.
pub(crate) fn question(q: &Question, stop: Option<El>, t: &Look) -> El {
    let chat = stop.is_some();
    let at = q.at.min(q.fields.len().saturating_sub(1));
    let Some(field) = q.fields.get(at) else {
        return col();
    };
    let last = at + 1 == q.fields.len();
    let ready = field.reply().is_some();
    // Their own words count instead of a picked answer, so only one of the two shows as chosen.
    let own = !field.own.text.trim().is_empty();
    let form = || q.form.clone();

    let skip = chat.then(|| {
        let form = form();
        look::icon_button(&icons::X, "Skip this question", look::IconKind::Plain, t)
            .key("skip-question")
            .on_press(move |s: &mut State| state::skip_question(s, &form))
    });
    let head = row()
        .w_full()
        .gap(space::S)
        .center_y()
        .child(look::glyph(
            &icons::MESSAGE_CIRCLE_QUESTION_MARK,
            look::ICON,
            t.c.accent,
        ))
        .child(look::line("A question for you", ty::META_STRONG, t.c.ink_2).grow(1.0))
        .children((q.fields.len() > 1).then(|| {
            look::line(
                format!("{} of {}", at + 1, q.fields.len()),
                ty::META,
                t.c.hint,
            )
        }))
        .children(skip);
    let options = (!field.options.is_empty()).then(|| {
        col()
            .w_full()
            .role("radiogroup")
            .label(field.title.clone())
            .gap(2.0)
            .children(field.options.iter().enumerate().map(|(n, option)| {
                let form = form();
                look::answer_row(n + 1, option, !own && field.picked == Some(n), t)
                    .key(format!("answer-{n}"))
                    .on_press(move |s: &mut State| state::pick_answer(s, &form, n))
            }))
    });
    let (edit, submit) = (form(), form());
    let words = look::answer_area(
        &field.own,
        &field.title,
        if field.options.is_empty() {
            "Type your answer"
        } else {
            "Or type your own answer"
        },
        move |s: &mut State| {
            let q = s
                .questions
                .iter_mut()
                .find(|q| q.form == edit)
                .expect("the question is on screen");
            &mut q.fields[at].own
        },
        Box::new(move |s: &mut State, _: &mut Tx| state::next_answer(s, &submit)),
        t,
    );
    let words = col().key("own-answer").w_full().child(words);
    let back = (at > 0).then(|| {
        let form = form();
        // White, as it sits on the tray.
        look::secondary("Back", On::Canvas)
            .small()
            .build(t)
            .key("answer-back")
            .on_press(move |s: &mut State| {
                if let Some(q) = s.questions.iter_mut().find(|q| q.form == form) {
                    q.at = q.at.saturating_sub(1);
                }
            })
    });
    let go = look::primary(if last { "Send answer" } else { "Next" })
        .small()
        .disabled(!ready)
        .build(t)
        .key("send-answer");
    let go = if ready {
        let form = form();
        go.on_press(move |s: &mut State| state::next_answer(s, &form))
    } else {
        go
    };
    let foot = row()
        .w_full()
        .gap(space::S)
        .center_y()
        .children(back)
        .child(
            look::line(
                "Kept in your answers, so you are asked once",
                ty::META,
                t.c.hint,
            )
            .grow(1.0)
            .pl(space::S),
        )
        .children(stop)
        .child(go);
    let inner = |e: El| e.px(space::S);
    let body = col()
        .key(format!("question-{}", q.form))
        .role("region")
        .label("The assistant has a question for you")
        .w_full()
        .gap(space::S)
        .child(inner(head))
        .child(inner(
            look::words(field.title.clone(), ty::SECTION, t.c.ink)
                .role("heading")
                .level(2),
        ))
        .children(options)
        .child(look::composer_tray(t).child(words).child(foot));
    look::composer_frame(t).child(body.pt(space::XS))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Mods, Runtime};

    fn drag(rt: &mut Runtime<State>, from: (f32, f32), to: (f32, f32)) {
        rt.pointer_move(from.0, from.1);
        rt.pointer_down(from.0, from.1);
        rt.frame(0.016);
        for k in 1..=6 {
            let f = k as f32 / 6.0;
            rt.pointer_move(from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f);
            rt.frame(0.016);
        }
        rt.pointer_up(to.0, to.1);
        rt.frame(0.016);
    }

    fn copy(rt: &mut Runtime<State>, clipboard: &rune::clipboard::MemoryClipboard) -> String {
        rt.key(KeyEvent {
            key: Key::Command('c'),
            mods: Mods {
                cmd: true,
                ..Mods::default()
            },
        });
        rt.frame(0.016);
        clipboard.text().map(|t| t.to_string()).unwrap_or_default()
    }

    /// Clicking a document in the chat opens its quick preview.
    #[test]
    fn clicking_a_file_card_opens_its_preview() {
        let root = std::env::temp_dir().join(format!("jsa-ui-{}", uuid::Uuid::new_v4().simple()));
        let paths = crate::paths::Paths::under(root.join("data"), root.clone());
        paths.ensure().unwrap();
        let dir = paths.data.join(crate::files::DIR);
        std::fs::create_dir_all(&dir).unwrap();
        let name = "Cover letter for Moniepoint.html";
        std::fs::write(dir.join(name), "<p>Dear team</p>").unwrap();
        let mut s = State::open(paths, None);
        let scene = scenes::SCENES
            .iter()
            .find(|(n, _)| *n == "assistant-file-cards");
        scene.unwrap().1(&mut s);
        let mut rt = Runtime::new(s, view, (1000.0, 700.0), Env::new(false, 2.0));
        rt.frame(1.0);
        let find = |rt: &Runtime<State>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .map(|e| e.rect)
        };
        let card = find(&rt, &format!("msg-1-file-{name}")).expect("card");
        let (x, y) = (card[0] + 40.0, card[1] + card[3] / 2.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        rt.frame(0.016);
        assert_eq!(
            rt.state.doc_preview.as_ref().map(|p| p.name.as_str()),
            Some(name)
        );
        assert!(
            find(&rt, "doc-preview-save").is_some(),
            "the preview's Save to Downloads"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    /// A window on a scene, over a folder of its own.
    fn open(scene: &str) -> (Runtime<State>, std::path::PathBuf) {
        open_at(scene, (1040.0, 690.0))
    }

    fn open_at(scene: &str, size: (f32, f32)) -> (Runtime<State>, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("jsa-ui-{}", uuid::Uuid::new_v4().simple()));
        let paths = crate::paths::Paths::under(root.join("data"), root.clone());
        paths.ensure().unwrap();
        let mut s = State::open(paths, None);
        let found = scenes::SCENES.iter().find(|(name, _)| *name == scene);
        found.unwrap_or_else(|| panic!("{scene}")).1(&mut s);
        let mut rt = Runtime::new(s, view, size, Env::new(false, 2.0));
        rt.on_key = Some(window_key);
        rt.frame(1.0);
        (rt, root)
    }

    fn rect(rt: &Runtime<State>, key: &str) -> Option<[f32; 4]> {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .map(|e| e.rect)
    }

    fn click(rt: &mut Runtime<State>, key: &str) {
        let r = rect(rt, key).unwrap_or_else(|| panic!("{key} is not on screen"));
        let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..3 {
            rt.frame(0.016);
        }
    }

    /// Lets what was taken away fade out.
    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..60 {
            rt.frame(0.016);
        }
    }

    #[test]
    fn application_destination_can_be_declined() {
        let (mut rt, root) = open_at("confirm-fill", (820.0, 540.0));
        assert!(rect(&rt, "confirm-fill").is_some());
        assert!(rect(&rt, "inspect-form").is_some());
        crate::apply::confirm_fill(&mut rt.state, "g1", "https://other.example/jobs/123");
        assert!(rt.state.error.is_none());
        assert_eq!(rt.state.running(), 0);
        click(&mut rt, "cancel-fill");
        assert!(rt.state.per_job["g1"].pending_form.is_none());
        assert_eq!(rt.state.running(), 0);
        let _ = std::fs::remove_dir_all(root);
    }

    /// With automatic submission on, the button that starts a fill says it sends too, and a fill
    /// waiting for its turn can be cancelled.
    #[test]
    fn automatic_submission_is_said_before_it_is_approved() {
        let (mut rt, root) = open_at("confirm-fill", (820.0, 540.0));
        let job = rt.state.selected_job().unwrap().0.clone();
        assert_eq!(apply::confirm_label(&rt.state, &job), "Allow and fill form");
        rt.state.auto_submit = true;
        assert_eq!(
            apply::confirm_label(&rt.state, &job),
            "Allow, fill and submit"
        );
        rt.update(|s, _| {
            s.per_job_mut("g1").pending_form = None;
            s.apply_queue.push_back(crate::apply::Queued {
                job_id: "g1".into(),
                url: None,
                approval: None,
            });
        });
        for _ in 0..60 {
            rt.frame(0.016);
        }
        assert!(rect(&rt, "apply-queued").is_some());
        assert!(rect(&rt, "fill-form").is_none());
        click(&mut rt, "cancel-queued");
        assert!(!rt.state.apply_queued("g1"));
        let _ = std::fs::remove_dir_all(root);
    }

    /// A job not checked yet: checking it is the next step at the foot, and where it stands is
    /// set from the More menu.
    #[test]
    fn unchecked_job_is_checked_from_the_foot_and_marked_from_the_menu() {
        let (mut rt, root) = open_at("jobs-find-notes", (1200.0, 780.0));
        let job = rt.state.selected_job().unwrap().0.clone();
        rt.state.paths.save_job(&job).unwrap();
        assert!(rect(&rt, "check-job").is_some());
        assert!(rect(&rt, "status-menu").is_none());
        click(&mut rt, "job-more");
        click(&mut rt, "status-applied");
        assert!(!rt.state.job_menu);
        assert_eq!(
            rt.state.paths.load_job(&job.id).unwrap().status,
            crate::store::Status::Applied
        );
        let _ = std::fs::remove_dir_all(root);
    }

    /// In a narrow window the rail shows only its icons while a job is open, and the person's
    /// own choice is left as it was.
    #[test]
    fn rail_folds_beside_an_open_job_in_a_narrow_window() {
        let width = |rt: &Runtime<State>| rect(rt, "sidebar").unwrap()[2];
        let (mut rt, root) = open_at("scored-good", (860.0, 640.0));
        assert_eq!(width(&rt), SIDEBAR_W_COLLAPSED);
        assert!(rect(&rt, "sidebar-toggle").is_none());
        click(&mut rt, "close-job");
        assert_eq!(width(&rt), SIDEBAR_W);
        assert!(!rt.state.sidebar_collapsed);
        let _ = std::fs::remove_dir_all(root);
        let (rt, root) = open_at("scored-good", (1200.0, 780.0));
        assert_eq!(width(&rt), SIDEBAR_W);
        let _ = std::fs::remove_dir_all(root);
    }

    /// Each line after a search offers its next step: "Paste a job link" goes to the box.
    #[test]
    fn find_notes_offer_their_next_step() {
        let (mut rt, root) = open_at("jobs-find-notes", (1200.0, 780.0));
        assert!(rect(&rt, "find-step-1").is_some(), "Open Reed");
        assert!(rect(&rt, "find-step-2").is_none(), "nothing to do");
        click(&mut rt, "find-step-0");
        // What is typed next goes in the box.
        rt.ime(rune::Ime::Commit("https://acme.example/jobs/7".into()));
        rt.frame(0.016);
        assert_eq!(rt.state.url.text, "https://acme.example/jobs/7");
        let _ = std::fs::remove_dir_all(root);
    }

    /// Only a web address is opened as the posting.
    #[test]
    fn posting_opens_only_a_web_address() {
        let (mut rt, root) = open_at("scored-good", (1200.0, 780.0));
        rt.update(|s, _| {
            let job = s.jobs.iter_mut().find(|(j, _)| j.id == "g1");
            job.unwrap().0.url = "file:///etc/hosts".into();
        });
        rt.frame(0.016);
        click(&mut rt, "open-posting");
        assert_eq!(
            rt.state.error.as_deref(),
            Some("Couldn't open the posting: its link is not a web address")
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn manual_application_records_only_the_persons_status() {
        let (mut rt, root) = open_at("apply-myself", (820.0, 540.0));
        let job = rt.state.selected_job().unwrap().0.clone();
        rt.state.paths.save_job(&job).unwrap();
        assert!(rect(&rt, "manual-documents").is_some());
        assert!(rect(&rt, "approve-submit").is_none());
        click(&mut rt, "mark-applied");
        assert_eq!(
            rt.state.paths.load_job(&job.id).unwrap().status,
            crate::store::Status::Applied
        );
        assert!(crate::apply::already_sent(&rt.state.paths, &job.id));
        state::set_status(&mut rt.state, &job.id, crate::store::Status::Interview);
        assert!(crate::apply::already_sent(&rt.state.paths, &job.id));
        crate::apply::start_fill(&mut rt.state, &job.id);
        assert_eq!(
            rt.state.error.as_deref(),
            Some("This application was already sent.")
        );
        assert!(
            !rt.state
                .paths
                .job_dir(&job.id)
                .join("application.json")
                .exists()
        );
        let _ = std::fs::remove_dir_all(root);
    }

    /// The Profile's lists: × takes a thing out, "Add" and Return put one in, and Save keeps it.
    #[test]
    fn tags_are_added_removed_and_saved() {
        let (mut rt, root) = open("profile-unsaved");
        click(&mut rt, "tag-Where-1");
        assert_eq!(rt.state.locations.text, "Remote, London");
        click(&mut rt, "add-Where");
        rt.ime(rune::Ime::Commit("Abuja".into()));
        rt.frame(0.016);
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        rt.frame(0.016);
        assert_eq!(rt.state.locations.text, "Remote, London, Abuja");
        assert_eq!(rt.state.tag_adding, Some("Where"), "ready for another");
        click(&mut rt, "save-profile");
        assert_eq!(
            rt.state.paths.load_profile().locations,
            ["Remote", "London", "Abuja"]
        );
        assert!(!rt.state.profile_changed());
        // Let the button finish fading out.
        for _ in 0..60 {
            rt.frame(0.016);
        }
        assert!(rect(&rt, "save-profile").is_none(), "nothing left to save");
        let _ = std::fs::remove_dir_all(root);
    }

    /// The assistant's question takes the composer's place, so it is in sight however long the chat.
    #[test]
    fn a_question_in_the_chat_is_in_sight() {
        let (mut rt, root) = open("assistant-question");
        rt.state.chat_input = rune::TextEdit::new("a draft");
        let q = rect(&rt, "question-form1").unwrap();
        assert!(q[1] + q[3] <= 690.0, "{q:?}");
        assert!(rect(&rt, "chat-send").is_none(), "nothing else to type in");

        // A number key picks, the first part leads to the next, and there is a way back.
        let key = |rt: &mut Runtime<State>, key: Key| {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            rt.frame(0.016);
        };
        key(&mut rt, Key::Text("2".into()));
        assert_eq!(rt.state.questions[0].at, 1);
        click(&mut rt, "answer-back");
        assert_eq!(
            rt.state.questions[0].fields[0].reply(),
            Some("Anywhere in Nigeria")
        );
        click(&mut rt, "answer-0");
        // Their own words count instead of a picked answer; a number is then just text.
        click(&mut rt, "own-answer");
        key(&mut rt, Key::Text("3 days a week".into()));
        assert_eq!(
            rt.state.questions[0].fields[1].reply(),
            Some("3 days a week")
        );
        click(&mut rt, "send-answer");
        assert!(rt.state.questions.is_empty());
        let kept = rt.state.paths.load_answers();
        assert_eq!(
            kept.iter().map(|a| a.answer.as_str()).collect::<Vec<_>>(),
            ["Only near Lagos", "3 days a week"]
        );
        rt.frame(0.5);
        assert_eq!(rt.state.chat_input.text, "a draft", "the draft is back");
        assert!(rect(&rt, "chat-send").is_some());
        let _ = std::fs::remove_dir_all(root);
    }

    /// Files dropped on the chat go with the next message; one it can't read says so.
    #[test]
    fn dropped_files_go_with_the_message() {
        let (mut rt, root) = open("assistant-chat-draft");
        let (note, app) = (root.join("Transcript.txt"), root.join("setup.exe"));
        std::fs::write(&note, "Maths: A").unwrap();
        std::fs::write(&app, "x").unwrap();
        let at = Some((600.0, 300.0));
        rt.drag_files(vec![note.clone(), app.clone()], at);
        rt.frame(0.016);
        assert_eq!(rt.state.drop_over, Some("assistant"));
        rt.drop_files(vec![note, app], at);
        rt.frame(0.016);
        assert_eq!(rt.state.chat_files, ["Transcript.txt"]);
        assert!(rt.state.files_note.as_ref().unwrap().contains("setup.exe"));
        assert_eq!(rt.state.drop_over, None);
        click(&mut rt, "chat-file-Transcript.txt");
        assert!(rt.state.chat_files.is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    /// What the assistant kept can be taken out from the chat.
    #[test]
    fn a_remembered_fact_can_be_taken_out() {
        let (mut rt, root) = open("assistant-remembered");
        let before = rt.state.paths.load_answers().len();
        let id = rt.state.chat_messages[1].remembered[0].id.clone();
        click(&mut rt, &format!("msg-1-forget-{id}"));
        assert_eq!(rt.state.paths.load_answers().len(), before - 1);
        let _ = std::fs::remove_dir_all(root);
    }

    /// A click on a tag's words leaves it alone, and a long list folds until asked.
    #[test]
    fn long_lists_fold_and_only_the_cross_removes() {
        let (mut rt, root) = open("profile-many");
        let all = crate::store::split_list(&rt.state.companies.text).len();
        assert!(rect(&rt, "tag-Employers to follow-9").is_some());
        assert!(rect(&rt, "tag-Employers to follow-10").is_none());
        let x = rect(&rt, "tag-Where-1").unwrap();
        rt.pointer_move(x[0] - 12.0, x[1] + 10.0);
        rt.pointer_down(x[0] - 12.0, x[1] + 10.0);
        rt.pointer_up(x[0] - 12.0, x[1] + 10.0);
        rt.frame(0.016);
        assert!(!rt.state.profile_changed(), "the words are not a button");
        rt.state.lists_open.push("Employers to follow");
        rt.update(|_, _| {});
        rt.frame(0.016);
        assert!(rect(&rt, &format!("tag-Employers to follow-{}", all - 1)).is_some());
        let _ = std::fs::remove_dir_all(root);
    }

    /// The assistant's suggestion: untick one, add the rest, and the profile has them.
    #[test]
    fn a_suggestion_is_picked_from_in_the_chat() {
        let (mut rt, root) = open("assistant-suggests");
        click(&mut rt, "msg-1-pick-1");
        click(&mut rt, "msg-1-accept");
        let p = rt.state.paths.load_profile();
        assert_eq!(p.other_titles, ["Reporting Analyst"]);
        assert_eq!(p.companies.len(), 4, "{:?}", p.companies);
        click(&mut rt, "msg-1-undo");
        assert!(rt.state.paths.load_profile().companies.is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    /// The open job's "More" menu holds what the row of icons did, and a thing the job asks for
    /// opens to show what the CV says.
    #[test]
    fn the_open_job_has_a_menu_and_asks_that_open() {
        let (mut rt, root) = open("scored-good");
        click(&mut rt, "req-1");
        assert_eq!(rt.state.open_asks, [1]);
        click(&mut rt, "req-1");
        assert!(rt.state.open_asks.is_empty());
        click(&mut rt, "job-more");
        assert!(rect(&rt, "recheck").is_some());
        click(&mut rt, "delete");
        assert!(!rt.state.job_menu);
        assert_eq!(rt.state.confirm_delete.as_deref(), Some("g1"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn number_keys_answer_a_question_about_a_job() {
        let (mut rt, root) = open("question");
        for key in [Key::Text("2".into()), Key::Enter] {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            rt.frame(0.016);
        }
        assert!(rt.state.questions.is_empty());
        let kept = rt.state.paths.load_answers();
        assert_eq!(kept[0].answer, "Yes, in a project of my own");
        let _ = std::fs::remove_dir_all(root);
    }

    /// In the smallest window the Profile's Save still fits beside the tabs.
    #[test]
    fn save_fits_in_the_smallest_window() {
        let (rt, root) = open_at("profile-unsaved", (820.0, 540.0));
        let save = rect(&rt, "save-profile").unwrap();
        assert!(save[0] + save[2] <= 820.0 - 16.0, "{save:?}");
        let _ = std::fs::remove_dir_all(root);
    }

    /// The button that sends a form is in reach at the foot, and only opens Chrome unless the
    /// person picked "Submit it for me".
    #[test]
    fn sending_is_in_reach_and_theirs_by_default() {
        let (mut rt, root) = open("apply-review");
        let foot = rect(&rt, "hand-over").expect("in the footer");
        assert!(foot[1] + foot[3] <= 690.0, "{foot:?}");
        assert!(rect(&rt, "approve-submit").is_none());
        rt.state.submit_for_me = true;
        rt.update(|_, _| {});
        for _ in 0..60 {
            rt.frame(0.016);
        }
        assert!(rect(&rt, "approve-submit").is_some());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn escape_closes_the_open_job() {
        let (mut rt, root) = open("scored-good");
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(0.016);
        assert_eq!(rt.state.selected, None);
        let _ = std::fs::remove_dir_all(root);
    }

    /// The list to apply to shows each job and where it goes, says when forms will be sent
    /// automatically, and starts nothing by itself.
    #[test]
    fn applying_from_the_chat_is_a_press_on_the_list() {
        let (mut rt, root) = open_at("assistant-apply", (1000.0, 900.0));
        assert!(rect(&rt, "apply-job-g1").is_some() && rect(&rt, "apply-job-m1").is_some());
        assert_eq!(rt.state.running(), 0);
        click(&mut rt, "apply-not-now");
        for _ in 0..60 {
            rt.frame(0.016);
        }
        assert!(rt.state.chat_apply.is_none() && rect(&rt, "chat-apply").is_none());
        let _ = std::fs::remove_dir_all(root);

        let (mut rt, root) = open_at("assistant-apply-started", (1000.0, 900.0));
        assert!(rect(&rt, "apply-listed").is_none(), "pressed once");
        // The job's own confirmation is where it goes on.
        click(&mut rt, "chat-job-g1");
        assert_eq!(rt.state.selected.as_deref(), Some("g1"));
        assert!(rect(&rt, "confirm-fill").is_some());
        let _ = std::fs::remove_dir_all(root);
    }

    /// Only a code shows as one, not what else the engine says about its sign-in page. Claude
    /// comes first when this computer is signed in to it.
    #[test]
    fn setup_shows_codes_and_a_ready_claude() {
        let (mut rt, root) = open("first-run-chatgpt");
        assert!(rect(&rt, "device-code").is_none());
        rt.update(|s, _| {
            s.sign_in = state::SignIn::Waiting {
                provider: "openai",
                code: Some("Enter code: ABCD-1234".into()),
            }
        });
        rt.frame(0.016);
        assert!(rect(&rt, "device-code").is_some());
        let _ = std::fs::remove_dir_all(root);

        let claude_first = |scene: &str| {
            let (rt, root) = open(scene);
            let top = |key: &str| rect(&rt, key).unwrap()[1];
            let first = top("connect-claude-agent") < top("connect-openai");
            let _ = std::fs::remove_dir_all(root);
            first
        };
        assert!(!claude_first("first-run"));
        assert!(claude_first("first-run-claude-ready"));
    }

    /// "New chat" keeps the old one in the sidebar, and deleting one asks first.
    #[test]
    fn chats_are_switched_and_deleted_from_the_sidebar() {
        let (mut rt, root) = open_at("assistant-chat-draft", (820.0, 540.0));
        let (first, said) = (rt.state.chat_id.clone(), rt.state.chat_messages.clone());
        let draft = rt.state.chat_input.text.clone();
        // The bar over the conversation has the chat's full name.
        let bar = |rt: &Runtime<State>| {
            let mut all = rt.elements().into_iter();
            let title = all.find(|e| e.key.as_deref() == Some("chat-title"));
            title.and_then(|e| e.text).unwrap()
        };
        assert_eq!(bar(&rt), chat::title(None, &said));
        click(&mut rt, "new-chat");
        assert!(rt.state.chat_messages.is_empty() && rt.state.chat_input.text.is_empty());
        settle(&mut rt);
        assert_eq!(bar(&rt), "Assistant");
        // From another screen, a chat's row opens the Assistant on it.
        click(&mut rt, "nav-Jobs");
        click(&mut rt, &format!("chat-{first}"));
        assert!(rt.state.screen == Screen::Assistant);
        assert_eq!(rt.state.chat_messages, said);
        assert_eq!(rt.state.chat_input.text, draft);

        // While the assistant answers, the chat stays open.
        rt.update(|s, _| s.chat_busy = true);
        rt.frame(0.016);
        click(&mut rt, "new-chat");
        assert!(rt.state.chat_id == first);
        settle(&mut rt);
        assert!(rect(&rt, &format!("delete-{first}")).is_none());
        rt.update(|s, _| s.chat_busy = false);
        rt.frame(0.016);

        click(&mut rt, &format!("delete-{first}"));
        assert_eq!(rt.state.chat_messages, said, "not before they say so");
        click(&mut rt, "confirm-delete-chat-go");
        assert!(rt.state.chat_messages.is_empty() && rt.state.chats.is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    /// The latest ten chats show under the Assistant until all are asked for, and they fold away.
    /// However many there are, the screens' names stay in the smallest window.
    #[test]
    fn the_sidebar_lists_the_latest_chats() {
        let (mut rt, root) = open_at("assistant-chats-many", (820.0, 540.0));
        let rows = |rt: &Runtime<State>| {
            let s = &rt.state;
            let shown = |id: &str| rect(rt, &format!("chat-{id}")).is_some();
            s.chats.iter().filter(|c| shown(&c.id)).count()
        };
        let profile_shows = |rt: &Runtime<State>| {
            let (item, foot) = (rect(rt, "nav-Profile"), rect(rt, "update-action"));
            let (item, foot) = (item.unwrap(), foot.unwrap());
            item[1] + item[3] <= foot[1] && foot[1] + foot[3] <= 540.0
        };
        assert_eq!(rows(&rt), CHATS_SHOWN);
        assert!(profile_shows(&rt));
        // The pinned one is on top, though another is later.
        let top = |rt: &Runtime<State>, id: &str| rect(rt, id).unwrap()[1];
        let open = format!("chat-{}", rt.state.chat_id);
        assert!(top(&rt, "chat-practice") < top(&rt, &open));
        click(&mut rt, "all-chats");
        assert_eq!(rows(&rt), rt.state.chats.len());
        assert!(profile_shows(&rt));
        click(&mut rt, "all-chats");
        assert_eq!(rows(&rt), CHATS_SHOWN, "at once, not fading over the rest");
        click(&mut rt, "fold-chats");
        assert_eq!(rows(&rt), 0);
        assert!(rect(&rt, "new-chat").is_some());
        let _ = std::fs::remove_dir_all(root);
    }

    /// The conversation scrolls in its own space under the header, never behind the window's top.
    #[test]
    fn the_chat_starts_under_its_header() {
        let (rt, root) = open("assistant-chat");
        let header = rect(&rt, "assistant-header").unwrap();
        let scroll = rect(&rt, "assistant-scroll").unwrap();
        assert_eq!(header[1], 0.0);
        assert!(scroll[1] >= header[1] + header[3], "{scroll:?} {header:?}");
        let _ = std::fs::remove_dir_all(root);
    }

    /// Dragging across a question and its answer highlights both, and the copy shortcut takes them.
    #[test]
    fn chat_text_can_be_selected_and_copied() {
        let root = std::env::temp_dir().join(format!("jsa-ui-{}", uuid::Uuid::new_v4().simple()));
        let paths = crate::paths::Paths::under(root.join("data"), root.clone());
        paths.ensure().unwrap();
        let mut s = State::open(paths, None);
        let scene = scenes::SCENES
            .iter()
            .find(|(name, _)| *name == "assistant-files");
        scene.unwrap().1(&mut s);
        let mut rt = Runtime::new(s, view, (1000.0, 700.0), Env::new(false, 2.0));
        let clipboard = rune::clipboard::memory();
        rt.use_clipboard(&clipboard);
        rt.frame(1.0);
        let rect = |rt: &Runtime<State>, key: &str| {
            let found = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key));
            found.unwrap_or_else(|| panic!("{key}")).rect
        };
        let (ask, answer) = (rect(&rt, "msg-0"), rect(&rt, "msg-1"));
        // From before the question's first letter to the end of the answer's first line.
        drag(
            &mut rt,
            (ask[0] + 14.0, ask[1] + 18.0),
            (answer[0] + answer[2] - 2.0, answer[1] + 10.0),
        );
        let copied = copy(&mut rt, &clipboard);
        assert!(
            copied.starts_with("Find the best 3 data analyst jobs")
                && copied.contains("\nI put your saved jobs in a table"),
            "{copied:?}"
        );

        // What is being written can be highlighted too.
        let composer = rect(&rt, "composer");
        let draft = (composer[0] + 20.0, composer[1] + 59.0);
        drag(&mut rt, draft, (draft.0 + 300.0, draft.1));
        assert_eq!(copy(&mut rt, &clipboard), "Use this one too");
        let _ = std::fs::remove_dir_all(root);
    }
}

//! What the person sees. Views are plain functions of the state.
//!
//! The window is warm paper: a sidebar (the three screens and what the assistant is doing) sits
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

use rune::{Cx, El, HelpLook, Icon, Side, Tx, col, el, row, text};

use crate::browse::BrowseStatus;
use crate::paths::APP_NAME;
use crate::state::{self, Phase, Question, Screen, State};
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
    let window = if s.setup_open {
        setup::page(s, &t)
    } else {
        shell(s, &t)
    };
    let overlays = if !s.setup_open && s.screen == Screen::Assistant {
        assistant::overlays(s, &t)
    } else {
        Vec::new()
    };
    rune_kit::root(window, overlays)
}

fn shell(s: &State, t: &Look) -> El {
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
        .child(sidebar(s, t))
        .child(panel)
}

/// What sits above every screen's content: a start failure, an error, and questions.
fn notices(s: &State, t: &Look) -> Vec<El> {
    let mut out = Vec::new();
    if let Phase::Failed(e) = &s.phase {
        out.push(look::sheet(t).key("start-failed").child(look::notice(
            &icons::CIRCLE_ALERT,
            Tone::Bad,
            "The assistant could not start",
            Some(format!("Close the app and open it again. If this keeps happening, send this message to whoever set the app up for you: {e}")),
            None,
            t,
        )));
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
        out.push(look::sheet(t).key("extension-needed").child(setup::extension_help(
            s,
            "Indeed and other job sites are searched in your own Chrome, where you are signed in, so the app needs its extension there. It only reads; nothing is sent.",
            t,
        )));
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
            None => out.push(
                look::sheet(t)
                    .key(format!("question-{}", q.form))
                    .gap(space::M)
                    .child(question(s, q, true, t)),
            ),
        }
    }
    out
}

/// "Open Setup", for a problem whose fix is there, such as connecting an AI account.
pub(crate) fn setup_button(problem: &str, t: &Look) -> Option<El> {
    crate::opencode::opens_setup(problem).then(|| {
        look::primary("Open Setup")
            .icon_end(&icons::ARROW_RIGHT)
            .small()
            .build(t)
            .key("open-setup")
            .on_press(|s: &mut State| {
                s.error = None;
                s.setup_open = true;
            })
    })
}

/// A question waiting in a job the person is not looking at: one line and a way there.
fn question_banner(job_id: &str, job: &str, t: &Look) -> El {
    let id = job_id.to_owned();
    let go = look::primary("Answer")
        .icon_end(&icons::ARROW_RIGHT)
        .small()
        .build(t)
        .on_press(move |s: &mut State| {
            s.setup_open = false;
            s.open_job(&id);
        });
    look::sheet(t)
        .key(format!("question-banner-{job_id}"))
        .py(space::M)
        .px(space::L)
        .child(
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
                        .child(look::line(format!("About {job}"), ty::META, t.c.ink_2)),
                )
                .child(go),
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
        .map(|q| question(s, q, false, t))
        .collect()
}

// ---- Sidebar ------------------------------------------------------------------------------------

const SIDEBAR_W: f32 = 252.0;
/// On a Mac the window's own buttons sit at the rail's top left, at this spot on every macOS
/// version (AppKit's own spot moves between versions), in a band above the app's name.
pub const TRAFFIC_LIGHTS: (f32, f32) = (14.0, 16.0);
const MAC: bool = cfg!(target_os = "macos");
/// Collapsed, the rail is as wide as the Mac's three buttons with their margin either side.
const SIDEBAR_W_COLLAPSED: f32 = if MAC { 88.0 } else { 64.0 };
const RAIL_TOP: f32 = if MAC { 46.0 } else { space::L };

fn sidebar(s: &State, t: &Look) -> El {
    let collapsed = s.sidebar_collapsed;
    let jobs = s.jobs.len();
    let nav = col()
        .key("nav")
        .role("list")
        .gap(2.0)
        .child(nav_item(
            s,
            Screen::Jobs,
            "Jobs",
            &icons::BRIEFCASE,
            (jobs > 0).then(|| jobs.to_string()),
            collapsed,
            t,
        ))
        .child(nav_item(
            s,
            Screen::Assistant,
            "Assistant",
            &icons::MESSAGE_SQUARE,
            None,
            collapsed,
            t,
        ))
        .child(nav_item(
            s,
            Screen::Applications,
            "Applications",
            &icons::LIST_CHECKS,
            None,
            collapsed,
            t,
        ))
        .child(nav_item(
            s,
            Screen::Profile,
            "Profile",
            &icons::USER_ROUND,
            None,
            collapsed,
            t,
        ));

    let toggle = look::rail_icon_button(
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
    .on_press(|s: &mut State| s.sidebar_collapsed = !s.sidebar_collapsed);

    let header = if collapsed {
        col()
            .w_full()
            .items_center()
            .gap(space::M)
            .child(look::app_mark(28.0).help(APP_NAME).help_side(Side::Right))
            .child(toggle)
    } else {
        row()
            .w_full()
            .pl(TRAFFIC_LIGHTS.0 - space::M)
            .gap(space::S)
            .center_y()
            .child(look::app_mark(28.0))
            .child(look::line(APP_NAME, ty::LABEL_STRONG, t.c.ink).grow(1.0))
            .child(toggle)
    };

    look::rail(t)
        .key("sidebar")
        .role("navigation")
        .w(if collapsed {
            SIDEBAR_W_COLLAPSED
        } else {
            SIDEBAR_W
        })
        .px(if collapsed { space::S } else { space::M })
        .pt(RAIL_TOP)
        .pb(space::M)
        .gap(if collapsed { space::L } else { space::XL })
        .child(header)
        .child(nav)
        .child(el().grow(1.0))
        .child(engine_status(s, collapsed, t))
}

fn nav_item(
    s: &State,
    screen: Screen,
    label: &'static str,
    i: &'static Icon,
    count: Option<String>,
    collapsed: bool,
    t: &Look,
) -> El {
    let on = s.screen == screen;
    let tip = match &count {
        Some(c) => format!("{label} ({c})"),
        None => label.to_owned(),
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
        item.pl(14.0)
            .pr(space::M)
            .gap(space::M)
            .center_y()
            .child(look::glyph(
                i,
                look::ICON,
                if on { t.c.ink } else { t.c.ink_2 },
            ))
            .child(
                look::line(
                    label,
                    if on { ty::BODY_STRONG } else { ty::BODY },
                    if on { t.c.ink } else { t.c.ink_2 },
                )
                .grow(1.0),
            )
            .children(count.map(|c| text(c).font(ty::META).color(t.c.hint)))
    };
    item.on_press(move |s: &mut State| s.screen = screen)
}

const CONTROL_ROW: f32 = 40.0;

/// What the assistant is doing, at the foot of the sidebar: calm unless something needs the person.
fn engine_status(s: &State, collapsed: bool, t: &Look) -> El {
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
        Phase::Ready => (Tone::Good, false, &icons::CIRCLE_CHECK, "Ready".to_owned()),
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
            .px(14.0)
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
        return status
            .role("button")
            .label("Question for you. Open the job it is about.")
            .focusable(true)
            .focus_ring(2.0, 0.0, t.c.accent)
            .hover_fill(t.c.rail_hover)
            .on_press(move |s: &mut State| {
                s.setup_open = false;
                s.open_job(&id);
            });
    }
    if matches!(s.phase, Phase::Ready) && !s.signed_in() {
        status
            .role("button")
            .label("AI account needed. Open the setup steps.")
            .focusable(true)
            .focus_ring(2.0, 0.0, t.c.accent)
            .hover_fill(t.c.rail_hover)
            .on_press(|s: &mut State| s.setup_open = true)
    } else {
        status
    }
}

// ---- Questions ----------------------------------------------------------------------------------

/// A question from the assistant, marked in cobalt because it needs the person. It sits in its
/// job's detail; `name_job` adds the job to the eyebrow when it is shown anywhere else.
fn question(s: &State, q: &Question, name_job: bool, t: &Look) -> El {
    let about = s.job_for_session(&q.session).map(|job| {
        if job.title.is_empty() {
            job.url.clone()
        } else {
            job.title.clone()
        }
    });
    let ready = q.fields.iter().all(|f| !f.answer.text.trim().is_empty());
    let single = q.fields.len() == 1;
    let fields = q.fields.iter().enumerate().map(|(i, field)| {
        let (form_edit, form_submit) = (q.form.clone(), q.form.clone());
        let choices = field.options.iter().enumerate().map(|(j, option)| {
            let (form, option_text) = (q.form.clone(), option.clone());
            look::choice(option, field.answer.text == *option, t)
                .key(format!("choice-{i}-{j}"))
                .on_press(move |s: &mut State| {
                    if let Some(field) = s
                        .questions
                        .iter_mut()
                        .find(|q| q.form == form)
                        .and_then(|q| q.fields.get_mut(i))
                    {
                        field.answer = rune::TextEdit::new(&option_text);
                    }
                })
        });
        let send_here = single.then(|| send_button(&q.form, ready, t));
        let mut input = look::input(
            &field.answer,
            field.title.clone(),
            if field.options.is_empty() {
                "Type your answer"
            } else {
                "Or type your own answer"
            },
            On::Sheet,
        );
        if let Some(b) = send_here {
            input = input.trailing(b);
        }
        let input = input.build(
            move |s: &mut State| {
                let q = s
                    .questions
                    .iter_mut()
                    .find(|q| q.form == form_edit)
                    .expect("question is on screen");
                &mut q.fields[i].answer
            },
            Some(Box::new(move |s: &mut State, _: &mut Tx| {
                state::answer_question(s, &form_submit)
            })),
            t,
        );
        col()
            .key(format!("q-{}-{i}", q.form))
            .w_full()
            .gap(space::M)
            .child(
                look::words(field.title.clone(), ty::SECTION, t.c.ink)
                    .role("heading")
                    .level(2),
            )
            .children((!field.options.is_empty()).then(|| {
                row()
                    .w_full()
                    .gap(space::S)
                    .flex_wrap()
                    .children(choices)
                    .mt(space::XS)
            }))
            .child(input)
    });
    let eyebrow = match &about {
        Some(job) if name_job => format!("A question for you · {job}"),
        _ => "A question for you".to_owned(),
    };
    col()
        .w_full()
        .key(format!("question-{}", q.form))
        .role("region")
        .label("The assistant has a question for you")
        .gap(space::M)
        .child(
            row()
                .w_full()
                .gap(space::M)
                .center_y()
                .child(look::tile(look::glyph(&icons::MESSAGE_CIRCLE_QUESTION_MARK, look::ICON, t.c.accent), 32.0, t.c.accent_tint))
                .child(look::line(eyebrow, ty::META_STRONG, t.c.ink_2).grow(1.0)),
        )
        .children(fields)
        .children((!single).then(|| row().w_full().child(send_button(&q.form, ready, t))))
        .child(look::hint(
            if ready { "Your answer is kept, so you are only asked once." } else { "Pick an answer or type one to send it. Your answer is kept, so you are only asked once." },
            t,
        ))
}

fn send_button(form: &str, ready: bool, t: &Look) -> El {
    let form = form.to_owned();
    let b = look::primary("Send my answer")
        .icon(&icons::SEND)
        .small()
        .disabled(!ready)
        .build(t)
        .key("send-answer");
    if ready {
        b.on_press(move |s: &mut State| state::answer_question(s, &form))
    } else {
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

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

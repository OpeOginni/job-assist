//! First run: three steps that tick themselves off, then the person lands on Jobs.

use rune::{El, Tx, col, row, text};

use super::icons;
use super::look::{self, Brand, Look, On, READ_W, Tone, space, ty};
use super::notices;
use crate::browse;
use crate::paths::APP_NAME;
use crate::state::{self, Phase, SignIn, State};

/// Where a step stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Done,
    ToDo,
}

pub fn page(s: &State, t: &Look) -> El {
    let steps = look::sheet(t)
        .key("steps")
        .py(space::S)
        .gap(0.0)
        .child(step(1, Brand::ChatGpt, "Sign in with ChatGPT", "The assistant runs on your ChatGPT plan. Signing in opens your browser; come back here when you are done.", sign_in_status(s), sign_in_action(s, t), t))
        .child(look::rule(t))
        .child(extension_step(s, t))
        .child(look::rule(t))
        .child(cv_step(s, t));

    let finish = if s.setup_complete() {
        look::primary("Start finding jobs").icon_end(&icons::ARROW_RIGHT).build(t).on_press(|s: &mut State| s.finish_setup())
    } else {
        look::hint(
            match (s.signed_in, s.cv_saved()) {
                (false, false) => "Sign in and add your CV to continue.",
                (false, true) => "Sign in to continue.",
                _ => "Add your CV to continue.",
            },
            t,
        )
        .w_fit()
    };

    let content = col()
        .key("setup")
        .w_full()
        .max_w(READ_W)
        .self_center()
        .px(space::XL)
        .py(space::XL)
        .gap(space::L)
        .child(
            col()
                .w_full()
                .gap(space::S)
                .mb(space::S)
                .child(row().gap(10.0).center_y().child(look::app_mark(24.0)).child(text(APP_NAME).font(ty::META_STRONG).color(t.c.ink_2)))
                .child(look::words("Three things before your first job", ty::TITLE, t.c.ink).role("heading").level(1).mt(space::S))
                .child(look::body_2(
                    "The assistant reads job postings, tells you which ones fit your CV, and helps you apply. It needs a few things from you first. Each step ticks itself off when it is done.",
                    t,
                )),
        )
        .children(notices(s, t))
        .child(steps)
        .child(row().w_full().justify_end().center_y().child(finish));

    col().key("window").w_full().h_full().fill(t.c.canvas).child(look::scroll_area("setup-scroll", content, t))
}

fn sign_in_status(s: &State) -> Step {
    if s.signed_in { Step::Done } else { Step::ToDo }
}

fn sign_in_action(s: &State, t: &Look) -> Option<El> {
    if s.signed_in {
        return None;
    }
    Some(match (&s.phase, &s.sign_in) {
        (Phase::Starting, _) => look::status(Tone::Quiet, true, &icons::CLOCK, "Getting ready, this takes a few seconds", t),
        (Phase::Failed(_), _) => look::status(Tone::Bad, false, &icons::CIRCLE_ALERT, "The assistant could not start, see above", t),
        (Phase::Ready, SignIn::Waiting) => row()
            .gap(space::M)
            .center_y()
            .flex_wrap()
            .child(look::secondary("Waiting for you in the browser", On::Sheet).busy(true).build(t))
            .child(look::hint("Finish signing in there, then come back.", t).w_fit().shrink()),
        (Phase::Ready, sign_in) => col()
            .w_full()
            .gap(space::S)
            .child(look::primary("Sign in with ChatGPT").icon(look::CHATGPT).build(t).on_press(|s: &mut State| state::sign_in(s)))
            .children(match sign_in {
                SignIn::Failed(e) => Some(look::status(Tone::Bad, false, &icons::CIRCLE_ALERT, e, t)),
                _ => None,
            }),
    })
}

/// The browser extension step. The app checks every few seconds while this screen is open, so it
/// ticks itself off once the extension is connected.
fn extension_step(s: &State, t: &Look) -> El {
    let (status, action) = match s.extension {
        Some(true) => (Step::Done, None),
        connected => {
            let add = look::primary("Add the extension").icon(&icons::EXTERNAL_LINK).build(t).on_press_tx(|_: &mut State, tx: &mut Tx| {
                let _ = tx.open_url(browse::STORE_URL);
            });
            let note = if connected.is_none() { "Checking whether it is there" } else { "Add it from the Chrome Web Store. This step ticks itself off once it is connected." };
            (Step::ToDo, Some(row().w_full().gap(space::M).center_y().flex_wrap().child(add).child(look::hint(note, t).w_fit().shrink())))
        }
    };
    step(
        2,
        Brand::Chrome,
        "Add the browser extension",
        "Lets the assistant look for jobs on LinkedIn and Indeed and fill in application forms for you in Chrome. Nothing is sent without your say.",
        status,
        action,
        t,
    )
}

fn cv_step(s: &State, t: &Look) -> El {
    let status = if s.cv_saved() { Step::Done } else { Step::ToDo };
    let about = "Choose your CV file, or paste its text. Every job is compared against it, and the assistant only says what your CV backs up.";
    if s.cv_saved() && !s.profile_changed() {
        let lines = s.cv.text.lines().filter(|l| !l.trim().is_empty()).count();
        let first = s.cv.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
        let saved = look::with_icon(&icons::FILE_USER, format!("Saved: {first}, {lines} lines. You can change it any time in Profile."), ty::META, t.c.ink_2, t.c.ink_2);
        return step_with(3, mark_icon(&icons::FILE_USER, t), "Add your CV", about, status, Some(saved), t);
    }
    let action = col()
        .w_full()
        .gap(space::M)
        .child(super::profile::choose_file(s, On::Sheet, t))
        .child(col().key("setup-cv").w_full().child(look::text_area(&s.cv, "Your CV", "Paste the text of your CV here", 7, |s: &mut State| &mut s.cv, t)))
        .child(
            row()
                .gap(space::M)
                .center_y()
                .child(look::primary("Save my CV").icon(&icons::SAVE).build(t).on_press(|s: &mut State| {
                    if s.has_cv() {
                        state::import_text(s, s.cv.text.clone());
                    }
                }))
                .children(s.profile_note.as_ref().map(|e| look::status(Tone::Bad, false, &icons::CIRCLE_ALERT, e, t))),
        );
    step_with(3, mark_icon(&icons::FILE_USER, t), "Add your CV", about, status, Some(action), t)
}

fn mark_icon(i: &'static rune::Icon, t: &Look) -> El {
    look::glyph(i, look::ICON, t.c.ink_2)
}

fn step(n: u8, brand: Brand, title: &str, about: &str, status: Step, action: Option<El>, t: &Look) -> El {
    step_with(n, look::brand_mark(brand, look::BRAND_MARK, t), title, about, status, action, t)
}

/// One step: its mark (the product it uses, or an icon), title and state, what it is for, and
/// what to do. The number shows in the label so the order reads without colour.
fn step_with(n: u8, mark: El, title: &str, about: &str, status: Step, action: Option<El>, t: &Look) -> El {
    let tile = look::tile(mark, 40.0, t.c.well);
    let label = match status {
        Step::Done => look::chip("Done", Tone::Good, Some(&icons::CHECK), t),
        Step::ToDo => look::chip(&format!("Step {n}"), Tone::Accent, None, t),
    };
    let show_action = status != Step::Done || action.is_some();
    row()
        .key(format!("step-{n}"))
        .role("group")
        .label(title)
        .w_full()
        .py(space::L)
        .gap(space::L)
        .items_start()
        .child(tile)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(6.0)
                .child(
                    row()
                        .w_full()
                        .gap(space::M)
                        .center_y()
                        .min_h(28.0)
                        .child(look::line(title, ty::SECTION, t.c.ink).grow(1.0))
                        .child(label),
                )
                .child(look::body_2(about, t))
                .children(action.filter(|_| show_action).map(|a| a.mt(space::S))),
        )
}

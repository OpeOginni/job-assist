//! First run: one question a screen. Connect an AI account, add the CV, then the person lands on
//! Jobs. The browser extension is asked for later, when a job site search or a form first needs
//! it.

use rune::{Align, El, Tx, col, el, row, text};

use super::icons;
use super::look::{self, Brand, Look, On, Tone, space, ty};
use crate::browse::BrowseStatus;
use crate::opencode::{self, Connect, PROVIDERS};
use crate::state::{self, Phase, SignIn, State};

/// The width of a step's buttons and words.
const STEP_W: f32 = 400.0;

pub fn page(s: &State, t: &Look) -> El {
    let cv_done = cv_done(s);
    // Which step, how many there are, what it asks, and what to do about it.
    let (step, title, about, action) = if let Phase::Failed(e) = &s.phase {
        (
            0,
            None,
            None,
            look::sheet(t).child(super::start_failed(e, t)),
        )
    } else if !s.signed_in() {
        (
            1,
            Some("Connect your AI account"),
            Some(
                "The assistant uses the plan you already pay for. Your browser opens so you can sign in.",
            ),
            sign_in(s, t),
        )
    } else if !cv_done {
        (
            2,
            Some("Add your CV"),
            Some(
                "Every job is compared with it, and the assistant only says what your CV backs up.",
            ),
            cv(s, t),
        )
    } else {
        (3, Some("You're all set"), None, done(s, t))
    };

    let words = |w: &str, style, color| look::words(w, style, color).align(Align::Center);
    let content = col()
        .key("setup")
        .w_full()
        .max_w(STEP_W + space::XL * 2.0)
        .self_center()
        .items_center()
        .px(space::XL)
        .pt(space::XL)
        .pb(space::XL)
        .gap(space::XL)
        .child(look::app_mark(84.0))
        .children(title.map(|title| {
            col()
                .w_full()
                .gap(space::S)
                .child(words(title, ty::DISPLAY, t.c.ink).role("heading").level(1))
                .children(about.map(|a| words(a, ty::BODY, t.c.ink_2)))
        }))
        .children(s.error.as_ref().map(|e| problem(e, t)))
        .child(col().key(format!("step-{step}")).w_full().child(action))
        .children((step > 0).then(|| progress(step, t)));

    col()
        .key("window")
        .w_full()
        .h_full()
        .fill(t.c.canvas)
        // The window's top edge moves it, as a title bar does.
        .child(el().w_full().h(36.0).window_drag())
        .child(look::scroll_area(
            "setup-scroll",
            col().w_full().py(space::XL).child(content),
            t,
        ))
}

/// A CV is saved and not being changed. Other changes on the Profile can wait unsaved: they used to
/// keep someone who came back to connect an account on the CV step.
fn cv_done(s: &State) -> bool {
    s.cv_saved() && s.cv.text == s.saved.cv
}

/// How far along the steps are, as two short bars.
fn progress(step: usize, t: &Look) -> El {
    row()
        .role("group")
        .label(format!("Step {} of 2", step.min(2)))
        .gap(6.0)
        .children((1..=2).map(|n| {
            el().w(28.0).h(4.0).radius(2.0).fill(if n <= step {
                t.c.accent
            } else {
                t.c.line_strong
            })
        }))
}

/// What went wrong, wrapping under its icon.
fn problem(words: &str, t: &Look) -> El {
    row()
        .role("alert")
        .w_full()
        .gap(space::S)
        .items_start()
        .child(look::glyph(&icons::CIRCLE_ALERT, look::ICON_SMALL, t.c.bad.fg).mt(2.0))
        .child(look::words(words, ty::META_STRONG, t.c.bad.fg).shrink())
}

fn sign_in(s: &State, t: &Look) -> El {
    match &s.phase {
        Phase::Ready => connect(s, true, t),
        _ => row().w_full().justify_center().child(look::status(
            Tone::Quiet,
            true,
            &icons::CLOCK,
            "Getting ready, this takes a few seconds",
            t,
        )),
    }
}

/// Both steps are done: what the app has, and the way in.
fn done(s: &State, t: &Look) -> El {
    let first =
        s.cv.text
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or_default();
    let have = |words: String| {
        look::with_icon(
            &icons::CIRCLE_CHECK,
            words,
            ty::BODY,
            t.c.ink_2,
            t.c.good.fg,
        )
    };
    col()
        .w_full()
        .items_center()
        .gap(space::S)
        .child(have(format!("Connected to {}", connected_names(s))))
        .child(have(format!("CV saved for {first}")))
        .child(
            look::primary("Start finding jobs")
                .icon_end(&icons::ARROW_RIGHT)
                .large()
                .build(t)
                .key("finish-setup")
                .mt(space::L)
                .on_press(|s: &mut State| s.finish_setup()),
        )
}

/// The CV step's name as a place to drop a file.
const DROP: &str = "setup-cv";

/// The CV step: choose a file, drop one, or paste the text.
fn cv(s: &State, t: &Look) -> El {
    let over = s.drop_over == Some(DROP);
    if s.importing {
        return col()
            .w_full()
            .items_center()
            .gap(space::S)
            .child(look::status(
                Tone::Quiet,
                true,
                &icons::CLOCK,
                "Reading your CV",
                t,
            ))
            .child(
                look::hint(
                    "The assistant tidies its lines without changing a word. This takes a minute.",
                    t,
                )
                .align(Align::Center),
            );
    }
    let paste = s.cv_paste || s.has_cv();
    let choose = look::primary("Choose your CV file")
        .icon(&icons::UPLOAD)
        .large()
        .build(t)
        .key("choose-cv")
        .on_press(|_: &mut State, tx: &mut Tx| super::profile::pick_cv(tx));
    let step = super::profile::drop_cv(col().w_full().gap(space::M), DROP)
        .children(
            s.import_note
                .as_ref()
                .or(s.profile_note.as_ref())
                .map(|e| problem(e, t)),
        )
        .child(choose)
        .child(
            look::hint(
                if over {
                    "Let go to add it"
                } else {
                    "Or drop it here. PDF, Word (.docx) or text"
                },
                t,
            )
            .align(Align::Center),
        );
    if !paste {
        return step.child(
            quiet("Paste the text instead", t)
                .key("paste-cv")
                .on_press(|s: &mut State| s.cv_paste = true),
        );
    }
    let written = s.has_cv();
    let save = look::secondary("Save my CV", On::Canvas)
        .large()
        .disabled(!written)
        .build(t)
        .key("save-cv");
    step.child(col().key("setup-cv").w_full().child(look::text_area(
        &s.cv,
        "Your CV",
        "Paste the text of your CV here",
        9,
        |s: &mut State| &mut s.cv,
        t,
    )))
    .child(if written {
        save.on_press(|s: &mut State| state::import_text(s, s.cv.text.clone()))
    } else {
        save
    })
}

/// A quiet way out of a step's main choice: words that fill in on hover.
fn quiet(label: &str, t: &Look) -> El {
    let c = &t.c;
    row()
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .focus_ring(2.0, 0.0, c.accent)
        .self_center()
        .h(look::CONTROL_H)
        .px(space::M)
        .center_y()
        .radius(look::radius::CONTROL)
        .fill(c.well.alpha(0.0))
        .hover_fill(c.well)
        .press_fill(c.well_press)
        .child(look::line(label.to_owned(), ty::LABEL, c.ink_2))
}

/// The connected accounts' names, in the app's order: "ChatGPT, OpenRouter, OpenCode".
fn connected_names(s: &State) -> String {
    opencode::connected_accounts(&s.connected)
        .into_iter()
        .map(|(_, name)| name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Connect an AI account: "Continue with ChatGPT" first, and the accounts that take a pasted key
/// behind a quieter "Use something else". `large` stacks big buttons for the first-run step;
/// Profile sets them side by side. Providers
/// already signed in to are left out (Profile adds another account of its own); another key adds
/// another account.
pub fn connect(s: &State, large: bool, t: &Look) -> El {
    let waiting = match &s.sign_in {
        SignIn::Waiting { provider, code } => Some((*provider, code.as_deref())),
        _ => None,
    };
    let browser_signin = |id: &str| {
        matches!(
            opencode::provider(id).map(|p| p.connect),
            Some(Connect::OAuth { .. } | Connect::ClaudeCode)
        )
    };

    // Sign in in the browser: the first one offered is the step's primary button.
    let oauth_providers: Vec<_> = PROVIDERS
        .iter()
        .filter(|p| browser_signin(p.id) && !s.connected.iter().any(|c| c == p.id))
        .collect();
    let has_oauth = !oauth_providers.is_empty();
    let oauth = has_oauth.then(|| {
        let mut r = if large {
            col().w_full().gap(space::S + 2.0)
        } else {
            row().w_full().gap(space::S).center_y().flex_wrap()
        };
        for (i, p) in oauth_providers.into_iter().enumerate() {
            let label = format!("Continue with {}", p.name);
            let button = match (i, large) {
                (0, true) => look::primary(label).large(),
                // Beside an account that works, another is only an option.
                (0, false) if s.connected.is_empty() => look::primary(label),
                (_, true) => look::secondary(label, On::Canvas).large(),
                (_, false) => look::secondary(label, On::Sheet),
            };
            let id = p.id;
            let button = button.icon(look::provider_icon(id));
            let busy = waiting.is_some_and(|(w, _)| w == id);
            let button = button.busy(busy).disabled(waiting.is_some() && !busy).build(t).key(format!("connect-{id}"));
            r = r.child(if waiting.is_some() { button } else { button.on_press(move |s: &mut State| state::connect_oauth(s, id)) });
        }
        col().w_full().gap(space::S).child(r).child({
            let needs = look::hint("Works with paid plans such as Plus, Pro or Max. Claude also needs the Claude Code app.", t);
            if large { needs.align(Align::Center).mt(space::XS) } else { needs }
        })
    });
    let browser = waiting.filter(|(p, _)| browser_signin(p)).map(|(p, code)| {
        col()
            .w_full()
            .gap(space::XS)
            .child(look::hint(
                if p == "claude-agent" {
                    "Connecting to Claude Code. If your browser opens, sign in to Claude there, then come back."
                } else if s.connected.iter().any(|c| c == p) {
                    "In the browser, sign in with the other account (sign out of the first one there if it skips straight through), then come back."
                } else {
                    "Finish signing in in the browser, then come back."
                },
                t,
            )
            .align(if large { Align::Center } else { Align::Start }))
            .children(code.map(|code| {
                let code = code.strip_prefix("Enter code:").map_or(code, str::trim);
                row()
                    .gap(space::S)
                    .center_y()
                    .child(look::meta("If the page asks for a code:", t).w_fit())
                    .child(
                        text(code.to_owned())
                            .font(ty::BODY_STRONG)
                            .color(t.c.ink)
                            .key("device-code"),
                    )
            }))
    });

    // Or paste a key: shown at once when there is no sign-in left to offer.
    let saving = waiting.is_some_and(|(p, _)| !browser_signin(p));
    let open = s.other_accounts || !has_oauth || saving;
    let toggle = has_oauth.then(|| {
        let b = if large {
            quiet(
                if open {
                    "Hide the other accounts"
                } else {
                    "Use something else"
                },
                t,
            )
        } else {
            look::secondary("Other AI accounts", On::Sheet)
                .icon(&icons::KEY_ROUND)
                .icon_end(if open {
                    &icons::CHEVRON_UP
                } else {
                    &icons::CHEVRON_DOWN
                })
                .small()
                .build(t)
        };
        b.key("other-accounts")
            .on_press(move |s: &mut State| s.other_accounts = !open)
    });

    col()
        .w_full()
        .gap(space::M)
        .children(oauth)
        .children(browser)
        .children(toggle)
        .children(open.then(|| key_accounts(s, waiting.is_none(), saving, t)))
        .children(match &s.sign_in {
            SignIn::Failed(e) => Some(problem(e, t)),
            _ => None,
        })
}

/// The accounts that take a pasted key: OpenRouter and OpenCode (Zen and Go), with their marks.
fn key_accounts(s: &State, idle: bool, saving: bool, t: &Look) -> El {
    let pills = row()
        .gap(space::S)
        .flex_wrap()
        .children(opencode::KEY_ACCOUNTS.iter().map(|&(id, name)| {
            look::choice_with_icon(name, look::provider_icon(id), s.key_provider == id, t)
                .key(format!("key-{id}"))
                .on_press(move |s: &mut State| s.key_provider = id)
        }));
    let name = opencode::key_account_name(s.key_provider);
    let can = idle && !s.api_key.text.trim().is_empty();
    let save = look::secondary(if saving { "Connecting" } else { "Connect" }, On::Sheet)
        .busy(saving)
        .disabled(!can && !saving)
        .build(t)
        .key("connect-key");
    let save = if can {
        save.on_press(|s: &mut State| state::connect_key(s))
    } else {
        save
    };
    let field = look::input(
        &s.api_key,
        format!("{name} key"),
        format!("Paste your {name} key"),
        On::Sheet,
    )
    .leading(&icons::KEY_ROUND)
    .secure()
    .build(
        |s: &mut State| &mut s.api_key,
        Some(Box::new(|s: &mut State, _: &mut Tx| {
            if !matches!(s.sign_in, SignIn::Waiting { .. }) {
                state::connect_key(s);
            }
        })),
        t,
    );
    let key_row = row()
        .w_full()
        .gap(space::S)
        .center_y()
        .child(
            col()
                .key("api-key")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(field),
        )
        .child(save);
    col()
        .key("key-accounts")
        .w_full()
        .gap(space::M)
        .child(look::meta("Paste a key from one of these accounts. You pay them for what the assistant uses. One OpenCode key works for both OpenCode Zen and OpenCode Go.", t))
        .child(pills)
        .child(key_row)
        .child(look::meta("The key stays on this computer and is never shown again.", t))
}

/// One line on top of a screen that wants the extension: what it is for, and the button.
pub fn extension_notice(s: &State, t: &Look) -> El {
    let (title, about) = if s.connecting {
        (
            "Press Add to Chrome on the page that opened",
            "Then come back. If you already have the extension, it connects by itself.",
        )
    } else {
        (
            "Search employers' own sites and job boards",
            "In your own Chrome. The app only reads there.",
        )
    };
    let go = look::primary("Connect Chrome")
        .small()
        .busy(s.connecting)
        .build(t)
        .key("add-extension")
        .self_center();
    let go = if s.connecting {
        go
    } else {
        go.on_press(state::connect_browser)
    };
    look::sheet(t)
        .key("extension-needed")
        .py(space::M)
        .px(space::L)
        .child(
            row()
                .w_full()
                .gap(space::M)
                .center_y()
                .child(look::brand_mark(Brand::Chrome, look::BRAND_MARK, t))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(look::line(title, ty::BODY_STRONG, t.c.ink))
                        .child(look::line(about, ty::META, t.c.ink_2)),
                )
                .child(go),
        )
}

/// The browser extension's install help, shown where something first needs it: a job site
/// search, or filling a form. It goes away by itself once the extension is connected.
pub fn extension_help(s: &State, about: &str, t: &Look) -> El {
    let closed = s.extension == Some(BrowseStatus::NotConnected { paired: true });
    let (title, about, next) = if closed {
        (
            "Open Chrome",
            "The app works in your own Chrome, and cannot reach it now. Open Chrome, and check that the OpenCode Browse extension is turned on.",
            None,
        )
    } else {
        let add = look::primary(if s.connecting {
            "Waiting for Chrome"
        } else {
            "Connect Chrome"
        })
        .icon(&icons::EXTERNAL_LINK)
        .small()
        .disabled(s.connecting)
        .build(t)
        .key("add-extension")
        .on_press(state::connect_browser);
        let hint = if s.connecting {
            "Press Add to Chrome on the page that opened, then come back. If you already have the extension, it connects by itself."
        } else {
            "Opens the Chrome Web Store to add the extension. If you already have it, this connects it."
        };
        (
            "Connect the browser extension in Chrome",
            about,
            Some(
                row()
                    .w_full()
                    .gap(space::M)
                    .center_y()
                    .flex_wrap()
                    .mt(space::S)
                    .child(add)
                    .child(look::hint(hint, t).w_fit().shrink()),
            ),
        )
    };
    row()
        .key("extension-help")
        .w_full()
        .gap(space::L)
        .items_start()
        .child(look::tile(
            look::brand_mark(Brand::Chrome, look::BRAND_MARK, t),
            40.0,
            t.c.well,
        ))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(6.0)
                .child(look::line(title, ty::SECTION, t.c.ink))
                .child(look::body_2(about, t))
                .children(next),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::Paths;
    use rune::TextEdit;

    #[test]
    fn only_the_cv_holds_up_setup() {
        let root =
            std::env::temp_dir().join(format!("jsa-setup-{}", uuid::Uuid::new_v4().simple()));
        let paths = Paths::under(root.join("data"), root);
        paths.ensure().unwrap();
        paths.save_cv("Amara Okafor\nTeacher").unwrap();
        let mut s = State::open(paths, None);
        s.locations = TextEdit::new("Leeds");
        assert!(s.profile_changed() && cv_done(&s));
        s.cv = TextEdit::new("Amara Okafor");
        assert!(!cv_done(&s));
    }
}

//! First run: one question a screen. Connect an AI account, add the CV, then the person lands on
//! Jobs. The browser extension is asked for later, when a job site search or a form first needs
//! it. Profile > Settings opens the account step again to add another account.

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
    } else if s.adding_account {
        // Not one of the first-run steps: no progress bars.
        (
            0,
            Some("Add an AI account"),
            Some(
                "Your browser opens so you can sign in. You can switch between your accounts in Settings.",
            ),
            add_account(s, t),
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

/// Adding another account: the first step's choices, what is connected now, and the way back.
fn add_account(s: &State, t: &Look) -> El {
    col()
        .w_full()
        .items_center()
        .gap(space::L)
        .child(sign_in(s, t))
        .children(s.signed_in().then(|| {
            look::with_icon(
                &icons::CIRCLE_CHECK,
                format!("Connected now: {}", account_names(s)),
                ty::META,
                t.c.ink_2,
                t.c.good.fg,
            )
        }))
        .child(
            look::secondary("Back to settings", On::Canvas)
                .build(t)
                .key("back-to-settings")
                .self_center()
                .on_press(|s: &mut State| {
                    s.adding_account = false;
                    s.setup_open = false;
                }),
        )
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
        Phase::Ready => connect(s, t),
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
        .child(have(format!("Connected to {}", account_names(s))))
        .child(have(format!("CV saved for {first}")))
        // "Saved, but the assistant could not read it" stays in view after the CV step.
        .children(s.import_note.as_ref().map(|e| problem(e, t)))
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
            look::secondary("Paste the text instead", On::Canvas)
                .icon(&icons::PENCIL)
                .build(t)
                .key("paste-cv")
                .self_center()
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

/// The accounts connected, in the app's order: "ChatGPT (2 accounts), OpenRouter".
fn account_names(s: &State) -> String {
    opencode::connected_accounts(&s.connected)
        .into_iter()
        .map(
            |(id, name)| match s.accounts.iter().filter(|a| a.provider == id).count() {
                n @ 2.. => format!("{name} ({n} accounts)"),
                _ => name.to_owned(),
            },
        )
        .collect::<Vec<_>>()
        .join(", ")
}

/// What a browser sign-in needs, said under the buttons.
fn plan_note(provider: &str, claude_ready: bool) -> Option<&'static str> {
    match provider {
        "claude-agent" if claude_ready => {
            Some("You are signed in to Claude on this computer already.")
        }
        "openai" => Some("ChatGPT needs a paid plan, such as Plus or Pro."),
        "claude-agent" => Some("Claude needs a Pro or Max plan and the Claude Code app."),
        _ => None,
    }
}

/// Connect an AI account: a big button for each account signed in to in the browser, and the
/// accounts that take a pasted key behind "Use something else". Claude comes first when this
/// computer is signed in to it, as it then takes one press. An account connected already
/// is offered again as another account, after the ones not connected yet; Claude, which runs on
/// the one Claude Code app, is not. Another key adds another account.
fn connect(s: &State, t: &Look) -> El {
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
    let connected = |id: &str| s.connected.iter().any(|c| c == id);

    // Sign in in the browser: the first one offered is the step's primary button.
    let mut offered: Vec<_> = PROVIDERS
        .iter()
        .filter(|p| match p.connect {
            Connect::OAuth { .. } => true,
            Connect::ClaudeCode => !connected(p.id),
            Connect::Key => false,
        })
        .collect();
    let ready = |id: &str| id == "claude-agent" && s.claude_ready;
    offered.sort_by_key(|p| (connected(p.id), !ready(p.id)));
    let has_oauth = !offered.is_empty();
    let oauth = has_oauth.then(|| {
        let buttons = offered.iter().enumerate().map(|(i, p)| {
            let label = if connected(p.id) {
                format!("Add another {} account", p.name)
            } else if ready(p.id) {
                format!("Use {}", p.name)
            } else {
                format!("Continue with {}", p.name)
            };
            let button = match i {
                0 => look::primary(label),
                _ => look::secondary(label, On::Canvas),
            };
            let id = p.id;
            let busy = waiting.is_some_and(|(w, _)| w == id);
            let button = button
                .large()
                .icon(look::provider_icon(id))
                .busy(busy)
                .disabled(waiting.is_some() && !busy)
                .build(t)
                .key(format!("connect-{id}"));
            match waiting {
                Some(_) => button,
                None => button.on_press(move |s: &mut State| state::connect_oauth(s, id)),
            }
        });
        let plans: Vec<&str> = offered
            .iter()
            .filter_map(|p| plan_note(p.id, s.claude_ready))
            .collect();
        col()
            .w_full()
            .gap(space::S + 2.0)
            .children(buttons)
            .children((!plans.is_empty()).then(|| {
                look::hint(plans.join(" "), t)
                    .align(Align::Center)
                    .mt(space::XS)
            }))
    });
    let browser = waiting.filter(|(p, _)| browser_signin(p)).map(|(p, code)| {
        col()
            .w_full()
            .gap(space::XS)
            .child(look::hint(
                if ready(p) {
                    "Connecting to Claude. This takes a few seconds."
                } else if p == "claude-agent" {
                    "Connecting to Claude Code. If your browser opens, sign in to Claude there, then come back."
                } else if connected(p) {
                    "In the browser, sign in with the other account (sign out of the first one there if it skips straight through), then come back."
                } else {
                    "Finish signing in in the browser, then come back."
                },
                t,
            )
            .align(Align::Center))
            // The engine also uses this for remarks, such as that the page closes by itself.
            .children(code.and_then(|c| c.strip_prefix("Enter code:")).map(|code| {
                row()
                    .gap(space::S)
                    .center_y()
                    .self_center()
                    .child(look::meta("If the page asks for a code:", t).w_fit())
                    .child(
                        text(code.trim().to_owned())
                            .font(ty::BODY_STRONG)
                            .color(t.c.ink)
                            .key("device-code"),
                    )
            }))
    });

    // Or paste a key: shown at once when there is no sign-in to offer.
    let saving = waiting.is_some_and(|(p, _)| !browser_signin(p));
    let open = s.other_accounts || !has_oauth || saving;
    let toggle = has_oauth.then(|| {
        look::secondary("Use something else", On::Canvas)
            .icon(&icons::KEY_ROUND)
            .icon_end(if open {
                &icons::CHEVRON_UP
            } else {
                &icons::CHEVRON_DOWN
            })
            .build(t)
            .key("other-accounts")
            .expanded(open)
            .self_center()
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
    let save = look::secondary(if saving { "Connecting" } else { "Connect" }, On::Canvas)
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
        On::Canvas,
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
        .child(pills)
        .child(key_row)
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

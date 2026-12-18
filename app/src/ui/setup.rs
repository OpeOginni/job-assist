//! First run: two steps that tick themselves off, then the person lands on Jobs. The browser
//! extension is asked for later, when a job site search or a form first needs it.

use rune::{El, Tx, col, row, text};

use super::icons;
use super::look::{self, Brand, Look, On, READ_W, Tone, space, ty};
use super::notices;
use crate::browse::BrowseStatus;
use crate::opencode::{self, Connect, PROVIDERS};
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
        .child(step_with(
            1,
            mark_icon(&icons::LOG_IN, t),
            "Connect your AI account",
            "The assistant runs on an AI account you already have. Signing in opens your browser; come back here when you are done.",
            sign_in_status(s),
            sign_in_action(s, t),
            t,
        ))
        .child(look::rule(t))
        .child(cv_step(s, t));

    let finish = if s.setup_complete() {
        look::primary("Start finding jobs")
            .icon_end(&icons::ARROW_RIGHT)
            .build(t)
            .on_press(|s: &mut State| s.finish_setup())
    } else {
        look::hint(
            match (s.signed_in(), s.cv_saved()) {
                (false, false) => "Connect an AI account and add your CV to continue.",
                (false, true) => "Connect an AI account to continue.",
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
                .child(look::words("Two things before your first job", ty::TITLE, t.c.ink).role("heading").level(1).mt(space::S))
                .child(look::body_2(
                    "The assistant reads job postings, tells you which ones fit your CV, and helps you apply. It needs two things from you first. Each step ticks itself off when it is done.",
                    t,
                )),
        )
        .children(notices(s, t))
        .child(steps)
        .child(row().w_full().justify_end().center_y().child(finish));

    col()
        .key("window")
        .w_full()
        .h_full()
        .fill(t.c.canvas)
        .child(look::scroll_area("setup-scroll", content, t))
}

fn sign_in_status(s: &State) -> Step {
    if s.signed_in() {
        Step::Done
    } else {
        Step::ToDo
    }
}

fn sign_in_action(s: &State, t: &Look) -> Option<El> {
    if s.signed_in() {
        return Some(look::with_icon(
            &icons::CIRCLE_CHECK,
            format!(
                "Connected: {}. You can add another in Profile.",
                connected_names(s)
            ),
            ty::META,
            t.c.ink_2,
            t.c.ink_2,
        ));
    }
    Some(match &s.phase {
        Phase::Starting => look::status(
            Tone::Quiet,
            true,
            &icons::CLOCK,
            "Getting ready, this takes a few seconds",
            t,
        ),
        Phase::Failed(_) => look::status(
            Tone::Bad,
            false,
            &icons::CIRCLE_ALERT,
            "The assistant could not start, see above",
            t,
        ),
        Phase::Ready => connect(s, t),
    })
}

/// The connected accounts' names, in the app's order: "ChatGPT, OpenRouter, OpenCode".
fn connected_names(s: &State) -> String {
    opencode::connected_accounts(&s.connected)
        .into_iter()
        .map(|(_, name)| name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Connect an AI account: "Sign in with ChatGPT" first, and the accounts that take a pasted key
/// behind a quieter "Other AI accounts". Used by the first-run step and Profile. Providers
/// already signed in to are left out (Profile adds another account of its own); another key adds
/// another account.
pub fn connect(s: &State, t: &Look) -> El {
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
        let mut r = row().w_full().gap(space::M).center_y().flex_wrap();
        for (i, p) in oauth_providers.into_iter().enumerate() {
            let label = format!("Sign in with {}", p.name);
            let button = if i == 0 { look::primary(label) } else { look::secondary(label, On::Sheet) };
            let id = p.id;
            let button = button.icon(look::provider_icon(id));
            let busy = waiting.is_some_and(|(w, _)| w == id);
            let button = button.busy(busy).disabled(waiting.is_some() && !busy).build(t).key(format!("connect-{id}"));
            r = r.child(if waiting.is_some() { button } else { button.on_press(move |s: &mut State| state::connect_oauth(s, id)) });
        }
        col().w_full().gap(space::S).child(r).child(look::meta("Works with a paid ChatGPT or Claude plan, such as Plus, Pro or Max. The assistant uses your plan, so there is nothing extra to pay. Claude also needs the Claude Code app on this computer.", t))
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
            ))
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
        look::secondary("Other AI accounts", On::Sheet)
            .icon(&icons::KEY_ROUND)
            .icon_end(if open {
                &icons::CHEVRON_UP
            } else {
                &icons::CHEVRON_DOWN
            })
            .small()
            .build(t)
            .key("other-accounts")
            .on_press(move |s: &mut State| s.other_accounts = !open)
    });

    col()
        .w_full()
        .gap(space::M)
        .children(oauth)
        .children(browser)
        .children(toggle.map(|b| row().w_full().mt(space::XS).child(b)))
        .children(open.then(|| key_accounts(s, waiting.is_none(), saving, t)))
        .children(match &s.sign_in {
            SignIn::Failed(e) => Some(look::status(Tone::Bad, false, &icons::CIRCLE_ALERT, e, t)),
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

fn cv_step(s: &State, t: &Look) -> El {
    let status = if s.cv_saved() { Step::Done } else { Step::ToDo };
    let about = "Choose your CV file, or paste its text. Every job is compared against it, and the assistant only says what your CV backs up.";
    if s.cv_saved() && !s.profile_changed() {
        let lines = s.cv.text.lines().filter(|l| !l.trim().is_empty()).count();
        let first =
            s.cv.text
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or_default();
        let saved = look::with_icon(
            &icons::FILE_USER,
            format!("Saved: {first}, {lines} lines. You can change it any time in Profile."),
            ty::META,
            t.c.ink_2,
            t.c.ink_2,
        );
        return step_with(
            2,
            mark_icon(&icons::FILE_USER, t),
            "Add your CV",
            about,
            status,
            Some(saved),
            t,
        );
    }
    let action = col()
        .w_full()
        .gap(space::M)
        .child(super::profile::choose_file(s, On::Sheet, t))
        .child(col().key("setup-cv").w_full().child(look::text_area(
            &s.cv,
            "Your CV",
            "Paste the text of your CV here",
            7,
            |s: &mut State| &mut s.cv,
            t,
        )))
        .child(
            row()
                .gap(space::M)
                .center_y()
                .child(
                    look::primary("Save my CV")
                        .icon(&icons::SAVE)
                        .build(t)
                        .on_press(|s: &mut State| {
                            if s.has_cv() {
                                state::import_text(s, s.cv.text.clone());
                            }
                        }),
                )
                .children(
                    s.profile_note
                        .as_ref()
                        .map(|e| look::status(Tone::Bad, false, &icons::CIRCLE_ALERT, e, t)),
                ),
        );
    step_with(
        2,
        mark_icon(&icons::FILE_USER, t),
        "Add your CV",
        about,
        status,
        Some(action),
        t,
    )
}

fn mark_icon(i: &'static rune::Icon, t: &Look) -> El {
    look::glyph(i, look::ICON, t.c.ink_2)
}

/// One step: its mark (the product it uses, or an icon), title and state, what it is for, and
/// what to do. The number shows in the label so the order reads without colour.
fn step_with(
    n: u8,
    mark: El,
    title: &str,
    about: &str,
    status: Step,
    action: Option<El>,
    t: &Look,
) -> El {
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

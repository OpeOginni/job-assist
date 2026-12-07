//! First run: three steps that tick themselves off, then the person lands on Jobs.

use rune::{El, Tx, col, el, row, text};

use super::icons;
use super::look::{self, Brand, Look, On, READ_W, Tone, space, ty};
use super::notices;
use crate::browse;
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
            "Connect an AI account",
            "The assistant runs on an AI account you already have. Signing in opens your browser; come back here when you are done.",
            sign_in_status(s),
            sign_in_action(s, t),
            t,
        ))
        .child(look::rule(t))
        .child(extension_step(s, t))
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
                .child(look::words("Three things before your first job", ty::TITLE, t.c.ink).role("heading").level(1).mt(space::S))
                .child(look::body_2(
                    "The assistant reads job postings, tells you which ones fit your CV, and helps you apply. It needs a few things from you first. Each step ticks itself off when it is done.",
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

/// Connect an AI account: sign in with ChatGPT or OpenCode in the browser, or paste an API key.
/// Used by the first-run step and Profile. Providers already signed in to are left out; a key
/// can be replaced.
pub fn connect(s: &State, t: &Look) -> El {
    let waiting = match &s.sign_in {
        SignIn::Waiting { provider, code } => Some((*provider, code.as_deref())),
        _ => None,
    };
    let browser_signin = |id: &str| {
        matches!(
            opencode::provider(id).map(|p| p.connect),
            Some(Connect::OAuth { .. })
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
            let button = if i == 0 {
                look::primary(label)
            } else {
                look::secondary(label, On::Sheet)
            };
            let id = p.id;
            let button = button.icon(look::provider_icon(id));
            let busy = waiting.is_some_and(|(w, _)| w == id);
            let button = button
                .busy(busy)
                .disabled(waiting.is_some() && !busy)
                .build(t)
                .key(format!("connect-{id}"));
            r = r.child(if waiting.is_some() {
                button
            } else {
                button.on_press(move |s: &mut State| state::connect_oauth(s, id))
            });
        }
        r
    });
    let browser = waiting.filter(|(p, _)| browser_signin(p)).map(|(_, code)| {
        col()
            .w_full()
            .gap(space::XS)
            .child(look::hint(
                "Finish signing in in the browser, then come back.",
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

    // Or paste an API key.
    let divider = has_oauth.then(|| {
        row()
            .w_full()
            .gap(space::M)
            .center_y()
            .child(el().grow(1.0).h(1.0).fill(t.c.line).a11y_hidden())
            .child(look::meta("Or use an API key", t).w_fit())
            .child(el().grow(1.0).h(1.0).fill(t.c.line).a11y_hidden())
    });
    let pills = row()
        .gap(space::S)
        .flex_wrap()
        .children(opencode::KEY_ACCOUNTS.iter().map(|&(id, name)| {
            look::choice_with_icon(name, look::provider_icon(id), s.key_provider == id, t)
                .key(format!("key-{id}"))
                .on_press(move |s: &mut State| s.key_provider = id)
        }));
    let name = opencode::key_account_name(s.key_provider);
    let saving = waiting.is_some_and(|(p, _)| !browser_signin(p));
    let can = waiting.is_none() && !s.api_key.text.trim().is_empty();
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
        format!("{name} API key"),
        format!("Paste your {name} API key"),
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
        .w_full()
        .gap(space::M)
        .children(oauth)
        .children(browser)
        .children(divider)
        .child(pills)
        .child(key_row)
        .child(look::meta(
            "The key stays on this computer with the assistant's engine and is never shown again.",
            t,
        ))
        .children(match &s.sign_in {
            SignIn::Failed(e) => Some(look::status(Tone::Bad, false, &icons::CIRCLE_ALERT, e, t)),
            _ => None,
        })
}

/// The browser extension step. The app checks every few seconds while this screen is open, so it
/// ticks itself off once the extension is connected.
fn extension_step(s: &State, t: &Look) -> El {
    let (status, action) = match s.extension {
        Some(true) => (Step::Done, None),
        connected => {
            let add = look::primary("Add the extension")
                .icon(&icons::EXTERNAL_LINK)
                .build(t)
                .on_press_tx(|_: &mut State, tx: &mut Tx| {
                    let _ = tx.open_url(browse::STORE_URL);
                });
            let note = if connected.is_none() {
                "Checking whether it is there"
            } else {
                "Add it from the Chrome Web Store. This step ticks itself off once it is connected."
            };
            (
                Step::ToDo,
                Some(
                    row()
                        .w_full()
                        .gap(space::M)
                        .center_y()
                        .flex_wrap()
                        .child(add)
                        .child(look::hint(note, t).w_fit().shrink()),
                ),
            )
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
            3,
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
        3,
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

fn step(
    n: u8,
    brand: Brand,
    title: &str,
    about: &str,
    status: Step,
    action: Option<El>,
    t: &Look,
) -> El {
    step_with(
        n,
        look::brand_mark(brand, look::BRAND_MARK, t),
        title,
        about,
        status,
        action,
        t,
    )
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

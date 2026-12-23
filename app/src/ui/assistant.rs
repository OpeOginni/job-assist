//! Assistant: ask in plain words. The assistant finds and ranks jobs, checks links, prepares an
//! application or updates the profile, and answers questions about the person's jobs.

use rune::{El, Tx, col, row, text};

use super::icons;
use super::jobs::{busy, employer, job_name, standing};
use super::look::{self, Look, On, READ_W, Tone, space, ty};
use super::notices;
use crate::chat::{self, ChatMessage};
use crate::files;
use crate::opencode;
use crate::state::{Phase, State};
use crate::store::Status;

const STARTERS: &[&str] = &[
    "Find the best 10 jobs for my CV",
    "Find jobs near where I live",
    "Find part-time or remote jobs that fit my CV",
    "Which of my saved jobs fits me best?",
];

pub fn page(s: &State, t: &Look) -> El {
    let conversation = col()
        .key("conversation")
        .role("log")
        .label("Conversation with the assistant")
        .w_full()
        .gap(space::L)
        .pt(space::M)
        .pb(space::L)
        .children(notices(s, t))
        .children(s.chat_messages.is_empty().then(|| empty(s, t)))
        .children(
            s.chat_messages
                .iter()
                .enumerate()
                .map(|(i, m)| message(s, i, m, t)),
        )
        .children(s.chat_busy.then(|| progress(s, t)));
    let column = |e: El| e.w_full().max_w(READ_W).self_center().px(space::XL);

    col()
        .key("assistant")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(header(s, t))
        .child(
            column(col())
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .pb(space::L)
                .gap(space::S)
                .child(look::scroll_area_at_end(
                    "assistant-scroll",
                    conversation,
                    t,
                ))
                .child(composer(s, t)),
        )
}

/// The bar over the conversation. It stays put, so a message that scrolls up fades out under it
/// instead of meeting the window's edge.
fn header(s: &State, t: &Look) -> El {
    let new_chat = (!s.chat_messages.is_empty()).then(|| {
        look::secondary("New chat", On::Canvas)
            .icon(&icons::PLUS)
            .small()
            .build(t)
            .key("new-chat")
            .self_center()
            .on_press(|s: &mut State| s.confirm_new_chat = true)
    });
    look::top_bar("assistant-header")
        .px(space::XL)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.c.line)
        .child(
            look::line("Assistant", ty::SECTION, t.c.ink)
                .role("heading")
                .level(1)
                .grow(1.0),
        )
        .children(new_chat)
}

/// Asks before "New chat", because the conversation on screen is deleted.
fn confirm_new_chat(t: &Look) -> El {
    look::menu(280.0, t)
        .key("confirm-new-chat")
        .role("dialog")
        .label("Start a new chat?")
        .padding(space::L - space::XS)
        .gap(space::XS)
        .anchored("new-chat", rune::Side::Bottom, rune::Align::End, 6.0)
        .modal(true, |s: &mut State| s.confirm_new_chat = false)
        .child(look::words("Start a new chat?", ty::BODY_STRONG, t.c.ink))
        .child(look::meta(
            "This conversation will be deleted. Your jobs and documents stay.",
            t,
        ))
        .child(
            row()
                .w_full()
                .mt(space::M)
                .gap(space::S)
                .justify_end()
                .child(
                    look::secondary("Cancel", On::Sheet)
                        .small()
                        .build(t)
                        .autofocus()
                        .on_press(|s: &mut State| s.confirm_new_chat = false),
                )
                .child(
                    look::primary("New chat")
                        .small()
                        .build(t)
                        .key("confirm-new-chat-go")
                        .on_press(chat::clear),
                ),
        )
}

fn empty(s: &State, t: &Look) -> El {
    let can = chat::ready(s);
    let starters = STARTERS.iter().enumerate().map(|(i, words)| {
        let b = look::secondary(*words, On::Canvas)
            .disabled(!can)
            .build(t)
            .key(format!("starter-{i}"));
        if can {
            b.on_press(move |s: &mut State| chat::send(s, (*words).to_owned()))
        } else {
            b
        }
    });
    let about = match (&s.phase, s.signed_in()) {
        (Phase::Starting, _) => {
            "The assistant is starting up. Once it is ready, ask it anything about your search."
        }
        (Phase::Ready, false) => {
            "Connect an AI account first, then ask it anything about your search."
        }
        _ => {
            "It looks at the employers you name and on Indeed, checks each job against your CV, and brings back the best fits."
        }
    };
    col()
        .key("assistant-empty")
        .w_full()
        .items_center()
        .gap(space::L)
        .child(look::empty_state(
            &icons::MESSAGE_SQUARE,
            "What are you looking for?",
            about,
            None,
            t,
        ))
        .child(
            row()
                .key("starters")
                .w_full()
                .max_w(560.0)
                .self_center()
                .gap(space::S)
                .flex_wrap()
                .justify_center()
                .children(starters),
        )
}

/// A turn in the conversation. The person's words sit in a small bubble on the right; the
/// assistant's are plain text on the canvas, like a chat app. Only what the app ran gets a
/// component of its own: the jobs a search or a link brought back.
fn message(s: &State, i: usize, m: &ChatMessage, t: &Look) -> El {
    if m.role == "user" {
        return col()
            .key(format!("msg-{i}"))
            .role("note")
            .label(format!("You: {}", m.text))
            .max_w(READ_W * 0.75)
            .self_end()
            .px(14.0)
            .py(8.0)
            .radius(14.0)
            .fill(t.c.well)
            .gap(space::S)
            .children((!m.text.is_empty()).then(|| {
                text(m.text.clone())
                    .font(ty::BODY)
                    .color(t.c.ink)
                    .selectable(true)
                    .wrap()
                    .min_w(0.0)
            }))
            .children(documents(s, i, &m.files, t));
    }
    let jobs: Vec<El> = m
        .job_ids
        .iter()
        .filter_map(|id| s.jobs.iter().find(|(job, _)| job.id == *id))
        .map(|(job, score)| job_row(s, job, score.as_ref(), t))
        .collect();
    let missing = m.job_ids.len() - jobs.len();
    let mut rows = Vec::new();
    for (n, r) in jobs.into_iter().enumerate() {
        if n > 0 {
            rows.push(look::rule(t));
        }
        rows.push(r);
    }
    let card = (!rows.is_empty()).then(|| {
        look::sheet(t)
            .key(format!("msg-{i}-jobs"))
            .role("list")
            .label("Jobs")
            .padding(space::XS)
            .gap(0.0)
            .mt(space::XS)
            .children(rows)
    });
    col()
        .key(format!("msg-{i}"))
        .role("article")
        .label("The assistant")
        .w_full()
        .gap(space::S)
        .children((!m.text.trim().is_empty()).then(|| look::body(m.text.clone(), t)))
        .children(documents(s, i, &m.files, t))
        .children(m.notes.iter().map(|n| note(n, t)))
        .children(m.notes.iter().find_map(|n| super::setup_button(n, t)))
        .children((missing > 0).then(|| {
            look::hint(
                if missing == 1 {
                    "One job here has since been deleted."
                } else {
                    "Some jobs here have since been deleted."
                },
                t,
            )
        }))
        .children(card)
}

/// The documents sent with a message or made in answer to it, as cards: a click previews one,
/// and its button puts a copy in the Downloads folder.
fn documents(s: &State, i: usize, names: &[String], t: &Look) -> Option<El> {
    (!names.is_empty()).then(|| {
        row()
            .key(format!("msg-{i}-files"))
            .gap(space::S)
            .flex_wrap()
            .children(names.iter().map(|name| file_card(s, i, name, t)))
    })
}

fn file_card(s: &State, i: usize, name: &str, t: &Look) -> El {
    let here = s.documents.iter().any(|d| d == name);
    let about = if here {
        files::about(&s.paths, name)
    } else {
        "No longer in your documents".into()
    };
    let open = name.to_owned();
    let face = row()
        .key(format!("msg-{i}-file-{name}"))
        .role("button")
        .label(format!("Preview {name}"))
        .focusable(true)
        .focus_ring(2.0, 2.0, t.c.accent)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .padding(space::XS)
        .gap(space::S)
        .center_y()
        .radius(look::radius::CONTROL)
        .hover_fill(t.c.well)
        .child(look::file_tile(name, 36.0, t))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(look::line(name, ty::LABEL, t.c.ink))
                .child(look::line(about, ty::META, t.c.ink_2)),
        );
    let face = if here {
        face.on_press(move |s: &mut State| files::preview(s, &open))
    } else {
        face
    };
    let saved = s.downloaded.contains_key(name);
    let save = name.to_owned();
    let download = here.then(|| {
        look::icon_button(
            if saved {
                &icons::CHECK
            } else {
                &icons::DOWNLOAD
            },
            if saved {
                "Saved to Downloads"
            } else {
                "Save to Downloads"
            },
            look::IconKind::Plain,
            t,
        )
        .key(format!("msg-{i}-save-{name}"))
        .on_press(move |s: &mut State| files::save_to_downloads(s, &save))
    });
    look::file_card(t)
        .w(300.0)
        .pr(space::XS)
        .gap(space::XS)
        .center_y()
        .child(face)
        .children(download)
}

/// Something the app could not do: a small warning and words that wrap, the icon centred on the
/// first line.
fn note(words: &str, t: &Look) -> El {
    // META's line is 18 high and the icon 14: 2 above centres it on the first line.
    let lift = (18.0 - look::ICON_SMALL) / 2.0;
    row()
        .role("note")
        .w_full()
        .gap(6.0)
        .items_start()
        .child(look::glyph(&icons::TRIANGLE_ALERT, look::ICON_SMALL, t.c.caution.fg).mt(lift))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(look::meta(words, t)),
        )
}

fn job_row(
    s: &State,
    job: &crate::store::Job,
    score: Option<&crate::store::Score>,
    t: &Look,
) -> El {
    let id = job.id.clone();
    let (tone, i, words) = standing(s, job, score);
    let scored = score.is_some_and(|sc| sc.error.is_none())
        && job.status == Status::Scored
        && s.run_for(&job.id).is_none();
    let end = if scored {
        let color = if tone == Tone::Quiet {
            t.c.hint
        } else {
            tone.tint(t).fg
        };
        look::line(words, ty::META_STRONG, color)
    } else {
        look::status(tone, busy(s, job), i, &words, t)
    };
    let place = [job.company.as_str(), job.location.as_str()]
        .into_iter()
        .filter(|x| !x.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    look::list_row(false, t)
        .key(format!("chat-job-{}", job.id))
        .role("listitem")
        .label(job_name(job))
        .px(space::M)
        .py(space::S)
        .gap(space::M)
        .center_y()
        .child(look::employer_logo(
            &employer(job),
            s.logo(&job.id),
            28.0,
            t,
        ))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(look::line(job_name(job), ty::BODY_STRONG, t.c.ink))
                .children((!place.is_empty()).then(|| look::line(place, ty::META, t.c.ink_2))),
        )
        .child(end)
        .on_press(move |s: &mut State| s.open_job(&id))
}

/// While a turn runs: the reply as it is written, and what the assistant is doing.
fn progress(s: &State, t: &Look) -> El {
    let words = if s.chat_progress.is_empty() {
        "Thinking…"
    } else {
        s.chat_progress.as_str()
    };
    col()
        .key("chat-progress")
        .w_full()
        .gap(space::S)
        .children((!s.chat_stream.trim().is_empty()).then(|| look::body(s.chat_stream.clone(), t)))
        .child(row().role("status").w_full().child(look::status(
            Tone::Quiet,
            true,
            &icons::CLOCK,
            words,
            t,
        )))
}

/// The composer: the message on top; Attach, the model and Send underneath.
/// While the assistant works there is Stop, and a new message stops what it was doing.
fn composer(s: &State, t: &Look) -> El {
    let written = !s.chat_input.text.trim().is_empty() || !s.chat_files.is_empty();
    let can = chat::connected(s) && written;
    let send = (written || !s.chat_busy).then(|| {
        let b = look::primary("Send")
            .small()
            .disabled(!can)
            .build(t)
            .key("chat-send");
        if can {
            b.on_press(|s: &mut State| chat::send(s, s.chat_input.text.clone()))
        } else {
            b
        }
    });
    let stop = s.chat_busy.then(|| {
        look::stop("Stop")
            .icon(&icons::SQUARE)
            .small()
            .build(t)
            .key("chat-stop")
            .help("Stop what the assistant is doing, so you can ask for something else")
            .on_press(chat::stop)
    });
    let attach = look::secondary("Attach", On::Sheet)
        .icon(&icons::PAPERCLIP)
        .small()
        .busy(s.adding_files)
        .build(t)
        .key("chat-attach");
    let attach = if s.adding_files {
        attach
    } else {
        attach
            .help("Give the assistant a document: a certificate, a reference, a spreadsheet, a picture")
            .on_press_tx(|_: &mut State, tx: &mut Tx| files::pick(tx, true))
    };
    let model = look::secondary(chat::model_name(s), On::Sheet)
        .icon(look::provider_icon(
            s.model.as_ref().map_or("openai", |m| m.provider.as_str()),
        ))
        .icon_end(&icons::CHEVRON_DOWN)
        .small()
        .disabled(s.models.is_empty())
        .build(t)
        .key("model-picker")
        .help("The model the assistant uses for everything it does")
        .on_press(|s: &mut State| s.model_menu = !s.model_menu);
    let waiting = row()
        .key("chat-files")
        .w_full()
        .px(space::XS)
        .gap(space::S)
        .center_y()
        .flex_wrap()
        .children(s.chat_files.iter().map(|name| {
            let drop = name.clone();
            look::secondary(look::short_name(name), On::Sheet)
                .icon(&icons::FILE_TEXT)
                .icon_end(&icons::X)
                .small()
                .build(t)
                .key(format!("chat-file-{name}"))
                .help(format!("Leave {name} out of this message"))
                .on_press(move |s: &mut State| s.chat_files.retain(|n| *n != drop))
        }))
        .children(s.files_note.as_ref().map(|e| note(e, t)));
    let above = (!s.chat_files.is_empty() || s.files_note.is_some()).then_some(waiting);
    let field = look::composer(
        &s.chat_input,
        "Message the assistant",
        "Ask anything, or paste a job link",
        (2, 10),
        |s: &mut State| &mut s.chat_input,
        Box::new(|s: &mut State, _: &mut Tx| {
            if chat::connected(s) {
                chat::send(s, s.chat_input.text.clone());
            }
        }),
        above,
        vec![attach],
        [model].into_iter().chain(stop).chain(send).collect(),
        t,
    );
    col().key("composer").w_full().child(field)
}

/// What floats above the screen: the model menu, the question before a new chat, and a
/// document's preview.
pub fn overlays(s: &State, t: &Look) -> Vec<El> {
    let mut layer: Vec<El> = s.model_menu.then(|| model_menu(s, t)).into_iter().collect();
    if s.confirm_new_chat && !s.chat_messages.is_empty() {
        layer.push(confirm_new_chat(t));
    }
    if let Some(p) = &s.doc_preview {
        preview(s, p, t, &mut layer);
    }
    layer
}

/// A quick look at a document: pictures as they are, spreadsheets as a table, Markdown laid out,
/// and the text of everything else. "Open" shows it in its own program; "Save to Downloads" puts
/// a copy there.
fn preview(s: &State, p: &files::Preview, t: &Look, layer: &mut Vec<El>) {
    use files::PreviewBody;
    let body: El = match &p.body {
        PreviewBody::Loading => {
            look::status(Tone::Quiet, true, &icons::CLOCK, "Reading the file", t)
        }
        PreviewBody::Failed(why) => look::status(Tone::Quiet, false, &icons::CIRCLE_ALERT, why, t),
        PreviewBody::Image(px, w, h) => {
            // Fitted to the panel, never enlarged.
            let scale = (712.0 / *w as f32).min(1.0);
            look::scroll_area(
                "doc-preview-scroll",
                col().w_full().items_center().child(
                    rune::el()
                        .size(*w as f32 * scale, *h as f32 * scale)
                        .pixels(px)
                        .role("img")
                        .label(p.name.clone()),
                ),
                t,
            )
        }
        PreviewBody::Text(words) => look::scroll_area(
            "doc-preview-scroll",
            text(words.clone())
                .font(ty::BODY)
                .color(t.c.ink)
                .selectable(true)
                .wrap()
                .w_full(),
            t,
        ),
        PreviewBody::Markdown(src) => look::scroll_area(
            "doc-preview-scroll",
            rune_kit::Markdown::new(src.clone())
                .selectable(true)
                .build(&t.kit),
            t,
        ),
        PreviewBody::Table(rows) => look::scroll_area("doc-preview-scroll", table(rows, t), t),
    };
    let name = p.name.clone();
    let saved = s.downloaded.get(&p.name);
    let open = name.clone();
    let save = name.clone();
    let footer = row()
        .w_full()
        .gap(space::S)
        .center_y()
        .child(col().grow(1.0).shrink().min_w(0.0).child(match saved {
            Some(to) => look::line(
                format!(
                        "Saved to Downloads as {}",
                        to.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()
                    ),
                ty::META,
                t.c.ink_2,
            ),
            None => look::line(files::about(&s.paths, &p.name), ty::META, t.c.ink_2),
        }))
        .child(
            look::secondary("Open", On::Sheet)
                .icon(&icons::EXTERNAL_LINK)
                .build(t)
                .key("doc-preview-open")
                .on_press(move |s: &mut State| files::open(s, &open)),
        )
        .child(match saved {
            Some(to) => {
                let to = to.clone();
                look::secondary("Show in Downloads", On::Sheet)
                    .icon(&icons::FOLDER_OPEN)
                    .build(t)
                    .key("doc-preview-show")
                    .on_press(move |s: &mut State| {
                        crate::state::reveal(s, to.parent().unwrap_or(&to))
                    })
            }
            None => look::primary("Save to Downloads")
                .icon(&icons::DOWNLOAD)
                .build(t)
                .key("doc-preview-save")
                .on_press(move |s: &mut State| files::save_to_downloads(s, &save)),
        });
    rune_kit::Dialog::new("doc-preview", name)
        .open(true)
        .width(760.0)
        .height(620.0)
        .child(
            col()
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .px(space::M)
                .child(body),
        )
        .footer(footer)
        .on_close(|s: &mut State| s.doc_preview = None)
        .build(&t.kit, layer);
}

/// A spreadsheet's first rows: the first row as headings, each column as wide as the panel
/// allows, long cells cut off.
fn table(rows: &[Vec<String>], t: &Look) -> El {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0).clamp(1, 12);
    let w = (712.0 / cols as f32).max(110.0);
    let mut grid = col().gap(0.0);
    for (n, r) in rows.iter().enumerate() {
        let style = if n == 0 { ty::LABEL_STRONG } else { ty::META };
        if n > 0 {
            grid = grid.child(look::rule(t));
        }
        grid = grid.child(row().py(6.0).children((0..cols).map(|c| {
            col().w(w).px(6.0).child(look::line(
                r.get(c).cloned().unwrap_or_default(),
                style,
                t.c.ink,
            ))
        })));
    }
    grid
}

/// The tallest the model menu's list grows before it scrolls.
const MENU_MAX: f32 = 400.0;
/// From this many models the menu has a search field and a "Recent" group.
const MENU_SEARCH_FROM: usize = 8;

/// The models there are, in a small menu that pops up from the model button: the ones picked
/// lately first, then each provider's under its mark and name, with its accounts to switch
/// between when there are several. A long list gets a search field. A click outside it or Escape
/// closes it.
fn model_menu(s: &State, t: &Look) -> El {
    let long = s.models.len() >= MENU_SEARCH_FROM;
    let query = s.model_search.text.trim().to_lowercase();
    let shown = |m: &opencode::ModelRef, name: &str| {
        query.is_empty()
            || name.to_lowercase().contains(&query)
            || opencode::provider_name(&m.provider)
                .to_lowercase()
                .contains(&query)
    };
    let item = |m: &opencode::ModelRef, name: &str, mark: bool| {
        let pick = m.clone();
        look::menu_item(
            mark.then(|| look::provider_mark(&m.provider, look::ICON_SMALL, t)),
            name,
            s.model.as_ref() == Some(m),
            t,
        )
        .on_press(move |s: &mut State| chat::set_model(s, &pick))
    };

    let mut providers: Vec<&str> = Vec::new();
    for (m, _) in &s.models {
        if !providers.contains(&m.provider.as_str()) {
            providers.push(&m.provider);
        }
    }
    // Rows are 30 high, headings about 24 and account chips 32, with 2 between: past MENU_MAX
    // the list scrolls.
    let mut tall = 0.0;
    let mut list = col().w_full().gap(2.0);

    let recent: Vec<&(opencode::ModelRef, String)> = s
        .recent_models
        .iter()
        .filter_map(|r| s.models.iter().find(|(m, _)| m == r))
        .collect();
    if long && query.is_empty() && !recent.is_empty() {
        list = list.child(look::menu_heading("Recent", t));
        tall += 26.0;
        for (m, name) in recent {
            list = list.child(item(m, name, true).key(format!("recent-{}/{}", m.provider, m.id)));
            tall += look::CONTROL_H_SMALL + 2.0;
        }
    }
    let mut any = false;
    for provider in &providers {
        let models: Vec<_> = s
            .models
            .iter()
            .filter(|(m, name)| m.provider == *provider && shown(m, name))
            .collect();
        if models.is_empty() {
            continue;
        }
        any = true;
        list = list.child(provider_heading(provider, t));
        tall += 26.0;
        let accounts: Vec<_> = s
            .accounts
            .iter()
            .filter(|a| a.provider == *provider)
            .collect();
        if accounts.len() > 1 {
            list = list.child(
                row()
                    .key(format!("accounts-{provider}"))
                    .w_full()
                    .px(space::S)
                    .pb(space::XS)
                    .gap(space::XS)
                    .flex_wrap()
                    .children(accounts.iter().enumerate().map(|(i, a)| {
                        let id = a.id.clone();
                        account_chip(&format!("Account {}", i + 1), a.active, t)
                            .key(format!("account-{}", a.id))
                            .on_press(move |s: &mut State| chat::use_account(s, &id))
                    })),
            );
            tall += 32.0;
        }
        for (m, name) in models {
            list = list.child(item(m, name, false).key(format!("model-{}/{}", m.provider, m.id)));
            tall += look::CONTROL_H_SMALL + 2.0;
        }
    }
    if !any {
        list = list.child(
            look::meta("No model by that name.", t)
                .px(space::S)
                .py(space::S),
        );
    }

    let search = long.then(|| {
        col().key("model-search").w_full().pb(space::XS).child(
            look::input(&s.model_search, "Search models", "Search models", On::Sheet)
                .leading(&icons::SEARCH)
                .build(|s: &mut State| &mut s.model_search, None, t),
        )
    });
    look::menu(272.0, t)
        .key("model-menu")
        .role("menu")
        .label("Model")
        .anchored("model-picker", rune::Side::Top, rune::Align::End, 6.0)
        .modal(true, |s: &mut State| {
            s.model_menu = false;
            s.model_search = rune::TextEdit::default();
        })
        .children(search)
        .child(if tall > MENU_MAX {
            col()
                .w_full()
                .h(MENU_MAX)
                .child(look::scroll_area("model-menu-scroll", list, t))
        } else {
            list
        })
}

/// A provider's group in the model menu: its mark and name.
fn provider_heading(provider: &str, t: &Look) -> El {
    row()
        .role("heading")
        .label(opencode::provider_name(provider).to_owned())
        .px(space::S)
        .pt(space::XS)
        .pb(2.0)
        .gap(6.0)
        .center_y()
        .child(look::provider_mark(provider, look::ICON_SMALL, t))
        .child(look::line(
            opencode::provider_name(provider).to_owned(),
            ty::META_STRONG,
            t.c.hint,
        ))
}

/// One of a provider's accounts in the model menu: the one in use is cobalt.
fn account_chip(label: &str, active: bool, t: &Look) -> El {
    let c = &t.c;
    row()
        .role("radio")
        .label(label.to_owned())
        .checked(active)
        .focusable(true)
        .h(look::CHIP_H)
        .px(10.0)
        .center_y()
        .radius(look::CHIP_H / 2.0)
        .fill(if active { c.accent_tint } else { c.well })
        .hover_fill(if active { c.accent_tint } else { c.well_hover })
        .child(
            text(label.to_owned())
                .font(ty::META_STRONG)
                .color(if active { c.accent } else { c.ink_2 }),
        )
}

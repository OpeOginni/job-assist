//! Assistant: ask in plain words. The assistant finds and ranks jobs, checks links, prepares an
//! application or updates the profile, and answers questions about the person's jobs.

use rune::{El, Tx, col, el, row, text};

use super::icons;
use super::jobs::{busy, employer, job_name, standing};
use super::look::{self, Look, On, READ_W, Tone, space, ty};
use super::notices;
use crate::apply;
use crate::chat::{self, ChatMessage};
use crate::files;
use crate::opencode;
use crate::profile::{Card, CardState, List};
use crate::state::{Phase, ProfileTab, Screen, State};
use crate::store::Status;

const STARTERS: &[&str] = &[
    "Find the best 10 jobs for my CV",
    "Find jobs near where I live",
    "Find part-time or remote jobs that fit my CV",
    "Which of my saved jobs fits me best?",
];

pub fn page(s: &State, t: &Look) -> El {
    let started = !s.chat_messages.is_empty();
    let conversation = col()
        .key("conversation")
        .role("log")
        .label("Conversation with the assistant")
        .w_full()
        .gap(space::L)
        .pt(space::M)
        .pb(space::L)
        // What needs the person comes last, where the conversation is: above it, a longer one
        // would push it out of sight.
        .children(if started { Vec::new() } else { notices(s, t) })
        .children((!started).then(|| empty(s, t)))
        .children(
            s.chat_messages
                .iter()
                .enumerate()
                .map(|(i, m)| message(s, i, m, t)),
        )
        .children(apply_card(s, t))
        .children(if started { notices(s, t) } else { Vec::new() })
        .children(s.chat_busy.then(|| progress(s, t)));
    let column = |e: El| e.w_full().max_w(READ_W).self_center().px(space::XL);

    col()
        .key("assistant")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(header(s, t))
        .child(
            // Its own key, so another chat does not open where this one was scrolled to.
            column(col().key(format!("open-chat-{}", s.chat_id)))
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
        .on_drop_files(
            |s: &mut State, dropped: &[std::path::PathBuf], _: &mut Tx| {
                s.drop_over = None;
                files::add_all(s, dropped.to_vec(), true);
            },
        )
        .on_drop_hover(|s: &mut State, over: bool, _: &mut Tx| {
            s.drop_over = over.then_some(DROP);
        })
        .children(
            (s.drop_over == Some(DROP))
                .then(|| look::drop_here("Drop files to add them to your message", t)),
        )
}

/// The Assistant screen's name as a place to drop files.
const DROP: &str = "assistant";

/// The bar over the conversation, with the open chat's name. It stays put, so a message that scrolls up fades out under it instead of meeting the
/// window's edge.
fn header(s: &State, t: &Look) -> El {
    let name = match s.chat_messages.is_empty() {
        true => "Assistant".to_owned(),
        false => chat::title(s.chat_title.as_deref(), &s.chat_messages),
    };
    look::top_bar("assistant-header", t).child(
        look::bar_column().child(
            look::line(name, ty::SECTION, t.c.ink)
                .key("chat-title")
                .role("heading")
                .level(1)
                .grow(1.0),
        ),
    )
}

/// Asks before a chat is deleted, beside its row in the sidebar.
pub fn confirm_delete_chat(id: &str, t: &Look) -> El {
    let chat = id.to_owned();
    look::menu(280.0, t)
        .key("confirm-delete-chat")
        .role("dialog")
        .label("Delete this chat?")
        .padding(space::L - space::XS)
        .gap(space::XS)
        .anchored(
            format!("chat-{id}"),
            rune::Side::Right,
            rune::Align::Start,
            16.0,
        )
        .modal(true, |s: &mut State| s.deleting_chat = None)
        .child(look::words("Delete this chat?", ty::BODY_STRONG, t.c.ink))
        .child(look::meta("Your jobs and documents stay.", t))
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
                        .on_press(|s: &mut State| s.deleting_chat = None),
                )
                .child(
                    look::primary("Delete")
                        .small()
                        .build(t)
                        .key("confirm-delete-chat-go")
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            tx.instant();
                            chat::delete_chat(s, &chat);
                        }),
                ),
        )
}

fn empty(s: &State, t: &Look) -> El {
    let can = chat::ready(s);
    let starters = STARTERS.iter().enumerate().map(|(i, words)| {
        let r = look::list_row(false, t)
            .key(format!("starter-{i}"))
            .role("button")
            .label(*words)
            .px(space::M)
            .h(40.0)
            .gap(space::M)
            .center_y()
            .child(look::line(*words, ty::BODY, t.c.ink).grow(1.0))
            .child(look::glyph(&icons::ARROW_RIGHT, look::ICON_SMALL, t.c.hint));
        if can {
            r.on_press(move |s: &mut State| chat::send(s, (*words).to_owned()))
        } else {
            r.opacity(0.4).aria_disabled(true)
        }
    });
    let about = match (&s.phase, s.signed_in()) {
        (Phase::Starting, _) => {
            "The assistant is starting up. Once it is ready, ask it anything about your search."
        }
        (Phase::Ready, false) => "Connect an AI account, then ask it anything about your search.",
        _ => {
            "It finds employers near you, reads the jobs on their own sites, and checks each one against your CV."
        }
    };
    col()
        .key("assistant-empty")
        .w_full()
        .items_center()
        .gap(space::L)
        .child(look::empty_state(
            "What are you looking for?",
            about,
            needs_account(s).then(|| connect_button(t)),
            t,
        ))
        .children((!needs_account(s)).then(|| {
            col()
                .key("starters")
                .w_full()
                .max_w(420.0)
                .self_center()
                .gap(2.0)
                .children(starters)
        }))
}

fn needs_account(s: &State) -> bool {
    matches!(s.phase, Phase::Ready) && !s.signed_in()
}

fn connect_button(t: &Look) -> El {
    look::primary("Connect an AI account")
        .icon(&icons::LOG_IN)
        .build(t)
        .key("chat-connect")
        .on_press(|s: &mut State| s.setup_open = true)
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
        .children(copy(s, i, m, t))
        .children(m.notes.iter().map(|n| note(n, t)))
        .children(way_on(s, i, m, t))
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
        .children(m.profile.as_ref().and_then(|c| profile_card(s, i, c, t)))
        .children(remembered(s, i, m, t))
}

/// From this many characters a reply is worth copying: a draft, an answer to practise.
const COPY_FROM: usize = 200;

fn copy(s: &State, i: usize, m: &ChatMessage, t: &Look) -> Option<El> {
    let words = m.text.trim().to_owned();
    if words.chars().count() < COPY_FROM {
        return None;
    }
    let copied = s.chat_copied == Some(i);
    let (icon, label) = if copied {
        (&icons::CHECK, "Copied")
    } else {
        (&icons::COPY, "Copy")
    };
    Some(
        look::secondary(label, On::Canvas)
            .icon(icon)
            .small()
            .build(t)
            .key(format!("msg-{i}-copy"))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                tx.copy(words.clone());
                s.chat_copied = Some(i);
            }),
    )
}

/// After a turn that went wrong or was stopped: the button that fixes it, and "Try again" while
/// nothing has been said since.
fn way_on(s: &State, i: usize, m: &ChatMessage, t: &Look) -> Option<El> {
    let setup = m.notes.iter().find_map(|n| super::setup_button(n, t));
    let again = (m.again && i + 1 == s.chat_messages.len() && chat::ready(s)).then(|| {
        look::secondary("Try again", On::Canvas)
            .icon(&icons::REFRESH_CW)
            .small()
            .build(t)
            .key("chat-again")
            .on_press(chat::try_again)
    });
    (setup.is_some() || again.is_some()).then(|| {
        row()
            .gap(space::S)
            .flex_wrap()
            .children(setup)
            .children(again)
    })
}

/// The facts a turn kept with the person's answers, each with a way to take it out again. What
/// they have changed or deleted since shows as it is now.
fn remembered(s: &State, i: usize, m: &ChatMessage, t: &Look) -> Option<El> {
    if m.remembered.is_empty() {
        return None;
    }
    let kept: Vec<_> = m
        .remembered
        .iter()
        .filter_map(|r| {
            s.answers
                .iter()
                .find(|a| a.id == r.id && a.question == r.question)
        })
        .collect();
    if kept.is_empty() {
        return Some(
            row()
                .w_full()
                .child(look::hint("Taken out of your saved answers.", t)),
        );
    }
    let mut rows = col().w_full();
    for (n, a) in kept.into_iter().enumerate() {
        if n > 0 {
            rows = rows.child(look::rule(t));
        }
        let id = a.id.clone();
        rows = rows.child(
            row()
                .w_full()
                .py(space::S)
                .gap(space::M)
                .items_start()
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(1.0)
                        .child(look::meta(a.question.clone(), t))
                        .child(look::body(a.answer.clone(), t)),
                )
                .child(
                    look::icon_button(
                        &icons::TRASH_2,
                        "Take this out of my answers",
                        look::IconKind::Danger,
                        t,
                    )
                    .key(format!("msg-{i}-forget-{}", a.id))
                    .on_press(move |s: &mut State| chat::forget(s, &id)),
                ),
        );
    }
    Some(
        look::sheet(t)
            .key(format!("msg-{i}-remembered"))
            .role("group")
            .label("Saved to your answers")
            .padding(space::L - space::XS)
            .gap(space::S)
            .mt(space::XS)
            .child(
                row()
                    .gap(space::S)
                    .center_y()
                    .child(look::glyph(&icons::CIRCLE_CHECK, look::ICON, t.c.good.fg))
                    .child(look::line(
                        "Saved to your answers",
                        ty::BODY_STRONG,
                        t.c.ink,
                    )),
            )
            .child(rows)
            .child(
                look::secondary("See all my answers", On::Sheet)
                    .small()
                    .build(t)
                    .on_press(|s: &mut State| {
                        s.screen = Screen::Profile;
                        s.profile_tab = ProfileTab::Answers;
                    }),
            ),
    )
}

/// A change to the profile under a message. Suggested, its entries can be unticked before they
/// are added; made, it can be undone.
fn profile_card(s: &State, i: usize, card: &Card, t: &Look) -> Option<El> {
    let items = &card.change.items;
    let asked = card.state == CardState::Asked;
    if card.state == CardState::Declined || card.change.is_empty() {
        return None;
    }
    // A suggestion leaves out what the lists have had added since.
    let shown: Vec<usize> = if asked {
        items
            .iter()
            .enumerate()
            .filter(|(_, x)| has(s, x.list, &x.value) == x.remove)
            .map(|(n, _)| n)
            .collect()
    } else {
        (0..items.len()).collect()
    };
    if shown.is_empty() && card.change.level.is_none() {
        return None;
    }
    let ticked = shown.iter().filter(|n| !card.off.contains(n)).count();
    let all = |remove: bool| items.iter().all(|x| x.remove == remove) && !items.is_empty();
    let title = match (card.state, all(false), all(true)) {
        (CardState::Asked, true, _) => "Add these to your profile?",
        (CardState::Asked, _, true) => "Take these out of your profile?",
        (CardState::Asked, ..) => "Change your profile?",
        (CardState::Undone, ..) => "Undone",
        (_, true, _) => "Added to your profile",
        (_, _, true) => "Taken out of your profile",
        _ => "Your profile is changed",
    };
    let mark = match card.state {
        CardState::Asked => look::glyph(&icons::USER_ROUND, look::ICON, t.c.accent),
        CardState::Undone => look::glyph(&icons::REFRESH_CW, look::ICON, t.c.hint),
        _ => look::glyph(&icons::CIRCLE_CHECK, look::ICON, t.c.good.fg),
    };
    // One line a list; what goes out has a line of its own when both happen.
    let mixed = !all(true) && !all(false);
    let mut groups = Vec::new();
    for list in List::ALL {
        for remove in [false, true] {
            let mine: Vec<usize> = shown
                .iter()
                .copied()
                .filter(|&n| items[n].list == list && items[n].remove == remove)
                .collect();
            if mine.is_empty() {
                continue;
            }
            let name = match (mixed, remove, asked) {
                (false, ..) => list.name().to_owned(),
                (_, false, true) => format!("Add to {}", list.name()),
                (_, true, true) => format!("Take out of {}", list.name()),
                (_, false, false) => format!("Added to {}", list.name()),
                (_, true, false) => format!("Taken out of {}", list.name()),
            };
            let entries = mine.into_iter().map(|n| {
                let label = list.label(&items[n].value);
                if asked {
                    look::pick(&label, !card.off.contains(&n), t)
                        .key(format!("msg-{i}-pick-{n}"))
                        .on_press(move |s: &mut State| chat::toggle_suggested(s, i, n))
                } else {
                    look::tag(&label, false, None, t)
                }
            });
            groups.push(group(
                name,
                row().w_full().gap(6.0).flex_wrap().children(entries),
                t,
            ));
        }
    }
    if let Some(level) = &card.change.level {
        let words = match level.as_str() {
            "junior" => "Starting out",
            "mid" => "Some experience",
            "senior" => "Experienced",
            _ => "Any level",
        };
        groups.push(group(
            "Level".into(),
            row().child(look::tag(words, false, None, t)),
            t,
        ));
    }
    let actions = match card.state {
        CardState::Asked => {
            let some = ticked > 0 || card.change.level.is_some();
            let go = look::primary(match (all(true), all(false)) {
                (true, _) => format!("Take out {ticked}"),
                (_, true) => format!("Add {ticked}"),
                _ => "Change it".to_owned(),
            })
            .small()
            .disabled(!some)
            .build(t)
            .key(format!("msg-{i}-accept"));
            row()
                .gap(space::S)
                .child(if some {
                    go.on_press(move |s: &mut State| chat::accept_suggested(s, i))
                } else {
                    go
                })
                .child(
                    look::secondary("No thanks", On::Sheet)
                        .small()
                        .build(t)
                        .key(format!("msg-{i}-decline"))
                        .on_press(move |s: &mut State| chat::decline_suggested(s, i)),
                )
        }
        CardState::Undone => {
            return Some(
                row()
                    .w_full()
                    .child(look::hint("Undone. Your profile is as it was.", t)),
            );
        }
        _ => row()
            .gap(space::S)
            .child(
                look::secondary("Undo", On::Sheet)
                    .small()
                    .build(t)
                    .key(format!("msg-{i}-undo"))
                    .on_press(move |s: &mut State| chat::undo_change(s, i)),
            )
            .child(
                look::secondary("See my profile", On::Sheet)
                    .small()
                    .build(t)
                    .on_press(|s: &mut State| {
                        s.screen = Screen::Profile;
                        s.profile_tab = ProfileTab::Search;
                    }),
            ),
    };
    Some(
        look::sheet(t)
            .key(format!("msg-{i}-profile"))
            .role("group")
            .label(title)
            .padding(space::L - space::XS)
            .gap(space::M)
            .mt(space::XS)
            .child(row().gap(space::S).center_y().child(mark).child(look::line(
                title,
                ty::BODY_STRONG,
                t.c.ink,
            )))
            .children(groups)
            .child(actions),
    )
}

fn group(name: String, entries: El, t: &Look) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(look::line(name, ty::META, t.c.ink_2))
        .child(entries)
}

/// Whether a Profile list, as it was last saved, holds this.
fn has(s: &State, list: List, value: &str) -> bool {
    let saved = |text: &str| crate::store::split_list(text);
    let kept = match list {
        List::Roles => saved(&s.saved.roles),
        List::OtherTitles => saved(&s.saved.other_titles),
        List::Locations => saved(&s.saved.locations),
        List::Avoid => saved(&s.saved.avoid),
        List::Companies => saved(&s.saved.companies),
        List::Sites => s.sites.clone(),
    };
    list.find(&kept, value).is_some()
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
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .padding(space::XS)
        .gap(space::S)
        .center_y()
        .radius(look::radius::CONTROL)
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
        face.role("button")
            .label(format!("Preview {name}"))
            .focusable(true)
            .focus_ring(2.0, 2.0, t.c.accent)
            .hover_fill(t.c.well)
            .on_press(move |s: &mut State| files::preview(s, &open))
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
    let card = look::file_card(t);
    // A file that is gone cannot be opened, so its card does not look as if it could.
    let card = if here { card } else { card.opacity(0.55) };
    card.w(300.0)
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

/// The jobs the assistant offers to apply to: which, for whom and where each goes, and the button
/// that starts them. Once pressed, where each one stands; a click opens the job, where its site is
/// confirmed and its form reviewed.
fn apply_card(s: &State, t: &Look) -> Option<El> {
    let offer = s.chat_apply.as_ref()?;
    let find = |id: &String| s.jobs.iter().find(|(job, _)| job.id == *id);
    let jobs: Vec<_> = offer.job_ids.iter().filter_map(find).collect();
    // One deleted since: the list is no longer the one offered.
    if jobs.is_empty() || (!offer.started && jobs.len() != offer.job_ids.len()) {
        return None;
    }
    let n = jobs.len();
    let automatic = jobs.iter().any(|(j, _)| apply::submits_automatically(s, j));
    let mut rows = col().w_full();
    for (i, (job, score)) in jobs.into_iter().enumerate() {
        if i > 0 {
            rows = rows.child(look::rule(t));
        }
        rows = rows.child(if offer.started {
            job_row(s, job, score.as_ref(), t)
        } else {
            col()
                .key(format!("apply-job-{}", job.id))
                .role("listitem")
                .w_full()
                .py(space::S)
                .gap(2.0)
                .child(look::words(job_name(job), ty::BODY_STRONG, t.c.ink))
                .child(look::meta(employer(job), t))
                .child(look::meta(
                    format!("Goes to: {}", chat::destination(job)),
                    t,
                ))
                // Its form may already have gone once.
                .children(
                    (s.auto_submit && !apply::submits_automatically(s, job))
                        .then(|| look::meta("You review this one before it is sent.", t)),
                )
        });
    }
    let (title, about) = match (offer.started, automatic) {
        (false, true) => (
            "Automatic submission is on",
            "Check each site before you approve it. The assistant can then fill and send the form without another review.",
        ),
        (false, false) => (
            "Review before sending",
            "You'll confirm each site before the assistant fills the form, then review it before sending.",
        ),
        (true, _) => (
            "Applications",
            "Open each job that says \"Confirm site\" to check where it goes and carry on.",
        ),
    };
    let go = (!offer.started).then(|| {
        let (ids, setting) = (offer.job_ids.clone(), s.auto_submit);
        let label = if n == 1 {
            "Find application form".into()
        } else {
            format!("Find {n} application forms")
        };
        let b = look::primary(label)
            .small()
            .build(t)
            .key("apply-listed")
            .on_press(move |s: &mut State| chat::apply_to_listed(s, &ids, setting));
        let no = look::secondary("Not now", On::Sheet)
            .small()
            .build(t)
            .key("apply-not-now")
            .on_press(|s: &mut State| s.chat_apply = None);
        row().gap(space::S).flex_wrap().child(b).child(no)
    });
    Some(
        look::sheet(t)
            .key("chat-apply")
            .role("group")
            .label(title)
            .padding(space::L - space::XS)
            .gap(space::S)
            .child(look::words(title, ty::BODY_STRONG, t.c.ink))
            .child(look::meta(about, t))
            .child(rows)
            .children(go),
    )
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
        .children(steps(s, t))
        // While a question waits under it, the question says what is going on.
        .children(s.chat_question().is_none().then(|| {
            row().role("status").w_full().child(look::status(
                Tone::Quiet,
                true,
                &icons::CLOCK,
                words,
                t,
            ))
        }))
}

/// What a search has finished so far, a line each; what it is doing now comes under them.
fn steps(s: &State, t: &Look) -> Option<El> {
    let (_, done) = s.chat_steps.split_last()?;
    (!done.is_empty()).then(|| {
        col()
            .key("chat-steps")
            .w_full()
            .gap(space::S)
            .children(done.iter().map(|step| {
                look::with_icon(
                    &icons::CHECK,
                    chat::step_done(step),
                    ty::META,
                    t.c.ink_2,
                    t.c.good.fg,
                )
            }))
    })
}

/// The composer: the message on top; Attach, the model and Send underneath.
/// While the assistant works there is Stop, and a new message stops what it was doing.
fn composer(s: &State, t: &Look) -> El {
    let stop = s.chat_busy.then(|| {
        look::stop("Stop")
            .icon(&icons::SQUARE)
            .small()
            .build(t)
            .key("chat-stop")
            .help("Stop what the assistant is doing, so you can ask for something else")
            .on_press(chat::stop)
    });
    // A question takes the composer's place. What was being typed waits, and comes back.
    if let Some(q) = s.chat_question() {
        let ask = super::question(q, Some(stop.unwrap_or_else(rune::el)), t);
        return col().key("composer").w_full().child(ask);
    }
    let written = !s.chat_input.text.trim().is_empty() || !s.chat_files.is_empty();
    // Files still being read would be left out of the message.
    let reading = files::attaching(s);
    let can = chat::connected(s) && written && reading.is_empty();
    let send = (written || !s.chat_busy).then(|| {
        let b = look::primary("Send")
            .small()
            .disabled(!can)
            .build(t)
            .key("chat-send");
        let b = if s.chat_busy {
            b.help("Stops what it is doing and sends this instead")
        } else {
            b
        };
        if can {
            b.on_press(|s: &mut State| chat::send(s, s.chat_input.text.clone()))
        } else {
            b
        }
    });
    let attach = look::secondary("Attach", On::Sheet)
        .icon(&icons::PAPERCLIP)
        .small()
        .build(t)
        .key("chat-attach");
    let attach = attach
        .help("Give the assistant a document: a certificate, a reference, a spreadsheet, a picture")
        .on_press(|_: &mut State, tx: &mut Tx| files::pick(tx, true));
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
            let remove = look::tag_remove(name, t)
                .key(format!("chat-file-{name}"))
                .on_press(move |s: &mut State| s.chat_files.retain(|n| *n != drop));
            look::file_chip(name, remove, t)
        }))
        .children(reading.iter().enumerate().map(|(n, name)| {
            let busy =
                el().size(20.0, 20.0)
                    .center()
                    .child(look::spinner(look::ICON_SMALL, t.c.ink_2, t));
            look::file_chip(name, busy, t)
                .key(format!("reading-{n}"))
                .role("status")
                .label(format!("Reading {name}"))
        }))
        .children(s.files_note.as_ref().map(|e| note(e, t)));
    let account = (needs_account(s) && !s.chat_messages.is_empty()).then(|| {
        row()
            .w_full()
            .px(space::XS)
            .gap(space::M)
            .center_y()
            .child(look::line("No AI account is connected.", ty::BODY, t.c.ink_2).grow(1.0))
            .child(connect_button(t).self_center())
    });
    let files = !s.chat_files.is_empty() || !reading.is_empty() || s.files_note.is_some();
    let above = (files || account.is_some()).then(|| {
        col()
            .w_full()
            .gap(space::S)
            .children(account)
            .children(files.then_some(waiting))
    });
    let field = look::composer(
        &s.chat_input,
        "Message the assistant",
        "Ask anything, or paste a job link",
        (2, 10),
        |s: &mut State| &mut s.chat_input,
        Box::new(|s: &mut State, _: &mut Tx| {
            if chat::connected(s) && files::attaching(s).is_empty() {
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

/// What floats above the screen: the menu of models and a document's preview.
pub fn overlays(s: &State, t: &Look) -> Vec<El> {
    let mut layer: Vec<El> = s.model_menu.then(|| model_menu(s, t)).into_iter().collect();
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
        PreviewBody::Pages(pages, all) => {
            let more = all - pages.len();
            look::scroll_area(
                "doc-preview-scroll",
                col()
                    .w_full()
                    .gap(space::M)
                    .children(pages.iter().enumerate().map(|(n, (px, _, _))| {
                        // A hairline frame, so a white page reads on a white panel.
                        col().w_full().padding(1.0).fill(t.c.line_strong).child(
                            el().role("img")
                                .label(format!("{}, page {} of {all}", p.name, n + 1))
                                .w_full()
                                .pixels(px),
                        )
                    }))
                    .children((more > 0).then(|| {
                        look::hint(
                            format!("{more} more pages. Open the file to see them all."),
                            t,
                        )
                    })),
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

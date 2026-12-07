//! Assistant: ask in plain words. The assistant finds and ranks jobs, checks links, prepares an
//! application or updates the profile, and answers questions about the person's jobs.

use rune::{El, Tx, col, row, text};

use super::icons;
use super::jobs::{busy, employer, job_name, score_chip, standing};
use super::look::{self, Look, On, READ_W, Tone, space, ty};
use super::notices;
use crate::chat::{self, ChatMessage};
use crate::state::{Phase, State};

const STARTERS: &[&str] = &["Find the best 10 jobs for my CV", "Find remote roles in London", "Look for jobs at Monzo, Wise or Stripe", "Which of my saved jobs fits me best?"];

fn ready(s: &State) -> bool {
    matches!(s.phase, Phase::Ready) && s.signed_in && !s.chat_busy
}

pub fn page(s: &State, t: &Look) -> El {
    // Once the chat has started, the conversation needs the room: the title goes.
    let header = s.chat_messages.is_empty().then(|| {
        look::page_header("Assistant", "Ask in plain words to find jobs by keywords, location, role or company, check links, or talk through your search.", None, t)
    });

    let conversation = col()
        .key("conversation")
        .role("log")
        .label("Conversation with the assistant")
        .w_full()
        .gap(space::L)
        .pb(space::L)
        .children(notices(s, t))
        .children(s.chat_messages.is_empty().then(|| empty(s, t)))
        .children(s.chat_messages.iter().enumerate().map(|(i, m)| message(s, i, m, t)))
        .children(s.chat_busy.then(|| progress(s, t)));

    col()
        .key("assistant")
        .w_full()
        .max_w(READ_W)
        .self_center()
        .h_full()
        .min_h(0.0)
        .px(space::XL)
        .pt(if header.is_some() { space::L + space::S } else { space::S })
        .pb(space::L)
        .gap(space::L)
        .children(header)
        .child(look::scroll_area_at_end("assistant-scroll", conversation, t))
        .child(composer(s, t))
}

fn empty(s: &State, t: &Look) -> El {
    let can = ready(s);
    let starters = STARTERS.iter().enumerate().map(|(i, words)| {
        let b = look::secondary(*words, On::Canvas).disabled(!can).build(t).key(format!("starter-{i}"));
        if can { b.on_press(move |s: &mut State| chat::send(s, (*words).to_owned())) } else { b }
    });
    let about = match (&s.phase, s.signed_in) {
        (Phase::Starting, _) => "The assistant is starting up. Once it is ready, ask it anything about your search.",
        (Phase::Ready, false) => "Sign in with ChatGPT first, then ask it anything about your search.",
        _ => "It looks on the boards of the employers you name and the job sites you ticked, checks each new job against your CV, and brings back the best fits.",
    };
    col()
        .key("assistant-empty")
        .w_full()
        .items_center()
        .gap(space::L)
        .child(look::empty_state(&icons::MESSAGE_SQUARE, "What are you looking for?", about, None, t))
        .child(row().key("starters").w_full().max_w(560.0).self_center().gap(space::S).flex_wrap().justify_center().children(starters))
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
            .child(text(m.text.clone()).font(ty::BODY).color(t.c.ink).wrap().min_w(0.0));
    }
    let jobs: Vec<El> = m.job_ids.iter().filter_map(|id| s.jobs.iter().find(|(job, _)| job.id == *id)).map(|(job, score)| job_row(s, job, score.as_ref(), t)).collect();
    let missing = m.job_ids.len() - jobs.len();
    let mut rows = Vec::new();
    for (n, r) in jobs.into_iter().enumerate() {
        if n > 0 {
            rows.push(look::rule(t));
        }
        rows.push(r);
    }
    let card = (!rows.is_empty()).then(|| look::sheet(t).key(format!("msg-{i}-jobs")).role("list").label("Jobs").padding(space::XS).gap(0.0).mt(space::XS).children(rows));
    col()
        .key(format!("msg-{i}"))
        .role("article")
        .label("The assistant")
        .w_full()
        .gap(space::S)
        .children((!m.text.trim().is_empty()).then(|| look::body(m.text.clone(), t)))
        .children(m.notes.iter().map(|n| look::with_icon(&icons::TRIANGLE_ALERT, n.clone(), ty::META, t.c.ink_2, t.c.caution.fg).w_full().items_start()))
        .children((missing > 0).then(|| look::hint(if missing == 1 { "One job here has since been deleted." } else { "Some jobs here have since been deleted." }, t)))
        .children(card)
}

fn job_row(s: &State, job: &crate::store::Job, score: Option<&crate::store::Score>, t: &Look) -> El {
    let id = job.id.clone();
    let (tone, i, words) = standing(s, job, score);
    let scored = score.filter(|sc| sc.error.is_none() && job.status != "new" && job.status != "found" && s.run_for(&job.id).is_none() && sc.score > 0.0);
    let end = match scored {
        Some(sc) => score_chip(sc, t),
        None => look::status(tone, busy(s, job), i, &words, t),
    };
    let place = [job.company.as_str(), job.location.as_str()].into_iter().filter(|x| !x.trim().is_empty()).collect::<Vec<_>>().join(" · ");
    look::list_row(false, t)
        .key(format!("chat-job-{}", job.id))
        .role("listitem")
        .label(job_name(job))
        .px(space::M)
        .py(space::S)
        .gap(space::M)
        .center_y()
        .child(look::employer_tile(&employer(job), 28.0, t))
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

fn progress(s: &State, t: &Look) -> El {
    let words = if s.chat_progress.is_empty() { "Thinking…" } else { s.chat_progress.as_str() };
    row().key("chat-progress").role("status").w_full().child(look::status(Tone::Quiet, true, &icons::CLOCK, words, t))
}

fn composer(s: &State, t: &Look) -> El {
    let can = ready(s) && !s.chat_input.text.trim().is_empty();
    let send = look::primary("Send").icon(&icons::SEND).disabled(!can).build(t).key("chat-send");
    let send = if can { send.on_press(|s: &mut State| chat::send(s, s.chat_input.text.clone())) } else { send };
    // Starting over sits beside the composer, so it needs no header of its own.
    let new_chat = (!s.chat_messages.is_empty()).then(|| {
        let b = look::secondary("New chat", On::Canvas).icon(&icons::PLUS).disabled(s.chat_busy).build(t).key("new-chat");
        if s.chat_busy { b } else { b.on_press(|s: &mut State| chat::clear(s)) }
    });
    row()
        .key("composer")
        .w_full()
        .gap(space::S)
        .center_y()
        .child(
            col().key("chat-input").grow(1.0).shrink().min_w(0.0).child(
                look::input(&s.chat_input, "Message the assistant", "Ask e.g. \"Find the best 10 remote SQL jobs in London\" or paste a link…", On::Canvas).build(
                    |s: &mut State| &mut s.chat_input,
                    Some(Box::new(|s: &mut State, _: &mut Tx| {
                        if ready(s) {
                            chat::send(s, s.chat_input.text.clone());
                        }
                    })),
                    t,
                ),
            ),
        )
        .child(send)
        .children(new_chat)
}

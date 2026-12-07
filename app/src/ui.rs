//! What the person sees. Views are plain functions of the state.

use rune::{Cx, El, ScrollSpec, Tx, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Callout, Field, Kit, SegmentedControl, Spinner, TextArea, TextInput};

use crate::paths::APP_NAME;
use crate::state::{self, Phase, Question, SignIn, State};
use crate::store::{Job, Score};

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let k = Kit::neutral(cx.system_dark());
    let layer = Vec::new();

    let tabs = SegmentedControl::new(&["Jobs", "Profile"], Some(s.tab)).on_pick(|s: &mut State, i, _: &mut Tx| s.tab = i).build(&k);
    let header = row()
        .w_full()
        .center_y()
        .gap(16.0)
        .child(text(APP_NAME).font(k.ty.body_medium).color(k.c.text_base))
        .child(tabs);

    let body = match s.tab {
        0 => jobs(s, &k),
        _ => profile(s, &k),
    };

    let page = col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(20.0)
        .gap(16.0)
        .fill(k.c.bg_base)
        .child(header)
        .children(status(s, &k))
        .children(s.error.as_ref().map(|e| Callout::danger().title(e.clone()).on_close(|s: &mut State| s.error = None).closable().build(&k)))
        .children(s.questions.iter().map(|q| question(q, &k)))
        .child(body);
    rune_kit::root(page, layer)
}

/// Startup and sign-in state, shown only when there is something to do or wait for.
fn status(s: &State, k: &Kit) -> Option<El> {
    match (&s.phase, s.signed_in) {
        (Phase::Starting, _) => Some(row().gap(8.0).center_y().child(Spinner::new().build(k)).child(muted("Starting the assistant…", k))),
        (Phase::Failed(e), _) => Some(Callout::danger().title("The assistant could not start").description(e.clone()).build(k)),
        (Phase::Ready, true) => None,
        (Phase::Ready, false) => {
            let (label, variant) = match s.sign_in {
                SignIn::Waiting => ("Waiting for you to sign in in your browser…", ButtonVariant::Loading),
                _ => ("Sign in with ChatGPT", ButtonVariant::Submit),
            };
            let description = match &s.sign_in {
                SignIn::Failed(e) => e.clone(),
                _ => "The assistant uses your ChatGPT subscription. Signing in opens your browser.".to_owned(),
            };
            Some(
                Callout::info()
                    .title("Sign in to get started")
                    .description(description)
                    .action(Button::new(label).variant(variant).on_press(|s: &mut State| state::sign_in(s)).build(k))
                    .build(k),
            )
        }
    }
}

fn muted(content: impl Into<String>, k: &Kit) -> El {
    text(content.into()).font(k.ty.small).color(k.c.text_muted)
}

fn paragraph(content: impl Into<String>, k: &Kit) -> El {
    text(content.into()).font(k.ty.body).color(k.c.text_base).w_full()
}

fn heading(content: impl Into<String>, k: &Kit) -> El {
    text(content.into()).font(k.ty.body_medium).color(k.c.text_base)
}

// ---- Questions --------------------------------------------------------------------------------

fn question(q: &Question, k: &Kit) -> El {
    let form = q.form.clone();
    let fields = q.fields.iter().enumerate().map(|(i, field)| {
        let (form_edit, form_submit) = (q.form.clone(), q.form.clone());
        let options = field.options.iter().map(|option| {
            let (form, option_text) = (q.form.clone(), option.clone());
            Button::new(option.clone())
                .variant(if field.answer.text == *option { ButtonVariant::Contrast } else { ButtonVariant::Outline })
                .on_press(move |s: &mut State| {
                    if let Some(field) = s.questions.iter_mut().find(|q| q.form == form).and_then(|q| q.fields.get_mut(i)) {
                        field.answer = rune::TextEdit::new(&option_text);
                    }
                })
                .build(k)
        });
        col()
            .key(format!("q-{}-{i}", q.form))
            .w_full()
            .gap(8.0)
            .child(paragraph(field.title.clone(), k))
            .child(row().w_full().gap(8.0).flex_wrap().children(options))
            .child(
                TextInput::new(&field.answer)
                    .width(None)
                    .placeholder("Type your answer")
                    .on_edit(move |s: &mut State| {
                        let q = s.questions.iter_mut().find(|q| q.form == form_edit).expect("question is on screen");
                        &mut q.fields[i].answer
                    })
                    .on_submit(move |s: &mut State, _: &mut Tx| state::answer_question(s, &form_submit))
                    .build(k),
            )
    });
    Callout::neutral()
        .title("The assistant has a question")
        .children(fields)
        .action(Button::new("Send answer").variant(ButtonVariant::Submit).on_press(move |s: &mut State| state::answer_question(s, &form)).build(k))
        .build(k)
}

// ---- Jobs -------------------------------------------------------------------------------------

fn jobs(s: &State, k: &Kit) -> El {
    let ready = matches!(s.phase, Phase::Ready) && s.signed_in;
    let add = row()
        .w_full()
        .gap(8.0)
        .child(
            col().key("job-url").grow(1.0).min_w(0.0).child(
                TextInput::new(&s.url)
                    .width(None)
                    .label("Job link")
                    .placeholder("Paste a link to a job posting")
                    .on_edit(|s: &mut State| &mut s.url)
                    .on_submit(|s: &mut State, _: &mut Tx| state::add_job(s))
                    .build(k),
            ),
        )
        .child(Button::new("Check this job").variant(ButtonVariant::Submit).on_press(|s: &mut State| state::add_job(s)).build(k));

    let hint = if !s.has_cv() {
        Some(Callout::warning().title("Add your CV first").description("Open Profile and paste your CV, so jobs can be scored against it.").build(k))
    } else if !ready {
        None
    } else if s.jobs.is_empty() {
        Some(muted("Paste a job link above. The assistant reads the posting and scores it against your CV.", k))
    } else {
        None
    };

    let list = col()
        .key("job-list")
        .w(340.0)
        .h_full()
        .min_h(0.0)
        .gap(6.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .children(s.jobs.iter().map(|(job, score)| job_row(s, job, score.as_ref(), k)));

    let detail = s
        .selected
        .as_ref()
        .and_then(|id| s.jobs.iter().find(|(job, _)| &job.id == id))
        .map(|(job, score)| job_detail(s, job, score.as_ref(), k));

    col().w_full().grow(1.0).min_h(0.0).gap(12.0).child(add).children(hint).child(
        row().w_full().grow(1.0).min_h(0.0).gap(16.0).child(list).child(col().grow(1.0).h_full().min_h(0.0).children(detail)),
    )
}

fn job_name(job: &Job) -> String {
    if job.title.is_empty() { job.url.clone() } else { job.title.clone() }
}

fn job_row(s: &State, job: &Job, score: Option<&Score>, k: &Kit) -> El {
    let id = job.id.clone();
    let selected = s.selected.as_deref() == Some(job.id.as_str());
    let state_line = match (s.run_for(&job.id), score) {
        (Some(run), _) => row().gap(6.0).center_y().child(Spinner::new().size(12.0).build(k)).child(muted(format!("{}…", run.status), k)),
        (None, Some(score)) if score.error.is_none() && job.status == "scored" => score_badge(score, k),
        (None, _) => muted(status_words(&job.status), k),
    };
    col()
        .key(format!("job-{}", job.id))
        .role("button")
        .label(job_name(job))
        .focusable(true)
        .w_full()
        .padding(12.0)
        .gap(6.0)
        .radius(8.0)
        .fill(if selected { k.c.layer_02 } else { k.c.layer_01 })
        .hover_fill(k.c.layer_02)
        .child(text(job_name(job)).font(k.ty.body_medium).color(k.c.text_base).w_full().truncate())
        .children((!job.company.is_empty()).then(|| muted(job.company.clone(), k)))
        .child(state_line)
        .on_press(move |s: &mut State| s.selected = Some(id.clone()))
}

fn status_words(status: &str) -> &'static str {
    match status {
        "new" => "Not checked yet",
        "scored" => "Checked",
        "unreadable" => "Could not read this posting",
        "failed" => "Something went wrong",
        _ => "",
    }
}

fn score_badge(score: &Score, k: &Kit) -> El {
    let variant = match score.score {
        x if x >= 4.0 => BadgeVariant::Success,
        x if x >= 3.0 => BadgeVariant::Warning,
        _ => BadgeVariant::Neutral,
    };
    Badge::new(format!("{:.1}  {}", score.score, score.band())).variant(variant).build(k)
}

fn job_detail(s: &State, job: &Job, score: Option<&Score>, k: &Kit) -> El {
    let (id, url) = (job.id.clone(), job.url.clone());
    let running = s.run_for(&job.id);
    let mut body = col().key(format!("detail-{}", job.id)).w_full().h_full().min_h(0.0).gap(14.0).scroll(ScrollSpec { stick_bottom: false });

    body = body.child(text(job_name(job)).font(k.ty.body_medium).color(k.c.text_base).w_full());
    let place: Vec<&str> = [job.company.as_str(), job.location.as_str()].into_iter().filter(|x| !x.is_empty()).collect();
    if !place.is_empty() {
        body = body.child(muted(place.join(" · "), k));
    }
    body = body.child(
        row()
            .gap(8.0)
            .child(Button::new("Open the posting").variant(ButtonVariant::Outline).on_press_tx(move |_: &mut State, tx: &mut Tx| { let _ = tx.open_url(&url); }).build(k))
            .children(running.is_none().then(|| Button::new(if score.is_some() { "Check again" } else { "Check this job" }).variant(ButtonVariant::Outline).on_press(move |s: &mut State| state::score_job(s, &id)).build(k))),
    );

    if let Some(run) = running {
        return body.child(row().gap(8.0).center_y().child(Spinner::new().build(k)).child(muted(format!("{}…", run.status), k)));
    }
    let Some(score) = score else {
        let note = job.history.last().map(|h| h.note.clone()).unwrap_or_default();
        return body.children((!note.is_empty()).then(|| paragraph(note, k)));
    };
    if let Some(problem) = &score.error {
        return body.child(Callout::warning().title("This posting could not be read").description(problem.clone()).build(k));
    }

    body = body.child(score_badge(score, k)).child(paragraph(score.summary.clone(), k));
    if !score.concerns.is_empty() {
        body = body.child(heading("Things to know", k)).children(score.concerns.iter().map(|c| paragraph(format!("•  {c}"), k)));
    }
    if !score.requirements.is_empty() {
        body = body.child(heading("What the job asks for", k)).children(score.requirements.iter().enumerate().map(|(i, r)| {
            let (label, variant) = match r.matched.as_str() {
                "strong" => ("You have this", BadgeVariant::Success),
                "partial" => ("Partly", BadgeVariant::Warning),
                _ => ("Not on your CV", BadgeVariant::Neutral),
            };
            let must = matches!(r.importance.as_str(), "critical" | "high");
            col()
                .key(format!("req-{i}"))
                .w_full()
                .padding(12.0)
                .gap(6.0)
                .radius(8.0)
                .fill(k.c.layer_01)
                .child(row().w_full().gap(8.0).center_y().child(Badge::new(label).variant(variant).build(k)).children(must.then(|| Badge::new("Important").variant(BadgeVariant::Subtle).build(k))))
                .child(paragraph(r.requirement.clone(), k))
                .children((!r.evidence.is_empty()).then(|| muted(r.evidence.clone(), k).w_full()))
        }));
    }
    if !score.gaps.is_empty() {
        body = body.child(heading("Questions the assistant will ask before writing your application", k)).children(score.gaps.iter().map(|g| paragraph(format!("•  {g}"), k)));
    }
    body
}

// ---- Profile ----------------------------------------------------------------------------------

fn profile(s: &State, k: &Kit) -> El {
    let line = |label: &str, hint: &str, edit: &rune::TextEdit, get: fn(&mut State) -> &mut rune::TextEdit| {
        Field::new().label(label).control(TextInput::new(edit).width(None).label(label).placeholder(hint).on_edit(get).build(k)).build(k)
    };
    col()
        .key("profile")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(14.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(
            Field::new()
                .label("Your CV")
                .control(TextArea::new(&s.cv).width(None).label("Your CV").placeholder("Paste the text of your CV here").rows(14).on_edit(|s: &mut State| &mut s.cv).build(k))
                .build(k),
        )
        .child(line("Roles you want", "Data analyst, Reporting analyst", &s.roles, |s| &mut s.roles))
        .child(line("Where", "Remote, London", &s.locations, |s| &mut s.locations))
        .child(line("Level", "Junior, mid, senior…", &s.seniority, |s| &mut s.seniority))
        .child(line("Companies you would like to work for", "Optional", &s.companies, |s| &mut s.companies))
        .child(line("Things to avoid", "Sales roles, night shifts…", &s.avoid, |s| &mut s.avoid))
        .child(
            row()
                .gap(12.0)
                .center_y()
                .child(Button::new("Save").variant(ButtonVariant::Submit).on_press(|s: &mut State| state::save_profile(s)).build(k))
                .children(s.profile_note.as_ref().map(|note| muted(note.clone(), k))),
        )
}

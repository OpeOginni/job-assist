//! Named starting states for headless snapshots (`--scene NAME`). Each builds its state in
//! memory; none starts the assistant or reads the person's data.

use rune::{Pixels, TextEdit};
use serde_json::json;

use crate::apply::Shown;
use crate::browse::BrowseStatus;
use crate::chat::ChatMessage;
use crate::logins::{Login, Logins};
use crate::opencode::{Account, ModelRef};
use crate::profile::{Card, CardState, Change};
use crate::state::{
    Phase, ProfileTab, ProfileTexts, Question, QuestionField, Run, Screen, SignIn, State,
};
use crate::store::{Answer, Application, HistoryEntry, Job, LeftField, Score, Status};

pub type Scene = (&'static str, fn(&mut State));

pub const SCENES: &[Scene] = &[
    ("first-run", |s| {
        base(s);
        s.connected.clear();
        set_cv(s, "", true);
        s.setup_open = true;
    }),
    ("first-run-cv", |s| {
        base(s);
        s.connected.clear();
        s.sign_in = SignIn::Waiting {
            provider: "openai",
            code: None,
        };
        set_cv(s, CV, false);
        s.setup_open = true;
    }),
    ("first-run-claude", |s| {
        base(s);
        s.connected.clear();
        s.sign_in = SignIn::Waiting {
            provider: "claude-agent",
            code: None,
        };
        set_cv(s, "", true);
        s.setup_open = true;
    }),
    ("first-run-claude-ready", |s| {
        let scene = SCENES.iter().find(|(n, _)| *n == "first-run");
        scene.unwrap().1(s);
        s.claude_ready = true;
    }),
    ("first-run-chatgpt", |s| {
        let scene = SCENES.iter().find(|(n, _)| *n == "first-run");
        scene.unwrap().1(s);
        s.sign_in = SignIn::Waiting {
            provider: "openai",
            code: Some(
                "Complete authorization in your browser. This window will close automatically."
                    .into(),
            ),
        };
    }),
    ("first-run-connected", |s| {
        base(s);
        s.connected = vec!["openai".into(), "openrouter".into()];
        set_cv(s, "", true);
        s.setup_open = true;
    }),
    ("profile-accounts", |s| {
        base(s);
        s.update = crate::updates::Status::Current;
        s.screen = Screen::Profile;
        s.profile_tab = ProfileTab::Accounts;
        s.connected = vec!["openai".into(), "openrouter".into()];
        s.accounts = vec![
            account("cred_1", "openai", false),
            account("cred_2", "openai", true),
            account("cred_3", "openrouter", true),
        ];
        s.key_provider = "opencode";
    }),
    // "Add an AI account" on Profile > Settings: the first-run account step alone.
    ("profile-x-add-account", |s| {
        base(s);
        s.screen = Screen::Profile;
        s.profile_tab = ProfileTab::Accounts;
        s.connected = vec!["openai".into(), "openrouter".into()];
        s.accounts = vec![
            account("cred_1", "openai", false),
            account("cred_2", "openai", true),
            account("cred_3", "openrouter", true),
        ];
        s.setup_open = true;
        s.adding_account = true;
    }),
    ("profile-x-add-account-waiting", |s| {
        base(s);
        s.screen = Screen::Profile;
        s.profile_tab = ProfileTab::Accounts;
        s.accounts = vec![account("cred_1", "openai", true)];
        s.sign_in = SignIn::Waiting {
            provider: "openai",
            code: Some("Enter code: QX4M-82TD".into()),
        };
        s.setup_open = true;
        s.adding_account = true;
    }),
    ("profile-x-login-menu", |s| {
        base(s);
        s.screen = Screen::Profile;
        s.profile_tab = ProfileTab::Accounts;
        s.logins = Some(Logins::unopened(&s.paths));
        s.login_list = vec![
            Login {
                id: "e8e1".into(),
                company: "Acme Analytics".into(),
                site: "acme.wd3.myworkdayjobs.com".into(),
                username: "amara.okafor@example.com".into(),
            },
            Login {
                id: "b20c".into(),
                company: String::new(),
                site: "uk.indeed.com".into(),
                username: "amara.okafor@example.com".into(),
            },
        ];
        s.login_shown = Some(("e8e1".into(), "plum-Ferry-41-quiet".into()));
        s.login_menu = Some("e8e1".into());
    }),
    ("profile-x-cv-editing", |s| {
        base(s);
        s.screen = Screen::Profile;
        s.cv_editing = true;
    }),
    ("profile-x-cv-changed", |s| {
        base(s);
        s.screen = Screen::Profile;
        s.cv_editing = true;
        s.cv = TextEdit::new(format!("{CV}\nFirst Aid at Work certificate (2024)"));
    }),
    // Where each application stands, from its row: every date's meaning, and the Update menu.
    ("apps-update-menu", |s| {
        base(s);
        with_jobs(s);
        s.jobs[1].0.status = Status::Ready;
        s.jobs[2].0.status = Status::Interview;
        let mut recent = job(
            "s2",
            "Data Analyst",
            "Flutterwave",
            "Lagos",
            "applied",
            "https://flutterwave.com/careers/7",
        );
        recent.history[0].date = crate::store::today();
        s.jobs.push((recent, None));
        s.jobs.push((
            job(
                "s1",
                "Junior BI Analyst",
                "Paystack",
                "Lagos",
                "sent",
                "https://paystack.com/careers/1",
            ),
            None,
        ));
        s.jobs.push((
            job(
                "r1",
                "Insights Analyst",
                "Kuda",
                "Remote",
                "rejected",
                "https://kuda.com/careers/2",
            ),
            None,
        ));
        s.screen = Screen::Applications;
        s.apps_menu = Some("s1".into());
    }),
    ("setup-done", |s| {
        base(s);
        s.setup_open = true;
    }),
    ("starting", |s| {
        base(s);
        s.phase = Phase::Starting;
        s.connected.clear();
    }),
    ("start-failed", |s| {
        base(s);
        s.phase = Phase::Failed("The bundled server did not answer within 30 seconds.".into());
        s.connected.clear();
        with_jobs(s);
    }),
    ("profile-search", |s| {
        base(s);
        s.screen = Screen::Profile;
        s.profile_tab = ProfileTab::Search;
        s.tag_adding = Some("Where");
    }),
    ("profile-many", |s| {
        base(s);
        s.screen = Screen::Profile;
        s.profile_tab = ProfileTab::Search;
        many(s);
    }),
    ("profile-many-open", |s| {
        base(s);
        s.screen = Screen::Profile;
        s.profile_tab = ProfileTab::Search;
        many(s);
        s.lists_open = vec!["Employers to follow", "Job sites to watch"];
        s.tag_adding = Some("Roles");
    }),
    ("profile-many-answers", |s| {
        base(s);
        s.screen = Screen::Profile;
        s.profile_tab = ProfileTab::Answers;
        s.answers = (0..40)
            .map(|i| Answer {
                id: format!("a{i}"),
                question: format!(
                    "Question {i}: do you have experience with night shifts on a busy ward?"
                ),
                answer: "Yes, two years at Lagos University Teaching Hospital.".into(),
                date: "2026-12-01".into(),
                job_id: None,
            })
            .collect();
    }),
    ("assistant-suggests", |s| {
        with_chat(s);
        s.chat_busy = false;
        s.chat_messages = vec![
            ChatMessage::user("Which other companies hire analysts like me?"),
            ChatMessage {
                profile: Some(card(
                    r#"{"add_companies":["Moniepoint","Paystack","Kuda","PiggyVest","Flutterwave"],"add_other_titles":["Reporting Analyst","MI Analyst"],"add_sites":["https://www.jobberman.com/jobs?q=data+analyst"]}"#,
                    CardState::Asked,
                )),
                ..ChatMessage::assistant(
                    "These five hire analysts in Lagos or remotely, and the last two titles are what banks often call the same job. Should I add them to your profile?",
                )
            },
        ];
        if let Some(c) = &mut s.chat_messages[1].profile {
            c.off = vec![4];
        }
    }),
    ("assistant-changed", |s| {
        with_chat(s);
        s.chat_busy = false;
        s.chat_messages = vec![
            ChatMessage::user("Add Tesco and Aldi, and stop following Monzo"),
            ChatMessage {
                profile: Some(card(
                    r#"{"add_companies":["Tesco","Aldi"],"remove_companies":["Monzo"]}"#,
                    CardState::Done,
                )),
                ..ChatMessage::assistant(
                    "Done. I can't read Aldi's job board yet, so paste links to its jobs when you see one.",
                )
            },
        ];
    }),
    ("setup-failed", |s| {
        base(s);
        s.phase = Phase::Failed("The bundled server did not answer within 30 seconds.".into());
        s.connected.clear();
        set_cv(s, "", true);
        s.setup_open = true;
    }),
    ("setup-cv", |s| {
        base(s);
        set_cv(s, "", true);
        s.setup_open = true;
    }),
    ("profile-dropping", |s| {
        base(s);
        s.screen = Screen::Profile;
        s.drop_over = Some("cv");
    }),
    ("setup-cv-paste", |s| {
        base(s);
        set_cv(s, "", true);
        s.setup_open = true;
        s.cv_paste = true;
    }),
    ("job-menu", |s| {
        base(s);
        with_jobs(s);
        s.selected = Some("g1".into());
        s.job_menu = true;
        s.open_asks = vec![0];
    }),
    // The band after a search, each line with its next step, and a found job not checked yet.
    ("jobs-find-notes", |s| {
        base(s);
        with_jobs(s);
        with_found(s);
        s.selected = Some("w1".into());
        s.find_found = Some(3);
        s.find_notes = vec![
            crate::find::Note {
                text: "Acme Analytics has no job board the app can read.".into(),
                next: crate::find::Next::PasteLink,
            },
            crate::find::Note {
                text:
                    "Reed needs you to sign in or check something in Chrome before it shows jobs."
                        .into(),
                next: crate::find::Next::Open {
                    site: "Reed".into(),
                    link: "https://www.reed.co.uk".into(),
                },
            },
            "We couldn't reach the jobs of Monzo just now. We'll try again next time.".into(),
        ];
    }),
    ("jobs-found-menu", |s| {
        base(s);
        with_jobs(s);
        with_found(s);
        s.selected = Some("w1".into());
        s.job_menu = true;
    }),
    // What is typed decides the bar's icon and button.
    ("jobs-bar-link", |s| {
        base(s);
        with_jobs(s);
        s.url = TextEdit::new("https://boards.greenhouse.io/wise/jobs/4410");
    }),
    ("jobs-bar-words", |s| {
        base(s);
        with_jobs(s);
        s.url = TextEdit::new("Find remote data analyst jobs in London");
    }),
    // Every state the chat can be in, for looking them over together.
    ("assistant-attached", |s| {
        with_files(s);
        s.chat_busy = false;
        s.chat_messages.clear();
        s.chat_files = vec![
            "First aid certificate.pdf".into(),
            "Reference from Greenfield College, signed by the principal, March 2024.docx".into(),
            "Transcript.png".into(),
            "Jobs I applied to.csv".into(),
        ];
        s.chat_input = TextEdit::new("Save what matters in these to my answers");
    }),
    ("assistant-attaching", |s| {
        with_files(s);
        s.chat_busy = false;
        s.chat_messages.truncate(1);
        s.adding_files = true;
        s.files_reading = vec!["Transcript, University of Lagos.pdf".into()];
        s.chat_files = vec!["First aid certificate.pdf".into()];
    }),
    ("assistant-attach-failed", |s| {
        with_files(s);
        s.chat_busy = false;
        s.chat_messages.truncate(1);
        s.files_note =
            Some("No text could be read from \"Scan 004.pdf\". Try a Word or text version.".into());
    }),
    ("assistant-file-only", |s| {
        with_files(s);
        s.chat_busy = false;
        s.chat_messages[0].text.clear();
        s.chat_messages[1].files = vec![
            "Data analyst jobs in Lagos.csv".into(),
            "Old notes.md".into(),
        ];
        s.chat_messages[1].text =
            "Here is the table. The older notes were deleted from your documents.".into();
    }),
    ("assistant-thinking", |s| {
        with_chat(s);
        s.chat_messages.truncate(1);
        s.chat_progress = "Thinking…".into();
    }),
    ("assistant-busy-typing", |s| {
        with_chat(s);
        s.chat_messages.truncate(1);
        s.chat_progress = "Looking on employers' own sites".into();
        s.chat_input = TextEdit::new("Actually, only remote ones");
    }),
    ("assistant-stopped", |s| {
        with_chat(s);
        s.chat_busy = false;
        s.chat_messages.truncate(1);
        s.chat_messages.push(ChatMessage {
            again: true,
            ..ChatMessage::assistant("Stopped.")
        });
    }),
    ("assistant-failed", |s| {
        with_chat(s);
        s.chat_busy = false;
        s.chat_messages.truncate(1);
        s.chat_messages.push(ChatMessage {
            notes: vec![crate::opencode::NO_ACCOUNT.into()],
            again: true,
            ..ChatMessage::assistant("I could not finish that.")
        });
    }),
    ("assistant-job-states", |s| {
        with_chat(s);
        s.chat_busy = false;
        s.per_job_mut("w1").run = Some(Run {
            session: "ses1".into(),
            status: "Reading the job posting".into(),
        });
        s.jobs
            .iter_mut()
            .find(|(j, _)| j.id == "m1")
            .unwrap()
            .0
            .status = Status::Ready;
        s.chat_messages = vec![
            ChatMessage::user("How are these going?"),
            ChatMessage {
                job_ids: ["g1", "w1", "z1", "m1", "u1", "f1", "gone"]
                    .map(String::from)
                    .to_vec(),
                ..ChatMessage::assistant("Here is where each one stands.")
            },
        ];
    }),
    ("assistant-question", |s| {
        with_chat(s);
        s.questions.push(chat_question(&[
            (
                "Would you move for the right job, or only look near Lagos?",
                &["Only near Lagos", "Anywhere in Nigeria", "Abroad too"],
            ),
            (
                "How many days a week can you be in an office?",
                &["Every day", "Two or three", "None, only remote"],
            ),
        ]));
    }),
    ("assistant-question-picked", |s| {
        with_chat(s);
        s.questions.push(chat_question(&[(
            "Which of these is closest to why you want to leave teaching?",
            &["I want data work to be my whole job", "I want to work with a team of analysts and learn from people who have done it for years", "Better hours"],
        )]));
        s.questions[0].fields[0].picked = Some(1);
    }),
    ("assistant-question-open", |s| {
        with_chat(s);
        s.questions.push(chat_question(&[(
            "What is the shortest notice you could give your school?",
            &[],
        )]));
        s.questions[0].fields[0].own =
            TextEdit::new("One full term, so from January I could start in April");
    }),
    ("assistant-steps", |s| {
        with_chat(s);
        for words in [
            "Looking at jobs at Monzo and Wise",
            "Looking on Jobberman and employers' own sites in your browser.",
            "Checking jobs 4 to 6 of 8 against your CV",
        ] {
            crate::chat::step(s, words.into());
        }
    }),
    ("assistant-undone", |s| {
        (SCENES
            .iter()
            .find(|(n, _)| *n == "assistant-changed")
            .unwrap()
            .1)(s);
        s.chat_messages[1].profile.as_mut().unwrap().state = CardState::Undone;
    }),
    ("assistant-long-reply", |s| {
        with_chat(s);
        s.chat_busy = false;
        s.chat_messages = vec![
            ChatMessage::user("How should I answer \"why are you leaving teaching\"?"),
            ChatMessage::assistant(
                "Keep it about what you are moving towards.\n\nStart with the work you already do: the results tracker 14 teachers use, and the SQL reports for the principal. Then say you want that to be your whole job.\n\nAvoid pay and workload, even if they are part of it. If they press, say you valued teaching and that explaining numbers to people is the part you are bringing with you.\n\nWant to practise it? I can ask you the questions one at a time.",
            ),
        ];
    }),
    ("assistant-remembered", |s| {
        with_files(s);
        s.chat_busy = false;
        s.chat_messages[0].text = "Here is my certificate.".into();
        s.chat_messages[1].files.clear();
        s.chat_messages[1].text =
            "I read it and saved two things your applications can mention.".into();
        s.chat_messages[1].remembered = [
            (
                "Do you have a first aid certificate?",
                "Yes. Emergency First Aid at Work, Level 3, from St John Ambulance, 14 March 2026.",
            ),
            (
                "When does your first aid certificate run out?",
                "14 March 2029",
            ),
        ]
        .into_iter()
        .filter_map(|(q, a)| {
            Some(crate::chat::Remembered {
                id: s.paths.add_answer(q, a, None).ok()??,
                question: q.into(),
            })
        })
        .collect();
        s.answers = s.paths.load_answers();
    }),
    ("assistant-dropping", |s| {
        with_files(s);
        s.chat_busy = false;
        s.drop_over = Some("assistant");
    }),
    ("assistant-chat-signed-out", |s| {
        with_chat(s);
        s.chat_busy = false;
        s.connected.clear();
        s.models.clear();
        s.model = None;
    }),
    ("assistant-starting", |s| {
        base(s);
        s.phase = Phase::Starting;
        s.connected.clear();
        s.screen = Screen::Assistant;
    }),
    ("assistant-signed-out", |s| {
        base(s);
        s.connected.clear();
        s.screen = Screen::Assistant;
    }),
    ("assistant-preview-image", |s| {
        with_files(s);
        s.doc_preview = Some(crate::files::Preview {
            name: "Transcript.png".into(),
            body: crate::files::PreviewBody::Image(
                sample_logo([24, 90, 219, 255], [56, 152, 255, 255]),
                96,
                96,
            ),
        });
    }),
    ("assistant-preview-markdown", |s| {
        with_files(s);
        s.doc_preview = Some(crate::files::Preview {
            name: "Interview practice.md".into(),
            body: crate::files::PreviewBody::Markdown("# Interview practice\n\n1. **Why data analysis?** Lead with the results tracker.\n2. **Tell me about a report you built.** The attendance reports in SQL.\n\n## Before the day\n\n- Read the posting again\n- Bring two questions".into()),
        });
    }),
    ("assistant-preview-pdf", |s| {
        with_files(s);
        let (pages, all) =
            jsa_render::pdf_pages(include_bytes!("../../../tests/fixtures/cv.pdf").to_vec(), 2)
                .unwrap();
        let pages = pages
            .into_iter()
            .map(|p| {
                (
                    Pixels::from_rgba(p.width, p.height, p.rgba),
                    p.width,
                    p.height,
                )
            })
            .collect();
        s.doc_preview = Some(crate::files::Preview {
            name: "First aid certificate.pdf".into(),
            body: crate::files::PreviewBody::Pages(pages, all),
        });
    }),
    ("assistant-preview-loading", |s| {
        with_files(s);
        s.doc_preview = Some(crate::files::Preview {
            name: "First aid certificate.pdf".into(),
            body: crate::files::PreviewBody::Loading,
        });
    }),
    ("assistant-preview-failed", |s| {
        with_files(s);
        s.doc_preview = Some(crate::files::Preview {
            name: "First aid certificate.pdf".into(),
            body: crate::files::PreviewBody::Failed(
                "This file can't be previewed here. Open it to see it.".into(),
            ),
        });
    }),
    ("assistant-apply", |s| {
        with_chat(s);
        s.chat_busy = false;
        s.chat_messages = vec![
            ChatMessage::user("Apply to these two"),
            ChatMessage::assistant("Check the list, then press the button to start."),
        ];
        s.chat_apply = Some(crate::chat::Proposal {
            job_ids: vec!["g1".into(), "m1".into()],
            started: false,
        });
    }),
    ("assistant-apply-auto", |s| {
        let scene = SCENES.iter().find(|(n, _)| *n == "assistant-apply");
        scene.unwrap().1(s);
        s.auto_submit = true;
    }),
    ("assistant-apply-started", |s| {
        let scene = SCENES.iter().find(|(n, _)| *n == "assistant-apply");
        scene.unwrap().1(s);
        s.chat_apply.as_mut().unwrap().started = true;
        s.per_job_mut("g1").pending_form = Some("https://acme.example/apply".into());
    }),
    ("assistant-chats", with_chats),
    ("assistant-chats-folded", |s| {
        with_chats(s);
        s.chats_folded = true;
    }),
    ("assistant-chats-question", |s| {
        with_chats(s);
        s.chat_busy = true;
        s.questions.push(chat_question(&[(
            "Would you move for the right job, or only look near Lagos?",
            &["Only near Lagos", "Anywhere in Nigeria", "Abroad too"],
        )]));
    }),
    ("assistant-chats-long-name", |s| {
        with_chats(s);
        s.chat_messages[0].text = "Find me remote data analyst or reporting analyst jobs at charities, health organisations or fintech companies that hire in Lagos and don't ask for more than two years of experience".into();
        s.chat_title = None;
        s.chats[0].title = crate::chat::title(None, &s.chat_messages);
    }),
    ("assistant-chats-many", |s| {
        with_chats(s);
        let last = s.chats.last().unwrap().clone();
        s.chats.extend((1..=20).map(|n| crate::chat::ChatEntry {
            id: format!("older-{n}"),
            title: format!("Older search {n}"),
            updated: last.updated - n * 86_400_000,
            session: None,
            pinned: false,
        }));
    }),
    ("assistant-delete-chat", |s| {
        with_chats(s);
        s.deleting_chat = Some(s.chats[1].id.clone());
    }),
    ("applications-need-you", |s| {
        base(s);
        with_jobs(s);
        s.jobs[0].0.status = Status::Filled;
        s.jobs[1].0.status = Status::Ready;
        s.jobs[2].0.status = Status::Interview;
        s.notify_application(&s.jobs[0].0.id.clone(), "Ready for review");
        s.screen = Screen::Applications;
    }),
    ("signed-out", |s| {
        base(s);
        s.connected.clear();
        s.setup_open = true;
    }),
    ("ready-empty", base),
    ("checking", |s| {
        base(s);
        with_jobs(s);
        s.jobs.insert(
            0,
            (
                job(
                    "n1",
                    "",
                    "",
                    "",
                    "new",
                    "https://www.careers.example.org/jobs/4411-junior-data-analyst",
                ),
                None,
            ),
        );
        s.per_job_mut("n1").run = Some(Run {
            session: "ses1".into(),
            status: "Reading the job posting".into(),
        });
        s.selected = Some("n1".into());
    }),
    ("scored-good", |s| {
        base(s);
        with_jobs(s);
        with_saved_chats(s);
        s.selected = Some("g1".into());
    }),
    ("scored-good-collapsed", |s| {
        base(s);
        with_jobs(s);
        s.selected = Some("g1".into());
        s.sidebar_collapsed = true;
    }),
    ("scored-maybe", |s| {
        base(s);
        with_jobs(s);
        s.selected = Some("m1".into());
    }),
    ("scored-skip", |s| {
        base(s);
        with_jobs(s);
        s.selected = Some("1c818c07a6".into());
    }),
    ("unreadable", |s| {
        base(s);
        with_jobs(s);
        s.selected = Some("u1".into());
    }),
    ("failed", |s| {
        base(s);
        with_jobs(s);
        s.selected = Some("f1".into());
    }),
    ("question", |s| {
        base(s);
        with_jobs(s);
        s.per_job_mut("m1").run = Some(Run {
            session: "ses2".into(),
            status: "Waiting for your answer".into(),
        });
        s.selected = Some("m1".into());
        s.questions.push(Question {
            session: "ses2".into(),
            form: "form1".into(),
            fields: vec![QuestionField {
                key: "sql".into(),
                title: "Have you used SQL outside the school records database, for example in a course or a personal project?".into(),
                options: vec!["Yes, in a course".into(), "Yes, in a project of my own".into(), "No".into()],
                picked: None,
                own: TextEdit::default(),
            }],
            at: 0,
        });
    }),
    ("error", |s| {
        base(s);
        with_jobs(s);
        s.selected = Some("g1".into());
        s.error = Some("Paste the full link to the job, starting with https://".into());
    }),
    ("profile", |s| {
        base(s);
        with_jobs(s);
        s.screen = Screen::Profile;
    }),
    ("profile-unsaved", |s| {
        base(s);
        s.screen = Screen::Profile;
        s.profile_tab = ProfileTab::Search;
        s.avoid = TextEdit::new("sales roles, on-site outside Lagos or London, night shifts");
    }),
    ("applications", |s| {
        base(s);
        with_jobs(s);
        s.jobs.push((
            job(
                "s1",
                "Junior BI Analyst",
                "Paystack",
                "Lagos",
                "sent",
                "https://paystack.com/careers/1",
            ),
            None,
        ));
        s.jobs.push((
            job(
                "x1",
                "Operations Analyst",
                "Kuda",
                "Remote",
                "interview_booked",
                "https://kuda.com/careers/2",
            ),
            None,
        ));
        s.per_job_mut("n1").run = Some(Run {
            session: "ses1".into(),
            status: "Reading your files".into(),
        });
        s.jobs.push((
            job("n1", "", "", "", "new", "https://jobs.example.com/88"),
            None,
        ));
        s.screen = Screen::Applications;
    }),
    ("applications-empty", |s| {
        base(s);
        s.screen = Screen::Applications;
    }),
    // ---- Finding jobs, CV import, tracker housekeeping ----
    ("find-running", |s| {
        base(s);
        with_jobs(s);
        with_found(s);
        s.selected = Some("g1".into());
        s.finding = true;
        s.find_progress = "Looking at Wise's jobs".into();
    }),
    ("confirm-delete", |s| {
        base(s);
        with_jobs(s);
        s.selected = Some("g1".into());
        s.confirm_delete = Some("g1".into());
    }),
    ("profile-find", |s| {
        base(s);
        s.screen = Screen::Profile;
        s.profile_tab = ProfileTab::Search;
        s.roles = TextEdit::new("Staff Nurse");
        s.other_titles = TextEdit::new("Registered Nurse, Ward Nurse");
        s.companies = TextEdit::new("Monzo, Leeds Teaching Hospitals");
        s.check_companies();
        s.saved = s.profile_texts();
        s.sites = vec![
            "https://www.jobs.nhs.uk/candidate/search/results?keyword=staff%20nurse&location=Leeds"
                .into(),
        ];
        s.site_link = TextEdit::new("www.reed.co.uk/jobs/nurse-jobs");
        s.suggestions = vec![
            (
                "Moniepoint".into(),
                "Hires reporting and data analysts in Lagos.".into(),
            ),
            (
                "Paystack".into(),
                "Has junior analyst roles in Lagos and remote across Africa.".into(),
            ),
        ];
    }),
    ("profile-importing", |s| {
        base(s);
        s.screen = Screen::Profile;
        s.importing = true;
    }),
    ("first-run-other-accounts", |s| {
        base(s);
        s.connected.clear();
        set_cv(s, "", true);
        s.setup_open = true;
        s.other_accounts = true;
        s.key_provider = "openrouter";
    }),
    ("extension-needed", |s| {
        base(s);
        with_jobs(s);
        s.selected = Some("g1".into());
        s.extension = Some(BrowseStatus::NotConnected { paired: false });
    }),
    ("extension-connecting", |s| {
        base(s);
        with_jobs(s);
        s.selected = Some("g1".into());
        s.extension = Some(BrowseStatus::NotConnected { paired: false });
        s.connecting = true;
    }),
    ("error-account", |s| {
        base(s);
        with_jobs(s);
        s.selected = Some("g1".into());
        s.error = Some(crate::opencode::NO_ACCOUNT.into());
    }),
    ("preparing", |s| {
        base(s);
        with_jobs(s);
        s.selected = Some("g1".into());
        let job = s.per_job_mut("g1");
        job.run = Some(Run {
            session: "ses1".into(),
            status: "Writing your CV".into(),
        });
        job.step = Some(crate::prepare::STEPS[1]);
    }),
    ("documents", |s| {
        with_documents(s, false);
        with_saved_chats(s);
    }),
    ("confirm-fill", |s| {
        with_documents(s, false);
        s.per_job_mut("g1").pending_form =
            Some("https://job-boards.greenhouse.io/example/jobs/123".into());
    }),
    ("confirm-fill-auto", |s| {
        with_documents(s, false);
        s.auto_submit = true;
        s.per_job_mut("g1").pending_form =
            Some("https://job-boards.greenhouse.io/example/jobs/123".into());
    }),
    ("apply-queued", |s| {
        with_documents(s, false);
        s.apply_queue.push_back(crate::apply::Queued {
            job_id: "g1".into(),
            url: None,
            approval: None,
        });
    }),
    ("apply-myself", |s| {
        with_documents(s, false);
        s.per_job_mut("g1").applying_manually = true;
    }),
    ("documents-editing", |s| with_documents(s, true)),
    ("jobs-closed", |s| {
        base(s);
        with_jobs(s);
        s.selected = None;
    }),
    ("jobs-newest", |s| {
        base(s);
        with_jobs(s);
        s.jobs[1].0.status = Status::NotForMe;
        s.job_sort = crate::state::JobSort::Newest;
        s.selected = Some("g1".into());
    }),
    ("profile-answers", |s| {
        base(s);
        with_jobs(s);
        s.screen = Screen::Profile;
        s.profile_tab = ProfileTab::Answers;
        s.answers = vec![
            Answer {
                id: "a1".into(),
                question: "Do you have the right to work in Nigeria?".into(),
                answer: "Yes".into(),
                date: "2026-12-01".into(),
                job_id: None,
            },
            Answer {
                id: "a2".into(),
                question: "What salary do you expect?".into(),
                answer: "4,500,000 NGN a year".into(),
                date: "2026-12-05".into(),
                job_id: Some("g1".into()),
            },
        ];
        s.answer_edit = Some(("a2".into(), TextEdit::new("4,500,000 NGN a year")));
    }),
    ("profile-logins", |s| {
        base(s);
        s.screen = Screen::Profile;
        s.profile_tab = ProfileTab::Accounts;
        s.logins = Some(Logins::unopened(&s.paths));
        s.login_list = vec![
            Login {
                id: "e8e1".into(),
                company: "Acme Analytics".into(),
                site: "acme.wd3.myworkdayjobs.com".into(),
                username: "amara.okafor@example.com".into(),
            },
            Login {
                id: "b20c".into(),
                company: String::new(),
                site: "linkedin.com".into(),
                username: "amara.okafor@example.com".into(),
            },
        ];
        s.login_shown = Some(("e8e1".into(), "plum-Ferry-41-quiet".into()));
        s.login_copied = Some("b20c".into());
        s.login_site = TextEdit::new("linkedin.com");
        s.login_user = TextEdit::new("amara.okafor@example.com");
        s.login_password = TextEdit::new("hunter22");
        s.login_note = Some("There is already a login for linkedin.com.".into());
    }),
    ("profile-logins-empty", |s| {
        base(s);
        s.screen = Screen::Profile;
        s.profile_tab = ProfileTab::Accounts;
        s.logins = Some(Logins::unopened(&s.paths));
        s.login_list.clear();
    }),
    ("applications-search", |s| {
        base(s);
        with_jobs(s);
        s.jobs.push((
            job(
                "s1",
                "Junior BI Analyst",
                "Paystack",
                "Lagos",
                "applied",
                "https://paystack.com/careers/1",
            ),
            None,
        ));
        s.jobs.push((
            job(
                "x1",
                "Operations Analyst",
                "Kuda",
                "Remote",
                "interview",
                "https://kuda.com/careers/2",
            ),
            None,
        ));
        s.screen = Screen::Applications;
        s.search_query = TextEdit::new("salary");
        let snippet = "…Notice period: one month · Salary expectation: 4,500,000 NGN a year · Right to work in Nigeria: Yes…".to_owned();
        let at = snippet.find("Salary").unwrap_or(0);
        s.search_hits = vec![crate::store::SearchHit {
            job_id: "s1".into(),
            file: "what was sent",
            snippet,
            matches: std::iter::once(at..at + 6).collect(),
        }];
    }),
    // ---- Assistant chat ----
    ("assistant-empty", |s| {
        base(s);
        with_jobs(s);
        s.screen = Screen::Assistant;
        s.chat_messages.clear();
        with_models(s);
    }),
    ("assistant-chat", |s| {
        with_chats(s);
        s.chat_messages.pop();
    }),
    ("assistant-chat-draft", |s| {
        with_chat(s);
        s.chat_busy = false;
        s.chat_input = TextEdit::new(
            "Find me remote data analyst or reporting analyst jobs in London or Lagos that use SQL and Looker Studio.\nSkip anything in sales, and anything that asks for more than three years of experience.",
        );
    }),
    ("assistant-models", |s| {
        with_chat(s);
        s.chat_busy = false;
        s.model_menu = true;
    }),
    // ---- Applying ----
    ("apply-review", |s| {
        with_application(s, "filled", false);
        with_saved_chats(s);
    }),
    ("apply-needs-person", |s| {
        with_application(s, "needs_person", true)
    }),
    ("apply-sent", |s| with_application(s, "submitted", true)),
    ("assistant-models-grouped", |s| {
        with_chat(s);
        s.chat_busy = false;
        s.connected = vec![
            "openai".into(),
            "openrouter".into(),
            "opencode".into(),
            "opencode-go".into(),
        ];
        s.models.extend(
            [
                (
                    "openrouter/~deepseek/deepseek-flash-latest",
                    "DeepSeek Flash Latest",
                ),
                ("openrouter/~openai/gpt-terra-latest", "GPT Terra Latest"),
                // The newest of each, as OpenCode 2.6.7 lists them: Go's GLM-5.4 replaced its
                // GLM-5.3, while Zen's newest is still GLM-5.3.
                ("opencode/claude-opus-5-6", "Claude Opus 5.6"),
                ("opencode/claude-sonnet-5-6", "Claude Sonnet 5.6"),
                ("opencode/glm-5.3-fast", "GLM-5.3 Fast"),
                ("opencode/gemini-4-neon", "Gemini 4 Neon"),
                ("opencode/glm-5.3", "GLM-5.3"),
                ("opencode-go/kimi-k3.2-flash", "Kimi K3.2 Flash"),
                ("opencode-go/glm-5.3-fast", "GLM-5.3 Fast"),
                ("opencode-go/glm-5.4", "GLM-5.4"),
                ("opencode-go/minimax-m4", "MiniMax M4"),
            ]
            .map(|(id, name)| (ModelRef::parse(id), name.to_owned())),
        );
        s.model = Some(ModelRef::new(
            "openrouter",
            "~deepseek/deepseek-flash-latest",
        ));
        s.recent_models = vec![
            ModelRef::parse("gpt-6.2-sol"),
            ModelRef::parse("opencode-go/glm-5.4"),
        ];
        s.accounts = vec![
            account("cred_1", "openai", true),
            account("cred_2", "openai", false),
            account("cred_3", "openrouter", true),
        ];
        s.model_menu = true;
    }),
    ("assistant-models-search", |s| {
        (SCENES
            .iter()
            .find(|(n, _)| *n == "assistant-models-grouped")
            .unwrap()
            .1)(s);
        s.model_search = TextEdit::new("glm");
    }),
    ("assistant-file-cards", with_files),
    ("assistant-preview-table", |s| {
        with_files(s);
        s.doc_preview = Some(crate::files::Preview {
            name: "Data analyst jobs in Lagos.csv".into(),
            body: crate::files::PreviewBody::Table(
                [
                    ["Company", "Role", "Location", "Fit"],
                    ["Moniepoint", "Reporting Analyst", "Lagos, hybrid", "8.1"],
                    ["Paystack", "Data Analyst", "Lagos", "7.4"],
                    ["Kuda", "Junior Data Analyst", "Remote, Nigeria", "6.9"],
                ]
                .iter()
                .map(|r| r.iter().map(|c| c.to_string()).collect())
                .collect(),
            ),
        });
    }),
    ("assistant-preview-text", |s| {
        with_files(s);
        s.doc_preview = Some(crate::files::Preview {
            name: "First aid certificate.pdf".into(),
            body: crate::files::PreviewBody::Text("Certificate of Completion\n\nAmara Okafor has completed Emergency First Aid at Work (Level 3), awarded by St John Ambulance on 14 March 2026.\n\nValid for three years.".into()),
        });
    }),
    ("assistant-streaming", |s| {
        with_chat(s);
        s.chat_progress = "Looking at Wise's jobs".into();
        s.chat_stream =
            "I'll look for remote SQL roles in London at the employers you follow and at others hiring there"
                .into();
    }),
    ("assistant-files", |s| {
        with_chat(s);
        s.chat_busy = false;
        s.chat_messages.truncate(1);
        s.chat_messages[0].files = vec!["Teaching certificate.pdf".into()];
        s.chat_messages.push(ChatMessage {
            files: vec!["Data analyst jobs compared, December 2026.csv".into(), "CV.html".into()],
            ..ChatMessage::assistant("I put your saved jobs in a table with the pay, place and what each asks for, and made a web page of your CV.")
        });
        s.chat_files = vec!["Reference from Greenfield College.pdf".into()];
        s.chat_input = TextEdit::new("Use this one too");
    }),
    ("profile-documents", |s| {
        base(s);
        s.screen = Screen::Profile;
        s.documents = vec![
            "Teaching certificate.pdf".into(),
            "Jobs compared.csv".into(),
        ];
        s.roles = TextEdit::new("Data analyst");
    }),
    ("assistant-chat-collapsed", |s| {
        with_chat(s);
        s.sidebar_collapsed = true;
    }),
    ("scored-good-logos", |s| {
        base(s);
        with_jobs(s);
        s.selected = Some("g1".into());
        s.per_job_mut("g1").logo = Some(sample_logo([24, 90, 219, 255], [56, 152, 255, 255]));
        s.per_job_mut("1c818c07a6").logo =
            Some(sample_logo([99, 91, 255, 255], [148, 138, 255, 255]));
    }),
];

fn chat_question(parts: &[(&str, &[&str])]) -> Question {
    Question {
        session: "chat".into(),
        form: "form1".into(),
        fields: parts
            .iter()
            .enumerate()
            .map(|(i, (title, options))| QuestionField {
                key: format!("q{i}"),
                title: title.to_string(),
                options: options.iter().map(|o| o.to_string()).collect(),
                picked: None,
                own: TextEdit::default(),
            })
            .collect(),
        at: 0,
    }
}

fn card(change: &str, state: CardState) -> Card {
    Card {
        change: Change::from_value(&serde_json::from_str(change).unwrap()),
        state,
        ..Card::default()
    }
}

/// A profile someone has used for months: long lists, long names, employers the app cannot follow.
fn many(s: &mut State) {
    s.roles = TextEdit::new(
        "Staff Nurse, Senior Staff Nurse, Community Mental Health Nurse, Practice Nurse",
    );
    s.other_titles = TextEdit::new(
        "Registered Nurse, Ward Nurse, RGN, Charge Nurse, Bank Nurse, Agency Nurse, Theatre Nurse, Recovery Nurse, Scrub Nurse, District Nurse, School Nurse, Occupational Health Nurse, Research Nurse, Clinical Nurse Specialist, Advanced Nurse Practitioner",
    );
    s.locations = TextEdit::new(
        "Remote, Lagos, London, Leeds, Manchester, Newcastle upon Tyne, Kingston upon Hull, Bury St Edmunds",
    );
    s.avoid = TextEdit::new(
        "permanent night shifts, anything that needs a full UK driving licence and my own car for work, agency contracts",
    );
    s.companies = TextEdit::new(
        "Monzo, Leeds Teaching Hospitals, Moniepoint, Paystack, Stripe, Cera Care, Marie Curie, Bupa, Nuffield Health, Spire Healthcare, Barchester Healthcare, HC-One, Four Seasons Health Care, Care UK, Priory Group, Ramsay Health Care, Circle Health Group, Sue Ryder, Macmillan Cancer Support, British Red Cross, Newcastle upon Tyne Hospitals NHS Foundation Trust, Wise, Ocado, Deliveroo",
    );
    s.check_companies();
    s.saved = s.profile_texts();
    s.sites = [
        "www.jobs.nhs.uk",
        "www.reed.co.uk",
        "www.totaljobs.com",
        "www.cv-library.co.uk",
        "www.jobberman.com",
        "www.myjobmag.com",
        "www.glassdoor.com",
        "www.adzuna.co.uk",
        "www.nurses.co.uk",
        "www.charityjob.co.uk",
        "www.healthjobsuk.com",
        "jobs.theguardian.com",
        "www.careers24.com",
        "www.simplyhired.com",
    ]
    .map(|h| format!("https://{h}/jobs?q=nurse"))
    .to_vec();
}

fn account(id: &str, provider: &str, active: bool) -> Account {
    Account {
        id: id.into(),
        provider: provider.into(),
        active,
    }
}

/// A crisp synthetic 96×96 geometric mark for offline logo-badge snapshots.
fn sample_logo(primary: [u8; 4], accent: [u8; 4]) -> Pixels {
    const N: usize = 96;
    let mut rgba = vec![0u8; N * N * 4];
    for y in 0..N {
        for x in 0..N {
            let dx = (x as i32 - 48).abs();
            let dy = (y as i32 - 48).abs();
            let color = if dx + dy <= 34 && dx + dy >= 14 {
                Some(primary)
            } else if dx <= 10 && dy <= 10 {
                Some(accent)
            } else {
                None
            };
            if let Some(c) = color {
                let i = (y * N + x) * 4;
                rgba[i..i + 4].copy_from_slice(&c);
            }
        }
    }
    Pixels::from_rgba(N as u32, N as u32, rgba)
}

/// A search that came back with ranked jobs, then a follow-up still running.
fn with_chat(s: &mut State) {
    base(s);
    with_jobs(s);
    with_found(s);
    s.screen = Screen::Assistant;
    s.chat_messages = vec![
        ChatMessage::user("Find the best 3 data analyst jobs at Stripe, Monzo or Acme Analytics"),
        ChatMessage::assistant("Looking for up to 3 data analyst jobs at Stripe, Monzo and Acme Analytics, and at who else is hiring there."),
        ChatMessage {
            job_ids: vec!["g1".into(), "m1".into(), "1c818c07a6".into()],
            notes: vec![
                "We can't search Acme Analytics's jobs yet. You can still paste links to them.".into(),
                "Reed needs you: the page asked you to sign in. Open it in Chrome and sort that out (sign in if it asks), then ask again.".into(),
            ],
            ..ChatMessage::assistant("Here are the best 3 I found, best fit first.")
        },
        ChatMessage::user("Also look for remote SQL roles in London"),
    ];
    s.chat_busy = true;
    s.chat_progress = "Checking 2 of 5 jobs against your CV".into();
    with_models(s);
}

/// The search chat, idle, with older chats in the list, one of them pinned.
fn with_chats(s: &mut State) {
    with_chat(s);
    s.chat_busy = false;
    s.chat_title = Some("Data analyst roles".into());
    with_saved_chats(s);
}

/// The chats listed under Assistant in the sidebar.
fn with_saved_chats(s: &mut State) {
    const HOUR: u64 = 3_600_000;
    let now = crate::chat::now();
    let entry = |id: &str, title: &str, ago: u64| crate::chat::ChatEntry {
        id: id.into(),
        title: title.into(),
        updated: now - ago,
        session: None,
        pinned: id == "practice",
    };
    s.chats = vec![
        entry(&s.chat_id, "Data analyst roles", HOUR / 30),
        entry("practice", "Moniepoint interview", HOUR),
        entry("letter", "Oxfam cover letter", 26 * HOUR),
        entry("sql", "Remote SQL in London", 30 * HOUR),
        entry("apply", "Apply to Wise and Monzo", 97 * HOUR),
        entry("care", "Care work in Leeds", 125 * HOUR),
    ];
}

/// A chat where the person sent a certificate and the assistant made three documents, one of
/// them already saved to Downloads.
fn with_files(s: &mut State) {
    with_chat(s);
    let made = [
        "Data analyst jobs in Lagos.csv",
        "Cover letter for Moniepoint.html",
        "Interview practice.md",
    ];
    s.chat_messages = vec![
        ChatMessage {
            files: vec!["First aid certificate.pdf".into()],
            ..ChatMessage::user(
                "Here is my certificate. Make me a spreadsheet of the jobs you found, a cover letter for Moniepoint, and some interview questions.",
            )
        },
        ChatMessage {
            files: made.iter().map(|n| n.to_string()).collect(),
            ..ChatMessage::assistant(
                "I saved your first aid certificate to your answers. The spreadsheet lists the 3 jobs with their fit, the letter is ready to print, and the practice sheet has 10 questions with notes.",
            )
        },
    ];
    s.documents = std::iter::once("First aid certificate.pdf")
        .chain(made)
        .map(str::to_owned)
        .collect();
    s.downloaded.insert(
        made[0].into(),
        "/Users/amara/Downloads/Data analyst jobs in Lagos.csv".into(),
    );
    s.chat_busy = false;
}

/// The models the composer offers (the newest of each), the first one picked.
fn with_models(s: &mut State) {
    s.models = [
        ("gpt-6.2-sol", "GPT-6.2 Sol"),
        ("gpt-6.2-sol-fast", "GPT-6.2 Sol Fast"),
        ("gpt-6.2-astra", "GPT-6.2 Astra"),
        ("gpt-6.1-terra", "GPT-6.1 Terra"),
        ("gpt-6-luna", "GPT-6 Luna"),
    ]
    .map(|(a, b)| (ModelRef::parse(a), b.to_owned()))
    .to_vec();
    s.model = Some(ModelRef::parse("gpt-6.2-sol"));
}

/// A job whose form the assistant filled, in `state`; `left` adds the privacy tick-box it left.
/// The screenshot is of the local test form in `tests/gate/`.
fn with_application(s: &mut State, state: &str, left: bool) {
    base(s);
    with_jobs(s);
    s.jobs[0].0.status = if state == "submitted" {
        Status::Sent
    } else {
        Status::Filled
    };
    s.jobs[0].0.apply_session = "ses1".into();
    s.selected = Some("g1".into());
    let mut app: Application = serde_json::from_value(json!({
        "url": "https://moniepoint.com/careers/1/apply",
        "state": state,
        "fields": [
            { "label": "First name", "value": "Amara", "kind": "text", "source": "cv:1" },
            { "label": "Last name", "value": "Okafor", "kind": "text", "source": "cv:1" },
            { "label": "Email", "value": "amara.okafor@example.com", "kind": "text", "source": "profile:email" },
            { "label": "Phone", "value": "+234 800 000 0000", "kind": "text", "source": "cv:2" },
            { "label": "Do you have the right to work in Nigeria?", "value": "Yes", "kind": "choice", "source": "answer:a1" },
            { "label": "Salary expectation", "value": "4,500,000 NGN a year", "kind": "text", "source": "answer:a4" },
            { "label": "CV / Resume", "value": "cv.pdf", "kind": "file", "source": "file:cv.pdf" },
            { "label": "Cover letter", "value": "letter.pdf", "kind": "file", "source": "file:letter.pdf" }
        ],
        "left_for_you": [],
        "submitted_by": null, "submitted_at": null, "confirmation": null
    }))
    .expect("fixture parses");
    if left {
        app.left_for_you.push(LeftField {
            label: "I agree to the privacy policy".into(),
            reason: "Legal tick-box: yours to tick.".into(),
        });
    }
    if state == "submitted" {
        app.submitted_by = Some("person".into());
        app.submitted_at = Some("2026-12-07 14:32".into());
        app.confirmation = Some("Thank you, Amara. We have received your application.".into());
    }
    let shot = crate::apply::decode_png(include_bytes!("assets/form-shot.png").to_vec());
    s.application = Some(Shown {
        job_id: "g1".into(),
        app,
        shot,
    });
}

/// A job whose CV and letter are ready, laid out as they print; `editing` opens a line to change.
fn with_documents(s: &mut State, editing: bool) {
    base(s);
    with_jobs(s);
    s.jobs[0].0.status = Status::Ready;
    s.selected = Some("g1".into());
    let sourced = |text: &str| json!({ "text": text, "sources": ["cv:1"] });
    let cv: jsa_doc::CvDoc = serde_json::from_value(json!({
        "name": sourced("Amara Okafor"),
        "contact": [sourced("Lagos, Nigeria"), sourced("amara.okafor@example.com")],
        "summary": [sourced("Maths teacher moving into data analysis, with two years of building reports for school leadership.")],
        "sections": [{ "title": "Experience", "entries": [{ "title": "Mathematics Teacher", "org": "Greenfield College, Lagos", "dates": "2018 - 2024", "sources": ["cv:7"], "bullets": [
            sourced("Built a termly results tracker in Excel used by 14 teachers to spot students falling behind."),
            sourced("Wrote SQL queries against the school records database to produce attendance reports for the principal.")
        ] }] }]
    }))
    .expect("fixture parses");
    let letter: jsa_doc::LetterDoc = serde_json::from_value(json!({
        "greeting": "Dear Hiring Manager,",
        "paragraphs": [[sourced("I am applying for the Reporting Analyst role at Moniepoint.")], [sourced("I built a termly results tracker in Excel that 14 teachers used to spot students falling behind.")]],
        "closing": "Kind regards,", "signature": "Amara Okafor"
    }))
    .expect("fixture parses");
    s.preview = Some(
        crate::prepare::lay_out("g1", cv, letter, "a4", "7 December 2026", Vec::new())
            .expect("fixture lays out"),
    );
    if editing {
        let path = "sections[0].entries[0].bullets[1]".to_owned();
        let text = TextEdit::new(
            "Wrote SQL queries against the school records database to produce weekly attendance reports.",
        );
        s.line_edit = Some(crate::prepare::LineEdit {
            job_id: "g1".into(),
            open: Some((false, path, text)),
            problems: vec!["“weekly” is not in your CV or your answers.".into()],
        });
    }
}

/// Jobs "Find jobs" brought in: one pinned, one on LinkedIn, one waiting to be checked.
fn with_found(s: &mut State) {
    let mut wise = job(
        "w1",
        "Data Analyst, Payments",
        "Wise",
        "London",
        "found",
        "https://job-boards.eu.greenhouse.io/wise/jobs/4401",
    );
    wise.source = "Greenhouse".into();
    let mut monzo = job(
        "z1",
        "Data Analyst",
        "Monzo",
        "Remote (UK)",
        "found",
        "https://job-boards.greenhouse.io/monzo/jobs/88",
    );
    monzo.source = "Greenhouse".into();
    monzo.pinned = true;
    let mut linked = job(
        "l1",
        "Junior Data Analyst",
        "Flutterwave",
        "Lagos, Nigeria (Hybrid)",
        "found",
        "https://www.linkedin.com/jobs/view/4012345678/",
    );
    linked.source = "LinkedIn".into();
    s.jobs.insert(0, (linked, None));
    s.jobs.insert(0, (monzo, None));
    s.jobs.insert(0, (wise, None));
}

/// Signed in, CV saved, nothing else: the state everything else starts from.
fn base(s: &mut State) {
    s.phase = Phase::Ready;
    s.connected = vec!["openai".into()];
    s.sign_in = SignIn::Idle;
    s.setup_open = false;
    s.screen = Screen::Jobs;
    s.jobs.clear();
    s.selected = None;
    s.per_job.clear();
    s.questions.clear();
    s.error = None;
    s.application = None;
    s.claude_ready = false;
    s.submit_for_me = false;
    s.auto_submit = false;
    s.apply_queue.clear();
    s.url = TextEdit::default();
    s.roles = TextEdit::new("Data Analyst, Reporting Analyst");
    s.locations = TextEdit::new("Remote, Lagos, London");
    s.seniority = TextEdit::new("junior");
    s.companies = TextEdit::default();
    s.check_companies();
    s.avoid = TextEdit::new("sales roles, on-site outside Lagos or London");
    set_cv(s, CV, true);
}

fn set_cv(s: &mut State, cv: &str, saved: bool) {
    s.cv = TextEdit::new(cv);
    let texts = s.profile_texts();
    s.saved = if saved {
        texts
    } else {
        ProfileTexts {
            cv: String::new(),
            ..texts
        }
    };
    s.profile_note = None;
}

fn job(id: &str, title: &str, company: &str, location: &str, status: &str, url: &str) -> Job {
    let note = match status {
        "failed" => "The assistant stopped before it finished. Please try again.",
        "unreadable" => "The page asks you to sign in before it shows the job.",
        _ => "",
    };
    Job {
        id: id.into(),
        url: url.into(),
        company: company.into(),
        title: title.into(),
        location: location.into(),
        source: "pasted".into(),
        status: serde_json::from_value(json!(status)).unwrap_or_default(),
        added: "2026-12-07".into(),
        history: if status == "new" {
            Vec::new()
        } else {
            vec![HistoryEntry {
                date: "2026-12-07".into(),
                status: status.into(),
                note: note.into(),
            }]
        },
        ..Job::default()
    }
}

fn with_jobs(s: &mut State) {
    let good: Score = serde_json::from_value(json!({
        "company": "Moniepoint", "title": "Reporting Analyst, Customer Operations", "location": "Lagos, hybrid", "score": 4.6,
        "summary": "Your Excel tracker, SQL attendance reports and Looker Studio dashboard match the day-to-day work of this role closely. The level and location fit what you are looking for.",
        "requirements": [
            {"requirement": "Build and maintain recurring reports in Excel or Google Sheets", "importance": "critical", "match": "strong", "evidence": "Built a termly results tracker in Excel used by 14 teachers to spot students falling behind."},
            {"requirement": "Write SQL to pull data from internal databases", "importance": "critical", "match": "strong", "evidence": "Wrote SQL queries against the school records database to produce attendance reports for the principal."},
            {"requirement": "Dashboards in Looker Studio, Power BI or Tableau", "importance": "high", "match": "strong", "evidence": "Produced a monthly dashboard in Looker Studio."},
            {"requirement": "Explain findings to people without a data background", "importance": "high", "match": "strong", "evidence": "Teaching, presenting to non-technical audiences."},
            {"requirement": "Experience in financial services", "importance": "preferred", "match": "missing", "evidence": "No financial services experience shown."}
        ],
        "concerns": ["The posting asks for two days a week in the Yaba office."],
        "gaps": ["Have you worked with customer or transaction data, or anything close to it?"],
        "error": null
    }))
    .expect("fixture parses");
    let maybe: Score = serde_json::from_value(json!({
        "company": "Oxfam GB", "title": "Data Analyst (Programme Impact)", "location": "London or remote in the UK", "score": 3.4,
        "summary": "Your reporting and data cleaning work fits the analysis side of this role. It asks for statistics and survey data you do not show, and remote work is limited to the UK.",
        "requirements": [
            {"requirement": "Clean and analyse programme data in Excel or Python", "importance": "critical", "match": "strong", "evidence": "Cleaned donation records in Excel and Python (pandas)."},
            {"requirement": "Statistical analysis of survey data", "importance": "critical", "match": "partial", "evidence": "BSc Mathematics, University of Lagos (2017)"},
            {"requirement": "Right to work in the UK", "importance": "critical", "match": "missing", "evidence": "Your CV does not say whether you can work in the UK."}
        ],
        "concerns": ["Remote work is only open to people living in the UK.", "The posting mentions occasional travel to programme countries."],
        "gaps": ["Have you analysed survey results, for example from student or parent surveys?", "Do you have the right to work in the UK?"],
        "error": null
    }))
    .expect("fixture parses");
    let skip: Score = serde_json::from_str(STRIPE).expect("fixture parses");
    let unreadable = Score {
        error: Some("The page asks you to sign in before it shows the job.".into()),
        ..Score::default()
    };

    s.jobs = vec![
        (
            job(
                "g1",
                "Reporting Analyst, Customer Operations",
                "Moniepoint",
                "Lagos, hybrid",
                "scored",
                "https://moniepoint.com/careers/1",
            ),
            Some(good),
        ),
        (
            job(
                "m1",
                "Data Analyst (Programme Impact)",
                "Oxfam GB",
                "London or remote in the UK",
                "scored",
                "https://jobs.oxfam.org.uk/2",
            ),
            Some(maybe),
        ),
        (
            job(
                "1c818c07a6",
                "AMER Data Analyst - Sales Strategy and Operations",
                "Stripe",
                "Remote in United States",
                "scored",
                "https://stripe.com/jobs/search?gh_jid=8354566",
            ),
            Some(skip),
        ),
        (
            job(
                "u1",
                "",
                "",
                "",
                "unreadable",
                "https://www.linkedin-like.example/jobs/view/3921",
            ),
            Some(unreadable),
        ),
        (
            job(
                "f1",
                "",
                "",
                "",
                "failed",
                "https://careers.example.net/roles/77",
            ),
            None,
        ),
    ];
}

const CV: &str = "Amara Okafor
Lagos, Nigeria | amara.okafor@example.com | +234 800 000 0000

SUMMARY
Secondary school maths teacher moving into data analysis. Six years of teaching and two years of building reports for school leadership.

EXPERIENCE
Mathematics Teacher, Greenfield College, Lagos (2018 - 2024)
Taught maths to classes of 30 to 35 students aged 13 to 17.
Built a termly results tracker in Excel used by 14 teachers to spot students falling behind.
Wrote SQL queries against the school records database to produce attendance reports for the principal.
Ran weekly after-school coding club teaching Python basics to 20 students.

Data Volunteer, Lagos Food Bank (2023 - 2024)
Cleaned donation records in Excel and Python (pandas) and produced a monthly dashboard in Looker Studio.

EDUCATION
BSc Mathematics, University of Lagos (2017)
Google Data Analytics Certificate (2023)

SKILLS
Excel, SQL, Python (pandas), Looker Studio, teaching, presenting to non-technical audiences
";

/// A real result from the scoring skill.
const STRIPE: &str = r#"{
  "company": "Stripe", "title": "AMER Data Analyst - Sales Strategy and Operations", "location": "Remote in United States", "score": 2.4,
  "summary": "Your reporting, SQL and dashboard work are relevant to this data analyst role, but you do not show several of its required sales operations and technical skills. The US-only remote location and sales focus also conflict with what you are looking for.",
  "requirements": [
    {"requirement": "Data analysis for sales strategy and operations", "importance": "critical", "match": "partial", "evidence": "Built a termly results tracker in Excel used by 14 teachers to spot students falling behind."},
    {"requirement": "Three to five years of experience in relevant analytics, strategy or operations domains", "importance": "critical", "match": "partial", "evidence": "Secondary school maths teacher moving into data analysis. Six years of teaching and two years of building reports for school leadership."},
    {"requirement": "Analytical skills and a structured approach to business problems", "importance": "critical", "match": "partial", "evidence": "Built a termly results tracker in Excel used by 14 teachers to spot students falling behind."},
    {"requirement": "Collaborate with stakeholders and communicate insights to non-technical audiences", "importance": "critical", "match": "partial", "evidence": "Excel, SQL, Python (pandas), Looker Studio, teaching, presenting to non-technical audiences"},
    {"requirement": "Initiate and complete structured analytical projects", "importance": "critical", "match": "partial", "evidence": "Built a termly results tracker in Excel used by 14 teachers to spot students falling behind."},
    {"requirement": "Salesforce or other CRM experience", "importance": "critical", "match": "missing", "evidence": "No Salesforce or other CRM experience shown."},
    {"requirement": "Intermediate to advanced SQL", "importance": "critical", "match": "partial", "evidence": "Wrote SQL queries against the school records database to produce attendance reports for the principal."},
    {"requirement": "Strong Google Sheets or Excel modeling", "importance": "critical", "match": "partial", "evidence": "Built a termly results tracker in Excel used by 14 teachers to spot students falling behind."},
    {"requirement": "Analyze large imperfect data sets and create scalable reports, dashboards or ad-hoc analyses", "importance": "critical", "match": "partial", "evidence": "Cleaned donation records in Excel and Python (pandas) and produced a monthly dashboard in Looker Studio."},
    {"requirement": "Sales forecasting, planning and operational processes", "importance": "high", "match": "missing", "evidence": "No sales forecasting, planning or operations experience shown."},
    {"requirement": "BI visualization tools", "importance": "preferred", "match": "strong", "evidence": "Cleaned donation records in Excel and Python (pandas) and produced a monthly dashboard in Looker Studio."},
    {"requirement": "Interest in applying AI tools to analytical and operational workflows", "importance": "preferred", "match": "missing", "evidence": "No interest in applying AI tools is shown."}
  ],
  "concerns": [
    "You are in Lagos, but the role is remote in the United States.",
    "You want to avoid sales roles; this analyst role supports sales strategy and operations.",
    "You are targeting junior roles, while this role asks for three to five years of relevant experience."
  ],
  "gaps": [
    "Have you worked with sales strategy and operations analysis, or done anything close to it?",
    "Have you worked in analytics, strategy or operations for three to five years, or done anything close to it?",
    "Have you worked with Salesforce or another CRM, or done anything close to it?",
    "Have you worked with large imperfect data sets and scalable reporting, or done anything close to it?"
  ],
  "error": null
}"#;

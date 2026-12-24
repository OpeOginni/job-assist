use super::*;
use jsa_doc::{CvDoc, Entry, LetterDoc, Section, Sourced};
use std::path::PathBuf;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn sources() -> Sources {
    let mut s = Sources::load(&fixtures(), "Brightpath Analytics", "Junior Data Analyst").unwrap();
    s.answers.push(AnswerSource {
        id: "a1".into(),
        question: "When did you start at the food bank?".into(),
        answer: "I started volunteering there in January 2023.".into(),
    });
    s.answers.push(AnswerSource {
        id: "a2".into(),
        question: "Did you run the coding club alone?".into(),
        answer: "Yes, I led the coding club on my own for three years.".into(),
    });
    s.answers.push(AnswerSource {
        id: "a3".into(),
        question: "What did the dashboard change?".into(),
        answer: "It cut report prep time by 30 percent and reached 1000 families a month.".into(),
    });
    s.answers.push(AnswerSource {
        id: "a4".into(),
        question: "Have you used Tableau?".into(),
        answer: "No, never.".into(),
    });
    s
}

fn own_text() -> String {
    std::fs::read_to_string(fixtures().join("cv.md")).unwrap()
}

fn sourced(text: &str, ids: &[&str]) -> Sourced {
    Sourced {
        text: text.into(),
        sources: ids.iter().map(|s| s.to_string()).collect(),
    }
}

fn claim(kind: ClaimKind, text: &str, ids: &[&str]) -> Claim {
    Claim {
        path: "x".into(),
        text: text.into(),
        sources: ids.iter().map(|s| s.to_string()).collect(),
        kind,
    }
}

fn bullet(text: &str, ids: &[&str]) -> Vec<Finding> {
    check_claims(&[claim(ClaimKind::Bullet, text, ids)], &sources())
}

fn sentence(text: &str, ids: &[&str]) -> Vec<Finding> {
    check_claims(&[claim(ClaimKind::Sentence, text, ids)], &sources())
}

fn mentions(findings: &[Finding], needle: &str) -> bool {
    findings.iter().any(|f| f.problem.contains(needle))
}

fn faithful_cv() -> CvDoc {
    CvDoc {
        name: sourced("Amara Okafor", &["cv:1"]),
        contact: vec![
            sourced("Lagos, Nigeria", &["cv:2"]),
            sourced("amara.okafor@example.com", &["cv:2"]),
            sourced("+234 800 000 0000", &["cv:2"]),
        ],
        summary: vec![sourced(
            "Maths teacher moving into data analysis, with two years of building reports for school leadership.",
            &["cv:5"],
        )],
        sections: vec![
            Section {
                title: "Experience".into(),
                entries: vec![
                    Entry {
                        title: "Mathematics Teacher".into(),
                        org: "Greenfield College, Lagos".into(),
                        dates: "2018 - 2024".into(),
                        sources: vec!["cv:8".into()],
                        bullets: vec![
                            sourced(
                                "Built a termly results tracker in Excel that 14 teachers used to spot students falling behind",
                                &["cv:10"],
                            ),
                            sourced(
                                "Wrote SQL queries against the school records database for the principal's attendance reports",
                                &["cv:11"],
                            ),
                            sourced(
                                "Ran a weekly after-school coding club, teaching Python basics to 20 students",
                                &["cv:12"],
                            ),
                            sourced(
                                "Taught maths to classes of 30-35 students aged 13-17",
                                &["cv:9"],
                            ),
                        ],
                    },
                    Entry {
                        title: "Data Volunteer".into(),
                        org: "Lagos Food Bank".into(),
                        dates: "2023 – 2024".into(),
                        sources: vec!["cv:14".into()],
                        bullets: vec![
                            sourced(
                                "Cleaned donation records with Excel and Python (pandas)",
                                &["cv:15"],
                            ),
                            sourced(
                                "Produced a monthly Looker Studio dashboard of donations",
                                &["cv:15"],
                            ),
                        ],
                    },
                ],
                lines: vec![],
            },
            Section {
                title: "Education".into(),
                entries: vec![
                    Entry {
                        title: "BSc Mathematics".into(),
                        org: "University of Lagos".into(),
                        dates: "2017".into(),
                        sources: vec!["cv:18".into()],
                        bullets: vec![],
                    },
                    Entry {
                        title: "Google Data Analytics Certificate".into(),
                        org: String::new(),
                        dates: "2023".into(),
                        sources: vec!["cv:19".into()],
                        bullets: vec![],
                    },
                ],
                lines: vec![],
            },
            Section {
                title: "Skills".into(),
                entries: vec![],
                lines: vec![sourced(
                    "Skills: Excel, SQL, Python (pandas), Looker Studio",
                    &["cv:22"],
                )],
            },
        ],
        ..Default::default()
    }
}

fn faithful_letter() -> LetterDoc {
    LetterDoc {
        greeting: "Dear Brightpath Analytics hiring team,".into(),
        paragraphs: vec![
            vec![
                sourced(
                    "I am applying for the Junior Data Analyst role at Brightpath Analytics.",
                    &["cv:5"],
                ),
                sourced(
                    "For six years I taught maths at Greenfield College in Lagos.",
                    &["cv:5", "cv:8"],
                ),
            ],
            vec![
                sourced(
                    "I built a termly results tracker in Excel that 14 teachers used to spot students falling behind.",
                    &["cv:10"],
                ),
                sourced(
                    "I also wrote SQL queries to produce attendance reports for the principal.",
                    &["cv:11"],
                ),
                sourced(
                    "At the Lagos Food Bank I cleaned donation records in Python and made a monthly dashboard in Looker Studio.",
                    &["cv:14", "cv:15"],
                ),
            ],
        ],
        closing: "Kind regards,".into(),
        signature: "Amara Okafor".into(),
    }
}

// --- check_claims: passing documents ------------------------------------------------------

#[test]
fn faithful_cv_and_letter_pass() {
    let s = sources();
    assert_eq!(check_claims(&faithful_cv().claims(), &s), vec![]);
    assert_eq!(check_claims(&faithful_letter().claims(), &s), vec![]);
}

#[test]
fn faithful_cv_and_letter_have_no_voice_findings() {
    assert_eq!(check_voice(&faithful_cv().claims(), &own_text()), vec![]);
    assert_eq!(
        check_voice(&faithful_letter().claims(), &own_text()),
        vec![]
    );
}

#[test]
fn reworded_but_faithful_bullets_pass() {
    let cases: &[(&str, &[&str])] = &[
        (
            "Taught maths to 13 to 17 year olds in classes of 30 to 35",
            &["cv:9"],
        ),
        (
            "Built an Excel tracker of termly results, used by fourteen teachers",
            &["cv:10"],
        ),
        (
            "Created attendance reports for the principal using SQL queries on the school records database",
            &["cv:11"],
        ),
        (
            "Helped 20 students learn Python basics in a weekly coding club",
            &["cv:12"],
        ),
        (
            "Ran an after-school coding club every week for 20 students, teaching them Python basics",
            &["cv:12"],
        ),
        (
            "Taught Python basics to 20 students in a weekly after-school club",
            &["cv:12"],
        ),
        (
            "Built a monthly dashboard in Looker Studio from cleaned donation records",
            &["cv:15"],
        ),
        (
            "Six years teaching mathematics at secondary level",
            &["cv:5"],
        ),
        (
            "Used pandas and Excel to clean the food bank's donation records",
            &["cv:15"],
        ),
        (
            "Gave Greenfield College's principal attendance reports built with SQL",
            &["cv:8", "cv:11"],
        ),
        (
            "Two years building reports for school leadership",
            &["cv:5"],
        ),
    ];
    for (text, ids) in cases {
        assert_eq!(bullet(text, ids), vec![], "{text}");
    }
}

#[test]
fn answer_backed_claims_pass() {
    assert_eq!(
        bullet(
            "Led the after-school coding club on my own for three years",
            &["cv:12", "answer:a2"]
        ),
        vec![]
    );
    assert_eq!(
        bullet(
            "Cut report prep time by 30% with a dashboard reaching 1,000 families a month",
            &["answer:a3"]
        ),
        vec![]
    );
    assert_eq!(
        check_claims(
            &[claim(
                ClaimKind::Fact,
                "Data Volunteer, Lagos Food Bank, Jan 2023 - 2024",
                &["cv:14", "answer:a1"]
            )],
            &sources()
        ),
        vec![]
    );
}

#[test]
fn month_must_match_a_cited_month() {
    let f = check_claims(
        &[claim(
            ClaimKind::Fact,
            "Data Volunteer, Lagos Food Bank, Mar 2023 - 2024",
            &["cv:14", "answer:a1"],
        )],
        &sources(),
    );
    assert!(mentions(&f, "\"Mar\""), "{f:?}");
}

// --- check_claims: failing documents ------------------------------------------------------

#[test]
fn invented_number_fails() {
    let f = bullet(
        "Built a termly results tracker in Excel used by 14 teachers, cutting marking time by 40%",
        &["cv:10"],
    );
    assert_eq!(f.len(), 1, "{f:?}");
    assert!(mentions(&f, "\"40%\""));
}

#[test]
fn percent_is_not_vouched_by_a_plain_number() {
    // cv:12 says 20 students, not 20 percent.
    assert!(mentions(
        &bullet("Raised coding club attendance by 20%", &["cv:12"]),
        "\"20%\""
    ));
}

#[test]
fn changed_number_fails() {
    let f = bullet(
        "Built a termly results tracker in Excel used by 15 teachers",
        &["cv:10"],
    );
    assert!(mentions(&f, "\"15\""), "{f:?}");
}

#[test]
fn invented_tool_fails() {
    let f = bullet(
        "Wrote SQL and Tableau queries for attendance reports",
        &["cv:11"],
    );
    assert_eq!(f.len(), 1, "{f:?}");
    assert!(mentions(&f, "\"Tableau\"") && mentions(&f, "Nothing the person gave states it"));
}

#[test]
fn negative_answer_does_not_vouch_for_its_question() {
    assert!(mentions(
        &bullet("Built reports in Tableau", &["cv:11", "answer:a4"]),
        "\"Tableau\""
    ));
}

#[test]
fn invented_employer_fails() {
    let f = check_claims(
        &[claim(
            ClaimKind::Fact,
            "Data Volunteer, Acme Corp, 2023 - 2024",
            &["cv:14"],
        )],
        &sources(),
    );
    assert!(
        mentions(&f, "\"Acme\"") && mentions(&f, "\"Corp\""),
        "{f:?}"
    );
}

#[test]
fn invented_date_fails() {
    let f = check_claims(
        &[claim(
            ClaimKind::Fact,
            "Mathematics Teacher, Greenfield College, 2018 - Present",
            &["cv:8"],
        )],
        &sources(),
    );
    assert!(mentions(&f, "\"Present\""), "{f:?}");
}

#[test]
fn unknown_source_ids_fail() {
    let f = bullet(
        "Taught maths to classes of 30 to 35 students",
        &["cv:99", "answer:nope", "linkedin:3", "cv:3"],
    );
    assert!(mentions(&f, "\"cv:99\" does not exist"), "{f:?}");
    assert!(mentions(&f, "\"answer:nope\" does not exist"));
    assert!(mentions(&f, "\"linkedin:3\" is not a valid source id"));
    assert!(mentions(&f, "\"cv:3\" is an empty line"));
}

#[test]
fn claim_without_source_fails() {
    let f = bullet("Taught maths to classes of 30 to 35 students", &[]);
    assert_eq!(f.len(), 1);
    assert!(mentions(&f, "cites no source"));
}

#[test]
fn fact_from_another_line_fails_and_names_that_line() {
    let f = bullet(
        "Taught maths to classes of 30 to 35 students using Excel",
        &["cv:9"],
    );
    assert_eq!(f.len(), 1, "{f:?}");
    assert!(mentions(
        &f,
        "\"Excel\" is not in the cited sources (cv:9). It appears in cv:10"
    ));
}

#[test]
fn frame_naming_another_company_fails() {
    let letter = LetterDoc {
        greeting: "Dear Lagos Food Bank team,".into(),
        closing: "Kind regards,".into(),
        signature: "Amara Okafor".into(),
        ..Default::default()
    };
    let f = check_claims(&letter.claims(), &sources());
    assert!(f.iter().all(|f| f.path == "greeting"), "{f:?}");
    assert!(mentions(&f, "\"Lagos\"") && mentions(&f, "\"Food\"") && mentions(&f, "\"Bank\""));
}

#[test]
fn letter_sentence_may_name_the_job_but_not_other_companies() {
    assert_eq!(
        sentence(
            "I want to join Brightpath Analytics as a Junior Data Analyst.",
            &["cv:5"]
        ),
        vec![]
    );
    assert!(mentions(
        &sentence(
            "I want to join Brightpath Analytics, a partner of Microsoft.",
            &["cv:5"]
        ),
        "\"Microsoft\""
    ));
}

#[test]
fn number_parsing_normalises() {
    let keys = |t: &str| {
        numbers_in(t, true)
            .into_iter()
            .map(|n| n.key)
            .collect::<Vec<_>>()
    };
    assert_eq!(keys("1,000"), ["1000"]);
    assert_eq!(keys("30%"), keys("30 percent"));
    assert_eq!(keys("thirty percent"), ["30%"]);
    assert_eq!(keys("$5k"), keys("5,000"));
    assert_eq!(keys("twenty-five"), ["25"]);
    assert!(numbers_in("one of the teachers", false).is_empty());
}

// --- check_voice ------------------------------------------------------------------------

fn voice(kind: ClaimKind, text: &str) -> Vec<Finding> {
    check_voice(&[claim(kind, text, &["cv:10"])], &own_text())
}

#[test]
fn stock_words_fire_and_own_words_are_exempt() {
    assert!(mentions(
        &voice(
            ClaimKind::Bullet,
            "Leveraged Excel to build a termly tracker"
        ),
        "\"leveraged\""
    ));
    assert!(mentions(
        &voice(ClaimKind::Sentence, "I am a results-driven team player."),
        "\"results-driven\""
    ));
    assert_eq!(
        voice(ClaimKind::Bullet, "Used Excel to build a termly tracker"),
        vec![]
    );
    let own = format!("{}\n[23] Leveraged Excel for everything.", own_text());
    assert_eq!(
        check_voice(
            &[claim(
                ClaimKind::Bullet,
                "Leveraged Excel to build a termly tracker",
                &[]
            )],
            &own
        ),
        vec![]
    );
}

#[test]
fn letter_stock_lines_fire_only_in_sentences() {
    assert!(mentions(
        &voice(
            ClaimKind::Sentence,
            "I am writing to express my interest in the role."
        ),
        "stock cover-letter line"
    ));
    assert!(mentions(
        &voice(
            ClaimKind::Sentence,
            "I believe I would be a great fit for your team."
        ),
        "stock cover-letter line"
    ));
    assert_eq!(
        voice(
            ClaimKind::Sentence,
            "I want to bring my school reporting work to your analytics team."
        ),
        vec![]
    );
}

#[test]
fn chatbot_phrases_fire() {
    assert!(mentions(
        &voice(ClaimKind::Sentence, "I hope this helps!"),
        "chat-assistant"
    ));
    assert!(mentions(
        &voice(ClaimKind::Frame, "Let me know if you want changes."),
        "chat-assistant"
    ));
    assert_eq!(voice(ClaimKind::Frame, "Kind regards,"), vec![]);
}

#[test]
fn dashes_fire_in_prose_but_not_in_ranges() {
    assert!(mentions(
        &voice(ClaimKind::Sentence, "I taught maths \u{2014} and loved it."),
        "em dash"
    ));
    assert!(mentions(
        &voice(
            ClaimKind::Bullet,
            "Built a tracker \u{2013} used by 14 teachers"
        ),
        "en dash"
    ));
    assert!(mentions(
        &voice(ClaimKind::Sentence, "I taught maths - and data."),
        "spaced hyphen"
    ));
    assert_eq!(
        voice(
            ClaimKind::Bullet,
            "Taught students aged 13\u{2013}17 from 2018 \u{2013} 2024"
        ),
        vec![]
    );
    assert_eq!(
        voice(
            ClaimKind::Sentence,
            "I taught there from 2018 - 2024 and from Jan 2020 \u{2014} Present ran the club."
        ),
        vec![]
    );
    assert_eq!(
        voice(
            ClaimKind::Fact,
            "Mathematics Teacher, Greenfield College, 2018 \u{2014} 2024"
        ),
        vec![]
    );
}

#[test]
fn not_just_fires() {
    assert!(mentions(
        &voice(
            ClaimKind::Sentence,
            "I was not just a teacher but a builder of tools."
        ),
        "not just X but Y"
    ));
    assert_eq!(
        voice(
            ClaimKind::Sentence,
            "I taught maths and built tools for teachers."
        ),
        vec![]
    );
}

#[test]
fn placeholders_fire() {
    assert!(mentions(
        &voice(ClaimKind::Sentence, "I would love to join [Company Name]."),
        "\"[Company Name]\""
    ));
    assert!(mentions(
        &voice(ClaimKind::Frame, "Dear {{hiring_manager}},"),
        "placeholder"
    ));
    assert_eq!(
        voice(ClaimKind::Bullet, "Cleaned records in Python (pandas)"),
        vec![]
    );
}

#[test]
fn hidden_characters_fire() {
    assert!(mentions(
        &voice(ClaimKind::Fact, "Excel,\u{200B} SQL"),
        "zero-width"
    ));
    assert_eq!(voice(ClaimKind::Fact, "Excel, SQL"), vec![]);
}

#[test]
fn labels_are_fine_in_bullets_but_not_in_sentences() {
    assert_eq!(voice(ClaimKind::Fact, "Skills: Excel, SQL"), vec![]);
    assert_eq!(
        voice(ClaimKind::Bullet, "Tools: Excel, SQL and Looker Studio"),
        vec![]
    );
    assert!(mentions(
        &voice(
            ClaimKind::Sentence,
            "Experience: I taught maths for six years."
        ),
        "label"
    ));
}

#[test]
fn repeated_opening_verb_fires_on_three_bullets() {
    let entry = |texts: &[&str]| -> Vec<Claim> {
        texts
            .iter()
            .enumerate()
            .map(|(i, t)| Claim {
                path: format!("sections[0].entries[0].bullets[{i}]"),
                text: t.to_string(),
                sources: vec![],
                kind: ClaimKind::Bullet,
            })
            .collect()
    };
    let three = entry(&[
        "Built a tracker",
        "Built reports",
        "Wrote SQL",
        "Built a club",
    ]);
    let f = check_voice(&three, &own_text());
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(f[0].path, "sections[0].entries[0].bullets[3]");
    assert_eq!(
        check_voice(
            &entry(&["Built a tracker", "Built reports", "Wrote SQL"]),
            &own_text()
        ),
        vec![]
    );
    let own = format!("{}\n[30] Built a\n[31] Built b\n[32] Built c", own_text());
    assert_eq!(check_voice(&three, &own), vec![]);
    // Bullets of different entries are counted apart.
    let mut split = entry(&["Built a tracker", "Built reports"]);
    split.push(Claim {
        path: "sections[0].entries[1].bullets[0]".into(),
        text: "Built a club".into(),
        sources: vec![],
        kind: ClaimKind::Bullet,
    });
    assert_eq!(check_voice(&split, &own_text()), vec![]);
}

#[test]
fn load_reads_cv_lines_and_answers() {
    let dir = std::env::temp_dir().join(format!("jsa-checks-load-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("cv.md"), "[1] Amara Okafor\n[2] \n[3] SKILLS\n").unwrap();
    std::fs::write(dir.join("answers.json"), r#"[{"id":"q1","question":"Q?","answer":"A.","date":"2026-12-01","job_id":null},{"id":7,"question":"","answer":"B"}]"#).unwrap();
    let s = Sources::load(&dir, "Co", "Title").unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(s.cv_lines, ["Amara Okafor", "", "SKILLS"]);
    assert_eq!(
        s.answers.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        ["q1", "7"]
    );
    assert!(
        Sources::load(&fixtures(), "Co", "Title")
            .unwrap()
            .answers
            .is_empty()
    );
}

// --- review holes: false claims that must fail ----------------------------------------------

/// The fixture CV with extra lines from 23 on, for cases the fixture does not cover.
fn with_lines(extra: &[&str]) -> Sources {
    let mut s = sources();
    s.cv_lines.extend(extra.iter().map(|l| l.to_string()));
    s
}

fn check_with(s: &Sources, kind: ClaimKind, text: &str, ids: &[&str]) -> Vec<Finding> {
    check_claims(&[claim(kind, text, ids)], s)
}

#[test]
fn capitalised_word_at_sentence_start_is_checked() {
    for (text, word) in [
        ("Tableau dashboards for attendance reports", "\"Tableau\""),
        (
            "Google engineer writing SQL queries for attendance reports",
            "\"Google\"",
        ),
        ("Harvard graduate who wrote SQL queries", "\"Harvard\""),
        ("March 2023 volunteered at Lagos Food Bank", "\"March\""),
        (
            "Wrote SQL queries. Tableau dashboards followed.",
            "\"Tableau\"",
        ),
        (
            "Built reports with Tableau: monthly summaries",
            "\"Tableau\"",
        ),
    ] {
        let ids: &[&str] = if word == "\"March\"" {
            &["cv:14"]
        } else {
            &["cv:11"]
        };
        assert!(
            mentions(&bullet(text, ids), word),
            "{text}: {:?}",
            bullet(text, ids)
        );
    }
    assert!(mentions(
        &sentence(
            "Tableau was my main tool for attendance reports.",
            &["cv:11"]
        ),
        "\"Tableau\""
    ));
}

#[test]
fn negative_answers_vouch_for_nothing() {
    let mut s = sources();
    s.answers.push(AnswerSource {
        id: "n1".into(),
        question: "Have you used Tableau?".into(),
        answer: "No, I have never used Tableau.".into(),
    });
    s.answers.push(AnswerSource {
        id: "n2".into(),
        question: "Have you used Tableau?".into(),
        answer: "I have never used Tableau.".into(),
    });
    s.answers.push(AnswerSource {
        id: "n3".into(),
        question: "Have you used Tableau?".into(),
        answer: "Unfortunately, no.".into(),
    });
    for id in ["answer:n1", "answer:n2", "answer:n3"] {
        let f = check_with(
            &s,
            ClaimKind::Bullet,
            "Built reports in Tableau",
            &["cv:11", id],
        );
        assert!(
            mentions(&f, "\"Tableau\" is not in the cited sources")
                && mentions(&f, "Nothing the person gave states it"),
            "{id}: {f:?}"
        );
    }
}

#[test]
fn answer_evidence_is_taken_sentence_by_sentence() {
    let mut s = sources();
    s.answers.push(AnswerSource {
        id: "m1".into(),
        question: "Have you worked with analyzing sales and revenue data in Power BI?".into(),
        answer: "Not sales. At the food bank I tracked monthly donation totals and compared them month to month in the dashboard, for about a year.".into(),
    });
    s.answers.push(AnswerSource {
        id: "y1".into(),
        question: "Have you used Power BI?".into(),
        answer: "Yes, for a year at the food bank.".into(),
    });
    let ev = s.resolve("answer:m1").unwrap();
    assert!(
        ev.contains("tracked monthly donation totals") && !ev.contains("sales"),
        "{ev}"
    );
    assert_eq!(
        check_with(
            &s,
            ClaimKind::Bullet,
            "Tracked monthly donation totals at the food bank and compared them month to month",
            &["answer:m1"]
        ),
        vec![]
    );
    assert!(mentions(
        &check_with(
            &s,
            ClaimKind::Bullet,
            "Analysed donation data in Power BI",
            &["answer:m1"]
        ),
        "\"Power\""
    ));
    assert_eq!(
        check_with(
            &s,
            ClaimKind::Bullet,
            "Used Power BI at the food bank",
            &["answer:y1"]
        ),
        vec![]
    );
}

#[test]
fn letter_may_use_the_job_title_only_as_a_whole() {
    let mut s = sources();
    s.job_title = "Senior Tableau and Snowflake Engineer".into();
    let f = check_with(
        &s,
        ClaimKind::Sentence,
        "I built Tableau and Snowflake dashboards for school attendance reports.",
        &["cv:11"],
    );
    assert!(
        mentions(&f, "\"Tableau\"") && mentions(&f, "\"Snowflake\""),
        "{f:?}"
    );
    assert_eq!(
        check_with(
            &s,
            ClaimKind::Sentence,
            "I am applying for the Senior Tableau and Snowflake Engineer role at Brightpath Analytics.",
            &["cv:5"]
        ),
        vec![]
    );
    assert_eq!(
        check_with(
            &s,
            ClaimKind::Sentence,
            "I would like to join brightpath analytics as a senior tableau & snowflake engineer.",
            &["cv:5"]
        ),
        vec![]
    );
}

#[test]
fn numbers_must_count_the_same_thing() {
    let cases: &[(&str, &[&str], &str)] = &[
        ("Taught 14 students", &["cv:9", "cv:10"], "\"14\""),
        ("Taught 13 classes of 35 students", &["cv:9"], "\"13\""),
        ("Taught 2018 students", &["cv:8", "cv:9"], "\"2018\""),
        (
            "Taught maths to classes of 35+ students",
            &["cv:9"],
            "\"35+\"",
        ),
        (
            "Taught maths to classes of over 35 students",
            &["cv:9"],
            "\"over 35\"",
        ),
        (
            "Saved $1,000 for the food bank",
            &["answer:a3"],
            "\"$1,000\"",
        ),
        ("Managed 30 analysts", &["answer:a3"], "\"30\""),
        (
            "Reached one million families",
            &["answer:a3"],
            "\"one million\"",
        ),
        (
            "Cut report prep time by one hundred percent",
            &["answer:a3"],
            "\"one hundred percent\"",
        ),
        (
            "Built reports for a thousand teachers",
            &["cv:10"],
            "\"a thousand\"",
        ),
        (
            "Taught classes of 30\u{a0}per\u{a0}cent of the school",
            &["cv:9"],
            "\"30",
        ),
        (
            "Taught hundreds of students Python",
            &["cv:12"],
            "\"hundreds of\"",
        ),
    ];
    for (text, ids, needle) in cases {
        let f = bullet(text, ids);
        assert!(mentions(&f, needle), "{text}: {f:?}");
    }
    let s = with_lines(&["Raised £500 for the coding club."]);
    assert!(mentions(
        &check_with(
            &s,
            ClaimKind::Bullet,
            "Raised $500 for the coding club",
            &["cv:23"]
        ),
        "\"$500\""
    ));
    assert_eq!(
        check_with(
            &s,
            ClaimKind::Bullet,
            "Raised 500 pounds for the coding club",
            &["cv:23"]
        ),
        vec![]
    );
}

// --- review holes: honest claims that must pass ----------------------------------------------

#[test]
fn number_variants_pass() {
    let s = with_lines(&[
        "Tutored 200 students in exam maths.",
        "Coordinated 25 volunteers at the food bank.",
    ]);
    assert_eq!(
        bullet(
            "Built a dashboard reaching 1k families a month",
            &["answer:a3"]
        ),
        vec![]
    );
    assert_eq!(
        check_with(
            &s,
            ClaimKind::Bullet,
            "Tutored two hundred students in exam maths",
            &["cv:23"]
        ),
        vec![]
    );
    assert_eq!(
        check_with(
            &s,
            ClaimKind::Bullet,
            "Coordinated twenty\u{a0}five volunteers at the food bank",
            &["cv:24"]
        ),
        vec![]
    );
    assert_eq!(
        check_with(
            &s,
            ClaimKind::Bullet,
            "Coordinated twenty\u{2013}five volunteers at the food bank",
            &["cv:24"]
        ),
        vec![]
    );
    assert_eq!(
        bullet("Cut report prep time by 30\u{a0}per cent", &["answer:a3"]),
        vec![]
    );
}

#[test]
fn fact_variants_pass() {
    let s = with_lines(&[
        "Data Visualization Volunteer, Lagos Community Centre (2022)",
        "Behaviour Tracker in Excel for form tutors",
        "Volunteer, Cr\u{e8}che Caf\u{e9} (2021)",
    ]);
    let fact = |text: &str, ids: &[&str]| check_with(&s, ClaimKind::Fact, text, ids);
    assert_eq!(
        fact("Maths Teacher, Greenfield College, 2018 - 2024", &["cv:8"]),
        vec![]
    );
    assert_eq!(fact("SQL Query", &["cv:11"]), vec![]);
    assert_eq!(
        fact(
            "Data Visualisation Volunteer, Lagos Community Center, 2022",
            &["cv:23"]
        ),
        vec![]
    );
    assert_eq!(fact("Behavior Tracker", &["cv:24"]), vec![]);
    assert_eq!(
        fact("B.Sc. Mathematics, University of Lagos, 2017", &["cv:18"]),
        vec![]
    );
    assert_eq!(
        fact("Programming Languages: Python, SQL", &["cv:22"]),
        vec![]
    );
    assert_eq!(
        fact("Technical Skills: Excel, SQL, Looker Studio", &["cv:22"]),
        vec![]
    );
    assert_eq!(
        fact("Volunteer, Cre\u{300}che Cafe\u{301}, 2021", &["cv:25"]),
        vec![]
    );
    assert_eq!(
        bullet(
            "Built a termly results tracker (e.g. Excel) used by 14 teachers",
            &["cv:10"]
        ),
        vec![]
    );
    assert_eq!(
        bullet(
            "Coding club: Taught Python basics to 20 students every week",
            &["cv:12"]
        ),
        vec![]
    );
}

#[test]
fn honest_lines_from_other_kinds_of_work_pass() {
    let s = with_lines(&[
        "Drove a 7.5t van on multi-drop routes across Leeds.",
        "Recorded 12-lead ECGs for patients on the cardiac ward.",
        "Followed up qualified leads from the website for the sales team.",
        "Ran bookkeeping for 40 business owners.",
        "Shift supervisor at Tesco, Leeds (2019 - 2022)",
        "Swam 50m in the club gala.",
        "Dispensed medicines to patients on the ward.",
    ]);
    let cases: &[(ClaimKind, &str, &[&str])] = &[
        (
            ClaimKind::Bullet,
            "Drove a 7.5t van on multi-drop routes across Leeds",
            &["cv:23"],
        ),
        (
            ClaimKind::Bullet,
            "Recording 12-lead ECGs for patients on the cardiac ward",
            &["cv:24"],
        ),
        (
            ClaimKind::Bullet,
            "Followed up qualified leads from the website",
            &["cv:25"],
        ),
        (
            ClaimKind::Bullet,
            "Kept the books for 40 business owners",
            &["cv:26"],
        ),
        (
            ClaimKind::Fact,
            "Shift supervisor, Tesco, Leeds, 2019 - 2022",
            &["cv:27"],
        ),
        (
            ClaimKind::Bullet,
            "Swam 50 metres in the club gala",
            &["cv:28"],
        ),
        (
            ClaimKind::Bullet,
            "Dispenses medicines to patients on the ward",
            &["cv:29"],
        ),
    ];
    for (kind, text, ids) in cases {
        assert_eq!(check_with(&s, *kind, text, ids), vec![], "{text}");
    }
}

#[test]
fn number_units_and_ranges() {
    let keys = |t: &str| {
        numbers_in(t, true)
            .into_iter()
            .map(|n| n.key)
            .collect::<Vec<_>>()
    };
    assert_eq!(keys("a 50m pool"), ["50"]);
    assert_eq!(keys("a £2m budget"), ["2000000"]);
    assert_eq!(keys("2m users"), ["2000000"]);
    assert_eq!(keys("30-40%"), ["30%", "40%"]);
    assert_eq!(keys("£5-10k"), ["5000", "10000"]);
    assert_eq!(numbers_in("£5 to 10", true)[1].currency, Some('£'));
    assert_eq!(keys(&"hundred ".repeat(12)), [u64::MAX.to_string()]);
    let s = with_lines(&["Coordinated 50 hospital staff on night shifts."]);
    assert!(mentions(
        &check_with(
            &s,
            ClaimKind::Bullet,
            "Coordinated 50 hospital beds on night shifts",
            &["cv:23"]
        ),
        "\"50\""
    ));
}

#[test]
fn stem_keeps_non_ascii_letters() {
    assert_eq!(stem("planned"), "plan");
    assert_eq!(stem("ﬀﬀ"), fold("ﬀﬀ"));
    assert_eq!(stem("caféé"), fold("caféé"));
}

#[test]
fn long_job_title_does_not_panic() {
    let mut s = sources();
    s.job_title = "Senior ".repeat(3_000);
    assert!(
        Regex::new(&format!(
            r"(?i)\b{}\b",
            vec!["Senior"; 3_000].join(r"[^\p{L}\p{N}]+")
        ))
        .is_err(),
        "the title must be too long for a regex"
    );
    assert_eq!(
        check_with(&s, ClaimKind::Sentence, "I taught maths.", &["cv:9"]),
        vec![]
    );
}

#[test]
fn answers_keep_abbreviations_and_what_comes_before_without() {
    let mut s = sources();
    s.answers.push(AnswerSource {
        id: "st".into(),
        question: "Where did you train?".into(),
        answer: "I did not train at St. Mary's Hospital.".into(),
    });
    s.answers.push(AnswerSource {
        id: "au".into(),
        question: "Have you run stock audits?".into(),
        answer: "Yes, I ran the monthly stock audit without any audit issues.".into(),
    });
    assert!(!s.resolve("answer:st").unwrap().contains("Mary"));
    let ev = s.resolve("answer:au").unwrap();
    assert!(
        ev.contains("monthly stock audit") && ev.contains("Have you run stock audits?"),
        "{ev}"
    );
}

#[test]
fn cv_heading_is_not_the_name() {
    let mut s = sources();
    s.cv_lines.insert(0, "CURRICULUM VITAE".into());
    let letter = LetterDoc {
        greeting: "Dear Brightpath Analytics team,".into(),
        closing: "Kind regards,".into(),
        signature: "Amara Okafor".into(),
        ..Default::default()
    };
    assert_eq!(check_claims(&letter.claims(), &s), vec![]);
}

#[test]
fn bracketed_text_from_the_cv_is_not_a_placeholder() {
    let own = format!(
        "{}\n[23] BSc Nursing [Adult] [Hons], Band 6 [Band 6]",
        own_text()
    );
    let claims = [
        claim(ClaimKind::Fact, "BSc Nursing [Adult] [Hons]", &["cv:23"]),
        claim(ClaimKind::Bullet, "Staff nurse [Band 6]", &["cv:23"]),
    ];
    assert_eq!(check_voice(&claims, &own), vec![]);
    assert!(mentions(
        &check_voice(
            &[claim(
                ClaimKind::Sentence,
                "I would love to join [Company].",
                &[]
            )],
            &own
        ),
        "\"[Company]\""
    ));
}

#[test]
fn other_section_titles_are_checked_against_the_whole_cv() {
    let s = with_lines(&["CLINICAL PLACEMENTS"]);
    let cv = |title: &str| CvDoc {
        sections: vec![Section {
            title: title.into(),
            lines: vec![sourced(
                "Google Data Analytics Certificate (2023)",
                &["cv:19"],
            )],
            ..Default::default()
        }],
        ..faithful_cv()
    };
    let f = check_claims(&cv("Certifications: CPA").claims(), &s);
    assert!(
        f.len() == 1 && f[0].path == "sections[0].title" && mentions(&f, "\"CPA\""),
        "{f:?}"
    );
    for title in [
        "Certifications",
        "Clinical Placements",
        "Data Volunteering",
        "Certifications: Google",
        "Formation et certifications",
    ] {
        assert_eq!(check_claims(&cv(title).claims(), &s), vec![], "{title}");
    }
    assert!(mentions(
        &check_claims(&cv("Harvard Courses").claims(), &s),
        "\"Harvard\""
    ));
    assert!(mentions(
        &check_claims(&cv("Experience (10 years)").claims(), &s),
        "\"10\""
    ));
}

#[test]
fn a_yes_to_several_things_vouches_for_what_the_answer_names() {
    let mut s = sources();
    for (id, answer) in [
        ("bare", "Yes."),
        ("context", "Yes, for two years at the food bank."),
        ("one", "Yes, Looker."),
        ("other", "Yes, Metabase mostly."),
        ("all", "Yes, I have used all three."),
    ] {
        s.answers.push(AnswerSource {
            id: id.into(),
            question: "Have you used Tableau, Power BI or Looker?".into(),
            answer: answer.into(),
        });
    }
    s.answers.push(AnswerSource {
        id: "single".into(),
        question: "Have you used Power BI?".into(),
        answer: "Yes, at Lagos Food Bank for a year.".into(),
    });
    let check =
        |text: &str, id: &str| check_with(&s, ClaimKind::Bullet, text, &[&format!("answer:{id}")]);
    for id in ["bare", "context", "all"] {
        assert_eq!(check("Built dashboards in Tableau", id), vec![], "{id}");
    }
    assert_eq!(check("Built dashboards in Looker", "one"), vec![]);
    assert!(mentions(
        &check("Built dashboards in Tableau", "one"),
        "\"Tableau\""
    ));
    assert_eq!(check("Built dashboards in Metabase", "other"), vec![]);
    assert!(mentions(
        &check("Built dashboards in Tableau", "other"),
        "\"Tableau\""
    ));
    // A question about one thing: a yes vouches for it whatever else the answer says.
    assert_eq!(
        check_with(
            &s,
            ClaimKind::Bullet,
            "Used Power BI at Lagos Food Bank",
            &["answer:single"]
        ),
        vec![]
    );
}

#[test]
fn more_ways_to_say_no() {
    let mut s = sources();
    for (i, answer) in [
        "I lack experience with Tableau.",
        "I am unable to use Tableau.",
        "I'm still learning Tableau.",
        "Not yet, but Tableau is next.",
        "I haven't used Tableau.",
        "Never used Tableau.",
    ]
    .iter()
    .enumerate()
    {
        s.answers.push(AnswerSource {
            id: format!("no{i}"),
            question: "Have you used Tableau?".into(),
            answer: answer.to_string(),
        });
        let f = check_with(
            &s,
            ClaimKind::Bullet,
            "Built reports in Tableau",
            &["cv:11", &format!("answer:no{i}")],
        );
        assert!(mentions(&f, "\"Tableau\""), "{answer}: {f:?}");
    }
}

#[test]
fn a_greeting_may_name_someone_the_posting_names() {
    let mut s = sources();
    let greet = |s: &Sources| check_with(s, ClaimKind::Frame, "Dear Sarah Jenkins,", &[]);
    assert!(!greet(&s).is_empty(), "a name from nowhere is flagged");
    s.job_posting = "Send your CV to Sarah Jenkins, our data lead.".into();
    assert!(greet(&s).is_empty(), "{:?}", greet(&s));
    // Only the greeting: a closing sentence still names only the company and the job.
    assert!(
        !check_with(
            &s,
            ClaimKind::ClosingSentence,
            "I would love to meet Sarah Jenkins.",
            &[]
        )
        .is_empty()
    );
}

#[test]
fn greetings_and_closings_in_other_languages() {
    let s = sources();
    for (greeting, closing) in [
        ("Madame, Monsieur,", "Cordialement,"),
        (
            "Mesdames, Messieurs,",
            "Je vous prie d'agréer, Madame, Monsieur, l'expression de mes salutations distinguées.",
        ),
        (
            "Chère équipe de Brightpath Analytics,",
            "Bien cordialement,",
        ),
        ("Sehr geehrte Damen und Herren,", "Mit freundlichen Grüßen,"),
        ("Liebes Brightpath Analytics Team,", "Beste Grüße,"),
        ("Estimados señores:", "Atentamente,"),
        ("A quien corresponda:", "Un cordial saludo,"),
        ("Prezados senhores,", "Atenciosamente,"),
        ("Exmos. Senhores,", "Com os melhores cumprimentos,"),
        (
            "Gentile Responsabile delle Risorse Umane,",
            "Cordiali saluti,",
        ),
        ("Spett.le Brightpath Analytics,", "Distinti saluti,"),
        ("Geachte heer/mevrouw,", "Met vriendelijke groet,"),
        ("Geachte selectiecommissie,", "Hoogachtend,"),
    ] {
        let letter = LetterDoc {
            greeting: greeting.into(),
            closing: closing.into(),
            ..faithful_letter()
        };
        assert_eq!(
            check_claims(&letter.claims(), &s),
            vec![],
            "{greeting} / {closing}"
        );
    }
    let letter = LetterDoc {
        greeting: "Madame, Monsieur de Google,".into(),
        ..faithful_letter()
    };
    assert!(mentions(&check_claims(&letter.claims(), &s), "\"Google\""));
}

#[test]
fn one_plain_closing_sentence_may_cite_nothing() {
    let s = sources();
    let ending = |last: &str| {
        let mut letter = faithful_letter();
        letter.paragraphs.push(vec![sourced(last, &[])]);
        check_claims(&letter.claims(), &s)
    };
    for last in [
        "I would welcome the chance to talk about the role.",
        "I would welcome the chance to talk about the Junior Data Analyst role at Brightpath Analytics.",
        "Thank you for reading.",
        "Please get in touch at any time.",
        "I look forward to hearing from you.",
    ] {
        assert_eq!(ending(last), vec![], "{last}");
    }
    let f =
        ending("I would welcome the chance to tell you about my 6 years at Greenfield College.");
    assert!(
        mentions(&f, "\"6\"") && mentions(&f, "\"Greenfield\"") && mentions(&f, "cite cv:8"),
        "{f:?}"
    );
    assert!(mentions(
        &ending("I look forward to putting my CPA to work."),
        "\"CPA\""
    ));
    // Only the last sentence, and only when it cites nothing.
    let mut letter = faithful_letter();
    letter.paragraphs[0].insert(1, sourced("I would welcome the chance to talk.", &[]));
    assert!(mentions(
        &check_claims(&letter.claims(), &s),
        "cites no source"
    ));
    // It is still a letter sentence for the voice check.
    let mut letter = faithful_letter();
    letter.paragraphs.push(vec![sourced(
        "Thank you for your time and consideration.",
        &[],
    )]);
    assert!(mentions(
        &check_voice(&letter.claims(), &own_text()),
        "stock cover-letter line"
    ));
}

#[test]
fn joiners_stay_in_scripts_that_need_them() {
    for text in [
        "می\u{200C}خواهم",
        "کتاب\u{200C}ها",
        "क्\u{200D}ष",
        "ক্\u{200C}ষ",
        "مدرس رياضيات\u{200F} 2018",
        "\u{200E}+234 800 000 0000 مدرس",
        "מורה\u{200F} (2018)",
    ] {
        assert_eq!(voice(ClaimKind::Fact, text), vec![], "{text:?}");
    }
    for text in [
        "Excel,\u{200C} SQL",
        "Excel\u{200D}",
        "Excel\u{200E} SQL",
        "می\u{200B}خواهم",
        "کتاب\u{FEFF}ها",
        "क्\u{2060}ष",
    ] {
        assert!(
            mentions(&voice(ClaimKind::Fact, text), "zero-width"),
            "{text:?}"
        );
    }
}

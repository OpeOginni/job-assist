use super::*;
use jsa_doc::{CvDoc, Entry, LetterDoc, Section, Sourced};
use std::path::PathBuf;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn sources() -> Sources {
    let mut s = Sources::load(&fixtures(), "Brightpath Analytics", "Junior Data Analyst").unwrap();
    s.answers.push(AnswerSource { id: "a1".into(), question: "When did you start at the food bank?".into(), answer: "I started volunteering there in January 2023.".into() });
    s.answers.push(AnswerSource { id: "a2".into(), question: "Did you run the coding club alone?".into(), answer: "Yes, I led the coding club on my own for three years.".into() });
    s.answers.push(AnswerSource { id: "a3".into(), question: "What did the dashboard change?".into(), answer: "It cut report prep time by 30 percent and reached 1000 families a month.".into() });
    s.answers.push(AnswerSource { id: "a4".into(), question: "Have you used Tableau?".into(), answer: "No, never.".into() });
    s
}

fn own_text() -> String {
    std::fs::read_to_string(fixtures().join("cv.md")).unwrap()
}

fn sourced(text: &str, ids: &[&str]) -> Sourced {
    Sourced { text: text.into(), sources: ids.iter().map(|s| s.to_string()).collect() }
}

fn claim(kind: ClaimKind, text: &str, ids: &[&str]) -> Claim {
    Claim { path: "x".into(), text: text.into(), sources: ids.iter().map(|s| s.to_string()).collect(), kind }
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
        contact: vec![sourced("Lagos, Nigeria", &["cv:2"]), sourced("amara.okafor@example.com", &["cv:2"]), sourced("+234 800 000 0000", &["cv:2"])],
        summary: vec![sourced("Maths teacher moving into data analysis, with two years of building reports for school leadership.", &["cv:5"])],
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
                            sourced("Built a termly results tracker in Excel that 14 teachers used to spot students falling behind", &["cv:10"]),
                            sourced("Wrote SQL queries against the school records database for the principal's attendance reports", &["cv:11"]),
                            sourced("Ran a weekly after-school coding club, teaching Python basics to 20 students", &["cv:12"]),
                            sourced("Taught maths to classes of 30-35 students aged 13-17", &["cv:9"]),
                        ],
                    },
                    Entry {
                        title: "Data Volunteer".into(),
                        org: "Lagos Food Bank".into(),
                        dates: "2023 – 2024".into(),
                        sources: vec!["cv:14".into()],
                        bullets: vec![
                            sourced("Cleaned donation records with Excel and Python (pandas)", &["cv:15"]),
                            sourced("Produced a monthly Looker Studio dashboard of donations", &["cv:15"]),
                        ],
                    },
                ],
                lines: vec![],
            },
            Section {
                title: "Education".into(),
                entries: vec![
                    Entry { title: "BSc Mathematics".into(), org: "University of Lagos".into(), dates: "2017".into(), sources: vec!["cv:18".into()], bullets: vec![] },
                    Entry { title: "Google Data Analytics Certificate".into(), org: String::new(), dates: "2023".into(), sources: vec!["cv:19".into()], bullets: vec![] },
                ],
                lines: vec![],
            },
            Section { title: "Skills".into(), entries: vec![], lines: vec![sourced("Skills: Excel, SQL, Python (pandas), Looker Studio", &["cv:22"])] },
        ],
    }
}

fn faithful_letter() -> LetterDoc {
    LetterDoc {
        greeting: "Dear Brightpath Analytics hiring team,".into(),
        paragraphs: vec![
            vec![
                sourced("I am applying for the Junior Data Analyst role at Brightpath Analytics.", &["cv:5"]),
                sourced("For six years I taught maths at Greenfield College in Lagos.", &["cv:5", "cv:8"]),
            ],
            vec![
                sourced("I built a termly results tracker in Excel that 14 teachers used to spot students falling behind.", &["cv:10"]),
                sourced("I also wrote SQL queries to produce attendance reports for the principal.", &["cv:11"]),
                sourced("At the Lagos Food Bank I cleaned donation records in Python and made a monthly dashboard in Looker Studio.", &["cv:14", "cv:15"]),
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
    assert_eq!(check_voice(&faithful_letter().claims(), &own_text()), vec![]);
}

#[test]
fn reworded_but_faithful_bullets_pass() {
    let cases: &[(&str, &[&str])] = &[
        ("Taught maths to 13 to 17 year olds in classes of 30 to 35", &["cv:9"]),
        ("Built an Excel tracker of termly results, used by fourteen teachers", &["cv:10"]),
        ("Created attendance reports for the principal using SQL queries on the school records database", &["cv:11"]),
        ("Helped 20 students learn Python basics in a weekly coding club", &["cv:12"]),
        ("Ran an after-school coding club every week for 20 students, teaching them Python basics", &["cv:12"]),
        ("Taught Python basics to 20 students in a weekly after-school club", &["cv:12"]),
        ("Built a monthly dashboard in Looker Studio from cleaned donation records", &["cv:15"]),
        ("Six years teaching mathematics at secondary level", &["cv:5"]),
        ("Used pandas and Excel to clean the food bank's donation records", &["cv:15"]),
        ("Gave Greenfield College's principal attendance reports built with SQL", &["cv:8", "cv:11"]),
        ("Two years building reports for school leadership", &["cv:5"]),
    ];
    for (text, ids) in cases {
        assert_eq!(bullet(text, ids), vec![], "{text}");
    }
}

#[test]
fn answer_backed_claims_pass() {
    assert_eq!(bullet("Led the after-school coding club on my own for three years", &["cv:12", "answer:a2"]), vec![]);
    assert_eq!(bullet("Cut report prep time by 30% with a dashboard reaching 1,000 families a month", &["answer:a3"]), vec![]);
    assert_eq!(check_claims(&[claim(ClaimKind::Fact, "Data Volunteer, Lagos Food Bank, Jan 2023 - 2024", &["cv:14", "answer:a1"])], &sources()), vec![]);
}

#[test]
fn month_must_match_a_cited_month() {
    let f = check_claims(&[claim(ClaimKind::Fact, "Data Volunteer, Lagos Food Bank, Mar 2023 - 2024", &["cv:14", "answer:a1"])], &sources());
    assert!(mentions(&f, "\"Mar\""), "{f:?}");
}

// --- check_claims: failing documents ------------------------------------------------------

#[test]
fn invented_number_fails() {
    let f = bullet("Built a termly results tracker in Excel used by 14 teachers, cutting marking time by 40%", &["cv:10"]);
    assert_eq!(f.len(), 1, "{f:?}");
    assert!(mentions(&f, "\"40%\""));
}

#[test]
fn percent_is_not_vouched_by_a_plain_number() {
    // cv:12 says 20 students, not 20 percent.
    assert!(mentions(&bullet("Raised coding club attendance by 20%", &["cv:12"]), "\"20%\""));
}

#[test]
fn changed_number_fails() {
    let f = bullet("Built a termly results tracker in Excel used by 15 teachers", &["cv:10"]);
    assert!(mentions(&f, "\"15\""), "{f:?}");
}

#[test]
fn invented_tool_fails() {
    let f = bullet("Wrote SQL and Tableau queries for attendance reports", &["cv:11"]);
    assert_eq!(f.len(), 1, "{f:?}");
    assert!(mentions(&f, "\"Tableau\"") && mentions(&f, "Nothing the person gave states it"));
}

#[test]
fn negative_answer_does_not_vouch_for_its_question() {
    assert!(mentions(&bullet("Built reports in Tableau", &["cv:11", "answer:a4"]), "\"Tableau\""));
}

#[test]
fn invented_employer_fails() {
    let f = check_claims(&[claim(ClaimKind::Fact, "Data Volunteer, Acme Corp, 2023 - 2024", &["cv:14"])], &sources());
    assert!(mentions(&f, "\"Acme\"") && mentions(&f, "\"Corp\""), "{f:?}");
}

#[test]
fn invented_date_fails() {
    let f = check_claims(&[claim(ClaimKind::Fact, "Mathematics Teacher, Greenfield College, 2018 - Present", &["cv:8"])], &sources());
    assert!(mentions(&f, "\"Present\""), "{f:?}");
}

#[test]
fn unknown_source_ids_fail() {
    let f = bullet("Taught maths to classes of 30 to 35 students", &["cv:99", "answer:nope", "linkedin:3", "cv:3"]);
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
fn inflated_verb_fails() {
    let f = bullet("Led a weekly after-school coding club teaching Python basics to 20 students", &["cv:12"]);
    assert!(mentions(&f, "\"Led\" claims more ownership than the cited source cv:12"), "{f:?}");
    let f = bullet("Managed the termly results tracker in Excel used by 14 teachers", &["cv:10"]);
    assert!(mentions(&f, "\"Managed\""), "{f:?}");
    let f = sentence("At Greenfield College I led the after-school coding club.", &["cv:8", "cv:12"]);
    assert!(mentions(&f, "\"led\""), "{f:?}");
}

#[test]
fn verbs_that_are_not_inflation_pass() {
    // A job title, not a verb.
    assert_eq!(bullet("Lead teacher for the after-school coding club", &["cv:12"]), vec![]);
    // Causation, not ownership.
    assert_eq!(bullet("Built a termly results tracker that led to 14 teachers spotting students falling behind", &["cv:10"]), vec![]);
}

#[test]
fn fact_from_another_line_fails_and_names_that_line() {
    let f = bullet("Taught maths to classes of 30 to 35 students using Excel", &["cv:9"]);
    assert_eq!(f.len(), 1, "{f:?}");
    assert!(mentions(&f, "\"Excel\" is not in the cited sources (cv:9). It appears in cv:10"));
}

#[test]
fn frame_naming_another_company_fails() {
    let letter = LetterDoc { greeting: "Dear Lagos Food Bank team,".into(), closing: "Kind regards,".into(), signature: "Amara Okafor".into(), ..Default::default() };
    let f = check_claims(&letter.claims(), &sources());
    assert!(f.iter().all(|f| f.path == "greeting"), "{f:?}");
    assert!(mentions(&f, "\"Lagos\"") && mentions(&f, "\"Food\"") && mentions(&f, "\"Bank\""));
}

#[test]
fn letter_sentence_may_name_the_job_but_not_other_companies() {
    assert_eq!(sentence("I want to join Brightpath Analytics as a Junior Data Analyst.", &["cv:5"]), vec![]);
    assert!(mentions(&sentence("I want to join Brightpath Analytics, a partner of Microsoft.", &["cv:5"]), "\"Microsoft\""));
}

#[test]
fn number_parsing_normalises() {
    let keys = |t: &str| numbers_in(t, true).into_iter().map(|(k, _)| k).collect::<Vec<_>>();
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
    assert!(mentions(&voice(ClaimKind::Bullet, "Leveraged Excel to build a termly tracker"), "\"leveraged\""));
    assert!(mentions(&voice(ClaimKind::Sentence, "I am a results-driven team player."), "\"results-driven\""));
    assert_eq!(voice(ClaimKind::Bullet, "Used Excel to build a termly tracker"), vec![]);
    let own = format!("{}\n[23] Leveraged Excel for everything.", own_text());
    assert_eq!(check_voice(&[claim(ClaimKind::Bullet, "Leveraged Excel to build a termly tracker", &[])], &own), vec![]);
}

#[test]
fn letter_stock_lines_fire_only_in_sentences() {
    assert!(mentions(&voice(ClaimKind::Sentence, "I am writing to express my interest in the role."), "stock cover-letter line"));
    assert!(mentions(&voice(ClaimKind::Sentence, "I believe I would be a great fit for your team."), "stock cover-letter line"));
    assert_eq!(voice(ClaimKind::Sentence, "I want to bring my school reporting work to your analytics team."), vec![]);
}

#[test]
fn chatbot_phrases_fire() {
    assert!(mentions(&voice(ClaimKind::Sentence, "I hope this helps!"), "chat-assistant"));
    assert!(mentions(&voice(ClaimKind::Frame, "Let me know if you want changes."), "chat-assistant"));
    assert_eq!(voice(ClaimKind::Frame, "Kind regards,"), vec![]);
}

#[test]
fn dashes_fire_in_prose_but_not_in_ranges() {
    assert!(mentions(&voice(ClaimKind::Sentence, "I taught maths \u{2014} and loved it."), "em dash"));
    assert!(mentions(&voice(ClaimKind::Bullet, "Built a tracker \u{2013} used by 14 teachers"), "en dash"));
    assert!(mentions(&voice(ClaimKind::Sentence, "I taught maths - and data."), "spaced hyphen"));
    assert_eq!(voice(ClaimKind::Bullet, "Taught students aged 13\u{2013}17 from 2018 \u{2013} 2024"), vec![]);
    assert_eq!(voice(ClaimKind::Sentence, "I taught there from 2018 - 2024 and from Jan 2020 \u{2014} Present ran the club."), vec![]);
    assert_eq!(voice(ClaimKind::Fact, "Mathematics Teacher, Greenfield College, 2018 \u{2014} 2024"), vec![]);
}

#[test]
fn not_just_fires() {
    assert!(mentions(&voice(ClaimKind::Sentence, "I was not just a teacher but a builder of tools."), "not just X but Y"));
    assert_eq!(voice(ClaimKind::Sentence, "I taught maths and built tools for teachers."), vec![]);
}

#[test]
fn placeholders_fire() {
    assert!(mentions(&voice(ClaimKind::Sentence, "I would love to join [Company Name]."), "\"[Company Name]\""));
    assert!(mentions(&voice(ClaimKind::Frame, "Dear {{hiring_manager}},"), "placeholder"));
    assert_eq!(voice(ClaimKind::Bullet, "Cleaned records in Python (pandas)"), vec![]);
}

#[test]
fn hidden_characters_fire() {
    assert!(mentions(&voice(ClaimKind::Fact, "Excel,\u{200B} SQL"), "zero-width"));
    assert_eq!(voice(ClaimKind::Fact, "Excel, SQL"), vec![]);
}

#[test]
fn labels_are_fine_in_bullets_but_not_in_sentences() {
    assert_eq!(voice(ClaimKind::Fact, "Skills: Excel, SQL"), vec![]);
    assert_eq!(voice(ClaimKind::Bullet, "Tools: Excel, SQL and Looker Studio"), vec![]);
    assert!(mentions(&voice(ClaimKind::Sentence, "Experience: I taught maths for six years."), "label"));
}

#[test]
fn repeated_opening_verb_fires_on_three_bullets() {
    let entry = |texts: &[&str]| -> Vec<Claim> {
        texts.iter().enumerate().map(|(i, t)| Claim { path: format!("sections[0].entries[0].bullets[{i}]"), text: t.to_string(), sources: vec![], kind: ClaimKind::Bullet }).collect()
    };
    let three = entry(&["Built a tracker", "Built reports", "Wrote SQL", "Built a club"]);
    let f = check_voice(&three, &own_text());
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(f[0].path, "sections[0].entries[0].bullets[3]");
    assert_eq!(check_voice(&entry(&["Built a tracker", "Built reports", "Wrote SQL"]), &own_text()), vec![]);
    let own = format!("{}\n[30] Built a\n[31] Built b\n[32] Built c", own_text());
    assert_eq!(check_voice(&three, &own), vec![]);
    // Bullets of different entries are counted apart.
    let mut split = entry(&["Built a tracker", "Built reports"]);
    split.push(Claim { path: "sections[0].entries[1].bullets[0]".into(), text: "Built a club".into(), sources: vec![], kind: ClaimKind::Bullet });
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
    assert_eq!(s.answers.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["q1", "7"]);
    assert!(Sources::load(&fixtures(), "Co", "Title").unwrap().answers.is_empty());
}

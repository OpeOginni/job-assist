use super::*;
use jsa_doc::{Entry, Section, Sourced};

fn s(text: &str) -> Sourced {
    Sourced {
        text: text.into(),
        sources: Vec::new(),
    }
}

/// Reads `tests/fixtures/cv.md` (each line starts with its `[n]` line number): name, contact
/// line, then UPPERCASE section headings. SUMMARY becomes the summary, SKILLS plain lines,
/// "Title, Org (dates)" lines start an entry and the lines after it are its bullets.
fn sample_cv() -> CvDoc {
    let text = include_str!("../../../tests/fixtures/cv.md");
    let mut lines = text
        .lines()
        .map(|l| l.split_once(']').map_or(l, |(_, rest)| rest).trim())
        .filter(|l| !l.is_empty());
    let mut cv = CvDoc {
        name: s(lines.next().unwrap()),
        ..Default::default()
    };
    cv.contact = lines.next().unwrap().split(" | ").map(s).collect();
    for line in lines {
        if line.chars().all(|c| c.is_ascii_uppercase() || c == ' ') {
            if line != "SUMMARY" {
                cv.sections.push(Section {
                    title: line.into(),
                    ..Default::default()
                });
            }
            continue;
        }
        let Some(section) = cv.sections.last_mut() else {
            cv.summary.push(s(line));
            continue;
        };
        if let Some((head, dates)) = line.strip_suffix(')').and_then(|l| l.rsplit_once(" (")) {
            let (title, org) = head.split_once(", ").unwrap_or((head, ""));
            section.entries.push(Entry {
                title: title.into(),
                org: org.into(),
                dates: dates.into(),
                ..Default::default()
            });
        } else if let Some(entry) = section.entries.last_mut() {
            entry.bullets.push(s(line));
        } else {
            section.lines.push(s(line));
        }
    }
    cv
}

fn sample_letter() -> LetterDoc {
    LetterDoc {
        greeting: "Dear Hiring Manager,".into(),
        paragraphs: vec![
            vec![
                s("I am applying for the Junior Data Analyst role at Brightline Retail."),
                s(
                    "For six years I taught maths at Greenfield College, and for the last two I also built the reports school leadership used to track results.",
                ),
            ],
            vec![
                s(
                    "I built a termly results tracker in Excel that 14 teachers used to spot students falling behind.",
                ),
                s(
                    "I wrote SQL queries against the school records database to produce attendance reports for the principal.",
                ),
                s(
                    "At Lagos Food Bank I cleaned donation records in Python and produced a monthly dashboard in Looker Studio.",
                ),
            ],
            vec![s(
                "I would welcome the chance to talk about how I can help your team turn data into clear decisions.",
            )],
        ],
        closing: "Kind regards,".into(),
        signature: "Amara Okafor".into(),
    }
}

/// The PDF's text with runs of whitespace collapsed to one space.
fn pdf_text(pdf: &[u8]) -> String {
    let text = pdf_extract::extract_text_from_mem(pdf).unwrap();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Asserts each needle appears in `text`, in order.
fn assert_in_order(text: &str, needles: &[String]) {
    let mut at = 0;
    for n in needles {
        let n = n.split_whitespace().collect::<Vec<_>>().join(" ");
        match text[at..].find(&n) {
            Some(i) => at += i + n.len(),
            None => panic!("{n:?} missing or out of order in:\n{text}"),
        }
    }
}

#[test]
fn sample_cv_renders_on_one_page_with_all_text_in_order() {
    let cv = sample_cv();
    let out = render_cv(&cv, Paper::A4).unwrap();
    assert!(out.pdf.starts_with(b"%PDF"));
    assert_eq!(out.pages.len(), 1);
    let page = &out.pages[0];
    // A4 is 595.28 x 841.89 pt; 2 pixels per point.
    assert_eq!((page.width, page.height), (1191, 1684));
    assert_eq!(page.rgba.len(), (page.width * page.height * 4) as usize);

    let mut needles = vec![cv.name.text.clone()];
    for section in &cv.sections {
        needles.push(section.title.clone());
        for entry in &section.entries {
            needles.extend(entry.bullets.iter().map(|b| b.text.clone()));
        }
        needles.extend(section.lines.iter().map(|l| l.text.clone()));
    }
    assert_eq!(cv.sections.len(), 3);
    assert_eq!(needles.len(), 1 + 3 + 5 + 1);
    assert_in_order(&pdf_text(&out.pdf), &needles);
}

#[test]
fn letter_renders_letterhead_and_paragraphs_in_order() {
    let letter = sample_letter();
    let out = render_letter(&letter, &sample_cv(), "7 December 2026", Paper::Letter).unwrap();
    assert!(out.pdf.starts_with(b"%PDF"));
    assert_eq!(out.pages.len(), 1);
    // US Letter is 612 x 792 pt.
    assert_eq!((out.pages[0].width, out.pages[0].height), (1224, 1584));
    let mut needles = vec![
        "Amara Okafor".to_string(),
        "amara.okafor@example.com".into(),
        "7 December 2026".into(),
        letter.greeting.clone(),
    ];
    needles.extend(letter.paragraphs.iter().flatten().map(|s| s.text.clone()));
    needles.extend([letter.closing.clone(), letter.signature.clone()]);
    assert_in_order(&pdf_text(&out.pdf), &needles);
}

#[test]
fn thirty_bullets_take_two_pages() {
    let bullets = (1..=30)
        .map(|i| s(&format!("Bullet {i}: led a long-running piece of work across several teams, wrote the reports for it and presented the results to the leadership group every quarter.")))
        .collect();
    let cv = CvDoc {
        name: s("Amara Okafor"),
        sections: vec![Section {
            title: "EXPERIENCE".into(),
            entries: vec![Entry {
                title: "Analyst".into(),
                org: "Example Ltd".into(),
                dates: "2020 - 2024".into(),
                bullets,
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let out = render_cv(&cv, Paper::A4).unwrap();
    assert_eq!(out.pages.len(), 2);
    // Each page of a longer CV names the person and its page.
    let text = pdf_text(&out.pdf);
    assert!(
        text.contains("Amara Okafor | 1 / 2") && text.contains("Amara Okafor | 2 / 2"),
        "{text}"
    );
    // A one-page CV has no footer.
    assert!(!pdf_text(&render_cv(&sample_cv(), Paper::A4).unwrap().pdf).contains("1 / 1"));
}

#[test]
fn other_scripts_use_installed_fonts_and_lang_is_set() {
    let cv = CvDoc {
        name: s("أمارا أوكافور"),
        summary: vec![s("ממשיכה ללמד. 数学教师。 गणित शिक्षक")],
        lang: "ar".into(),
        ..Default::default()
    };
    let out = render_cv(&cv, Paper::A4).unwrap();
    assert_eq!(lang_code("fr-CA"), "fr");
    assert_eq!(lang_code("English"), "en");
    assert_eq!(lang_code(""), "en");

    let covered = |range: std::ops::Range<usize>, ch: char| {
        range
            .filter_map(|i| FONTS.book.info(i))
            .any(|info| info.coverage.contains(ch as u32))
    };
    let bundled = 0..FONTS.bundled.len();
    let system = FONTS.bundled.len()..(FONTS.bundled.len() + FONTS.system.len());
    let sample = format!("{} {}", cv.name.text, cv.summary[0].text);
    // Machines without fonts for a script get a warning instead of a failed render; every
    // character an installed system font does cover must render without a warning.
    for ch in sample.chars().filter(|c| !c.is_whitespace() && *c != '.') {
        assert!(!covered(bundled.clone(), ch), "bundled font has {ch:?}");
        let warned = out.warnings.iter().any(|w| w.contains(ch));
        if covered(system.clone(), ch) {
            assert!(
                !warned,
                "installed font covers {ch:?}, yet got {:?}",
                out.warnings
            );
        } else {
            assert!(
                warned,
                "no font covers {ch:?}, yet no warning in {:?}",
                out.warnings
            );
        }
    }
}

#[test]
fn hostile_text_renders_literally() {
    let long_word = "x".repeat(300);
    let hostile = [
        "#import \"@preview/evil:1.0.0\": *",
        "*bold* _under_ `raw` @label <label>",
        "$x^2$ \\ ] [ } { // /* #panic(\"no\")",
        "<script>alert(1)</script>",
        long_word.as_str(),
    ];
    let cv = CvDoc {
        name: s("#set page(fill: red)"),
        contact: vec![s("a@b.c"), s("#read(\"/etc/passwd\")")],
        summary: vec![s(hostile[0])],
        sections: vec![Section {
            title: "#heading[x]".into(),
            entries: vec![Entry {
                title: "*t*".into(),
                org: "$o$".into(),
                dates: "#d".into(),
                bullets: hostile.iter().map(|h| s(h)).collect(),
                ..Default::default()
            }],
            lines: vec![s("[link](x) \\#")],
        }],
        ..Default::default()
    };
    let out = render_cv(&cv, Paper::Letter).unwrap();
    let text = pdf_text(&out.pdf);
    for needle in [
        "#set page(fill: red)",
        "#read(\"/etc/passwd\")",
        "#heading[x]",
        "*t*",
        "$o$",
        "*bold* _under_ `raw` @label <label>",
        "<script>alert(1)</script>",
        "[link](x) \\#",
        "#panic(\"no\")",
    ] {
        assert!(text.contains(needle), "{needle:?} missing from:\n{text}");
    }
    assert!(text.contains("#import \"@preview/evil:1.0.0\": *"));
    assert!(text.contains(&"x".repeat(40)));

    let letter = LetterDoc {
        greeting: "#sys".into(),
        paragraphs: vec![vec![s("$y$"), s("*z*")]],
        closing: "#{1+1}".into(),
        signature: "\\".into(),
    };
    let text = pdf_text(
        &render_letter(&letter, &cv, "#today", Paper::A4)
            .unwrap()
            .pdf,
    );
    for needle in ["#sys", "$y$ *z*", "#{1+1}", "#today"] {
        assert!(text.contains(needle), "{needle:?} missing from:\n{text}");
    }
}

#[test]
fn normalize_ats_cases() {
    let cases = [
        ("2018 \u{2013} 2024", "2018 - 2024"),
        ("data\u{2014}driven", "data-driven"),
        (
            "\u{201C}quoted\u{201D} and \u{2018}single\u{2019}",
            "\"quoted\" and 'single'",
        ),
        ("wait\u{2026}", "wait..."),
        ("non\u{00A0}breaking", "non breaking"),
        ("zero\u{200B}width\u{FEFF}", "zerowidth"),
        ("Excel \u{2192} Python", "Excel to Python"),
        ("Excel\u{2192}Python", "Excel to Python"),
        ("London \u{2190} Lagos", "London from Lagos"),
        ("costs \u{2193} 20%", "costs 20%"),
        ("Lagos \u{00B7} Remote", "Lagos | Remote"),
        ("SQL\u{2022}Python", "SQL | Python"),
        (
            "intel\u{00B7}lig\u{00E8}ncia",
            "intel\u{00B7}lig\u{00E8}ncia",
        ),
        ("plain ASCII stays", "plain ASCII stays"),
        ("caf\u{00E9} na\u{00EF}ve", "caf\u{00E9} na\u{00EF}ve"),
        ("\u{1F680} Shipped the tracker", "Shipped the tracker"),
        (
            "Fast \u{26A1}\u{FE0F} and \u{2764}\u{FE0F} kind \u{1F468}\u{200D}\u{1F4BB}",
            "Fast and kind ",
        ),
    ];
    for (input, want) in cases {
        assert_eq!(normalize_ats(input), want, "input {input:?}");
    }
}

#[test]
fn normalization_applies_before_rendering() {
    let cv = CvDoc {
        name: s("Amara\u{00A0}Okafor"),
        summary: vec![s("Teacher \u{2192} analyst \u{2014} \u{201C}data\u{201D}")],
        ..Default::default()
    };
    let text = pdf_text(&render_cv(&cv, Paper::A4).unwrap().pdf);
    assert!(text.contains("Amara Okafor"));
    assert!(text.contains("Teacher to analyst - \"data\""), "{text}");
}

/// Writes the sample CV and letter as PDF and first-page PNG into `$JSA_RENDER_OUT`.
/// Run with `JSA_RENDER_OUT=<dir> cargo test -p jsa-render -- --ignored write_samples`.
#[test]
#[ignore]
fn write_samples() {
    let dir =
        std::path::PathBuf::from(std::env::var("JSA_RENDER_OUT").expect("set JSA_RENDER_OUT"));
    std::fs::create_dir_all(&dir).unwrap();
    let cv = sample_cv();
    let docs = [
        ("cv", render_cv(&cv, Paper::A4).unwrap()),
        (
            "letter",
            render_letter(&sample_letter(), &cv, "7 December 2026", Paper::A4).unwrap(),
        ),
    ];
    for (name, out) in docs {
        std::fs::write(dir.join(format!("{name}.pdf")), &out.pdf).unwrap();
        let page = &out.pages[0];
        let file = std::fs::File::create(dir.join(format!("{name}-1.png"))).unwrap();
        let mut encoder = png::Encoder::new(file, page.width, page.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&page.rgba)
            .unwrap();
    }
}

#[test]
fn a_character_no_font_has_is_a_warning() {
    let cv = CvDoc {
        name: s("Amara \u{10FFFD} Okafor"),
        ..Default::default()
    };
    let warnings = render_cv(&cv, Paper::A4).unwrap().warnings;
    assert_eq!(
        warnings,
        ["no font has \"\u{10FFFD}\", so it prints as an empty box"]
    );
    assert!(
        render_cv(&sample_cv(), Paper::A4)
            .unwrap()
            .warnings
            .is_empty()
    );
}

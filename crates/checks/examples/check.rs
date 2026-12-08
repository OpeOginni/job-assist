//! Dev tool: run the checks over one job's documents.
//! `cargo run -p jsa-checks --example check -- <data dir> <job id>`

use jsa_checks::{Sources, check_claims, check_voice};
use jsa_doc::{CvDoc, LetterDoc};

fn main() {
    let mut args = std::env::args().skip(1);
    let data = std::path::PathBuf::from(args.next().expect("data dir"));
    let job_dir = data.join("jobs").join(args.next().expect("job id"));
    let read = |name: &str| std::fs::read_to_string(job_dir.join(name)).ok();
    let score: serde_json::Value = read("score.json")
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let sources = Sources::load(
        &data,
        score["company"].as_str().unwrap_or(""),
        score["title"].as_str().unwrap_or(""),
    )
    .expect("sources");
    let own = std::fs::read_to_string(data.join("cv.md")).unwrap_or_default();

    let mut claims = Vec::new();
    if let Some(t) = read("cv.json") {
        claims.extend(serde_json::from_str::<CvDoc>(&t).expect("cv.json").claims());
    }
    if let Some(t) = read("letter.json") {
        claims.extend(
            serde_json::from_str::<LetterDoc>(&t)
                .expect("letter.json")
                .claims(),
        );
    }
    println!("{} claims", claims.len());
    for f in check_claims(&claims, &sources) {
        println!("CLAIM {} | {} | {}", f.path, f.text, f.problem);
    }
    for f in check_voice(&claims, &own) {
        println!("VOICE {} | {} | {}", f.path, f.text, f.problem);
    }
}

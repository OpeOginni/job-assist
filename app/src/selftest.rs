//! `--self-test`: start the bundled engine without a window and report whether it works.
//! Installers are checked with this in CI, where nobody can look at a window.

use crate::opencode;
use crate::paths::Paths;

/// Writes `selftest.txt` into the logs folder and returns the process exit code.
pub fn run() -> i32 {
    let paths = Paths::new();
    let result = opencode::start(&paths).and_then(|server| {
        let skills = server.client.get("/api/skill")?;
        let found = skills
            .as_array()
            .is_some_and(|list| list.iter().any(|s| s["id"] == "ja-score"));
        if found {
            Ok(())
        } else {
            Err("the engine started but the app's skills are not loaded".to_string())
        }
    });
    let (text, code) = match &result {
        Ok(()) => ("ok".to_string(), 0),
        Err(e) => (format!("failed: {e}"), 1),
    };
    let _ = std::fs::create_dir_all(&paths.logs);
    let _ = std::fs::write(paths.logs.join("selftest.txt"), &text);
    println!("self-test {text}");
    code
}

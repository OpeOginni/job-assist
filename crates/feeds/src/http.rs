//! One blocking HTTP client, one request at a time.

use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde_json::Value;

const USER_AGENT: &str = "JobSearchAssistant/0.1 (desktop app; reads public job boards)";
/// Pause between the pages of one board, and between two requests for one link.
pub const PAUSE: Duration = Duration::from_millis(600);
/// Greenhouse sends every description in one answer: a big board is tens of megabytes.
const MAX_BODY: u64 = 100 * 1024 * 1024;

pub const BOARD_GONE: &str = "This company's job board could not be found. It may have moved.";
pub const POSTING_GONE: &str = "This job is no longer listed on the company's job board.";

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(USER_AGENT)
        .http_status_as_error(false)
        .build()
        .into()
});
static NO_REDIRECTS: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(USER_AGENT)
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into()
});
/// Held for the length of each request, so callers on several threads still go one at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// GET a JSON document. `gone` is the message for a 404.
pub fn get_json(url: &str, gone: &str) -> Result<Value, String> {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut response = AGENT
        .get(url)
        .header("Accept", "application/json")
        .call()
        .map_err(|_| "This company's job board did not answer. Check the internet connection and try again.".to_string())?;
    match response.status().as_u16() {
        200..=299 => {}
        404 | 410 => return Err(gone.into()),
        429 => return Err("This company's job board asked the app to slow down. Try again later.".into()),
        _ => return Err("This company's job board answered with an error. Try again later.".into()),
    }
    response
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_json()
        .map_err(|_| "This company's job board sent something the app could not read.".into())
}

/// Where a URL redirects to, without following it.
pub fn redirect_target(url: &str) -> Result<Option<String>, String> {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let response = NO_REDIRECTS
        .get(url)
        .call()
        .map_err(|_| "This company's job board did not answer. Check the internet connection and try again.".to_string())?;
    if response.status().is_redirection() {
        let target = response.headers().get("location").and_then(|v| v.to_str().ok());
        return Ok(target.map(str::to_string));
    }
    if matches!(response.status().as_u16(), 404 | 410) {
        return Err(POSTING_GONE.into());
    }
    Ok(None)
}

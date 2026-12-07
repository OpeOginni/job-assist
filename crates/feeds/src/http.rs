//! One blocking HTTP client, one request at a time.

use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde_json::Value;

const USER_AGENT: &str = "JbAssist/0.1 (desktop app; reads public job boards)";
/// Pause between the pages of one board, and between two requests for one link.
pub const PAUSE: Duration = Duration::from_millis(600);
/// Greenhouse sends every description in one answer: a big board is tens of megabytes.
const MAX_BODY: u64 = 100 * 1024 * 1024;

pub const BOARD_GONE: &str = "This company's job board could not be found. It may have moved.";
pub const POSTING_GONE: &str = "This job is no longer listed on the company's job board.";
pub const UNREADABLE: &str = "This company's job board sent something the app could not read.";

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
        .map_err(|_| {
            "This company's job board did not answer. Check the internet connection and try again."
                .to_string()
        })?;
    let status = response.status().as_u16();
    if !(200..=299).contains(&status) {
        return Err(failure(status, gone));
    }
    response
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_json()
        .map_err(|_| UNREADABLE.into())
}

/// Where a URL redirects to, without following it.
pub fn redirect_target(url: &str) -> Result<Option<String>, String> {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let response = NO_REDIRECTS.get(url).call().map_err(|_| {
        "This company's job board did not answer. Check the internet connection and try again."
            .to_string()
    })?;
    if response.status().is_redirection() {
        let target = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok());
        return Ok(target.map(str::to_string));
    }
    let status = response.status().as_u16();
    if status >= 400 {
        return Err(failure(status, POSTING_GONE));
    }
    Ok(None)
}

/// The message for an error status. `gone` is the message for a 404.
fn failure(status: u16, gone: &str) -> String {
    match status {
        404 | 410 => gone.into(),
        429 => "This company's job board asked the app to slow down. Try again later.".into(),
        _ => "This company's job board answered with an error. Try again later.".into(),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    /// A one-request local server answering with `status`.
    fn serve(status: &'static str) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
        });
        format!("http://{addr}/j/ABC")
    }

    #[test]
    fn short_link_busy_or_broken_is_not_gone() {
        let busy = super::redirect_target(&serve("429 Too Many Requests")).unwrap_err();
        assert!(busy.contains("slow down"), "{busy}");
        let broken = super::redirect_target(&serve("503 Service Unavailable")).unwrap_err();
        assert!(broken.contains("answered with an error"), "{broken}");
    }
}

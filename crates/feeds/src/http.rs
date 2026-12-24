//! One blocking HTTP client. Different boards load at the same time; each API host gets at most
//! two requests at once.

use std::collections::HashMap;
use std::sync::{Condvar, LazyLock, Mutex};
use std::time::Duration;

use serde_json::Value;
use ureq::Body;
use ureq::http::Response;

const USER_AGENT: &str = concat!(
    "JbAssist/",
    env!("CARGO_PKG_VERSION"),
    " (desktop app; reads public job boards)"
);
/// Pause between the pages of one board, and between two requests for one link.
pub const PAUSE: Duration = Duration::from_millis(600);
/// Wait before the one retry of a request that timed out or found the board busy.
const RETRY_AFTER: Duration = Duration::from_secs(1);
/// Requests in flight to one host. Greenhouse serves every Greenhouse board from one host.
const PER_HOST: usize = 2;
/// Ashby and Workable send every description in one answer: a big board is megabytes.
const MAX_BODY: u64 = 100 * 1024 * 1024;

pub const BOARD_GONE: &str = "This company's job board could not be found. It may have moved.";
pub const POSTING_GONE: &str = "This job is no longer listed on the company's job board.";
pub const UNREADABLE: &str = "This company's job board sent something the app could not read.";
const NO_ANSWER: &str =
    "This company's job board did not answer. Check the internet connection and try again.";

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(USER_AGENT)
        .http_status_as_error(false)
        .build()
        .into()
});

/// GET a JSON document. `gone` is the message for a 404.
pub fn get_json(url: &str, gone: &str) -> Result<Value, String> {
    let (_slot, mut response) = send(url, || {
        AGENT.get(url).header("Accept", "application/json").call()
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
    let (_slot, response) = send(url, || {
        AGENT.get(url).config().max_redirects(0).build().call()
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

/// Make the request, once more after a pause when it timed out, the host asked the app to slow
/// down (429) or failed on its side (5xx). The host's slot is held until the answer is read.
fn send(
    url: &str,
    request: impl Fn() -> Result<Response<Body>, ureq::Error>,
) -> Result<(Slot, Response<Body>), String> {
    let host = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_default();
    for retry in [true, false] {
        let slot = Slot::take(&host);
        match request() {
            Ok(r) if retry && (r.status() == 429 || r.status().is_server_error()) => {}
            Err(ureq::Error::Timeout(_)) if retry => {}
            Ok(r) => return Ok((slot, r)),
            Err(_) => return Err(NO_ANSWER.into()),
        }
        drop(slot);
        std::thread::sleep(RETRY_AFTER);
    }
    unreachable!("the second try always returns")
}

static IN_FLIGHT: LazyLock<(Mutex<HashMap<String, usize>>, Condvar)> =
    LazyLock::new(Default::default);

/// One of a host's `PER_HOST` places, given back when dropped.
struct Slot(String);

impl Slot {
    fn take(host: &str) -> Slot {
        let (lock, freed) = &*IN_FLIGHT;
        let mut busy = lock.lock().unwrap_or_else(|e| e.into_inner());
        while busy.get(host).copied().unwrap_or(0) >= PER_HOST {
            busy = freed.wait(busy).unwrap_or_else(|e| e.into_inner());
        }
        *busy.entry(host.to_string()).or_default() += 1;
        Slot(host.to_string())
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let (lock, freed) = &*IN_FLIGHT;
        let mut busy = lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = busy.get_mut(&self.0) {
            *n -= 1;
        }
        freed.notify_all();
    }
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

    /// A local server answering each request with the next of `statuses`.
    fn serve(statuses: &'static [&'static str]) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for status in statuses {
                let (mut stream, _) = listener.accept().unwrap();
                let _ = stream.read(&mut [0; 4096]);
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nLocation: /acme/j/ABC\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
            }
        });
        format!("http://{addr}/j/ABC")
    }

    #[test]
    fn short_link_busy_or_broken_is_not_gone() {
        let busy =
            super::redirect_target(&serve(&["429 Too Many Requests", "429 Too Many Requests"]))
                .unwrap_err();
        assert!(busy.contains("slow down"), "{busy}");
        let broken = super::redirect_target(&serve(&[
            "503 Service Unavailable",
            "503 Service Unavailable",
        ]))
        .unwrap_err();
        assert!(broken.contains("answered with an error"), "{broken}");
    }

    #[test]
    fn one_retry_after_a_server_error() {
        let target =
            super::redirect_target(&serve(&["503 Service Unavailable", "302 Found"])).unwrap();
        assert_eq!(target.as_deref(), Some("/acme/j/ABC"));
    }
}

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
/// Wait before the one retry of a request that timed out or found the board busy, when the
/// board does not say how long.
const RETRY_AFTER: Duration = Duration::from_secs(1);
/// The longest wait a board's `Retry-After` gets: past this, the person is better told to try later.
const MAX_RETRY_AFTER: u64 = 15;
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
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        // A board of 100 MB on a slow line takes minutes, not seconds.
        .timeout_recv_body(Some(Duration::from_secs(120)))
        .user_agent(USER_AGENT)
        .http_status_as_error(false)
        .build()
        .into()
});

/// GET a JSON document. `gone` is the message for a 404.
pub fn get_json(url: &str, gone: &str) -> Result<Value, String> {
    read_json(url, gone, || {
        AGENT.get(url).header("Accept", "application/json").call()
    })
}

fn read_json(
    url: &str,
    gone: &str,
    request: impl Fn() -> Result<Response<Body>, ureq::Error>,
) -> Result<Value, String> {
    send(url, request, |mut response| {
        let status = response.status().as_u16();
        if !(200..=299).contains(&status) {
            return Err(failure(status, gone));
        }
        // A body cut off or too slow is no answer, and gets the retry; one that does not parse
        // or is too big is unreadable.
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_vec()
            .map_err(|e| match e {
                ureq::Error::Timeout(_) | ureq::Error::Io(_) | ureq::Error::BodyStalled => {
                    NO_ANSWER.to_string()
                }
                _ => UNREADABLE.to_string(),
            })?;
        serde_json::from_slice(&body).map_err(|_| UNREADABLE.into())
    })
}

/// Where a URL redirects to, without following it.
pub fn redirect_target(url: &str) -> Result<Option<String>, String> {
    send(
        url,
        || AGENT.get(url).config().max_redirects(0).build().call(),
        |response| {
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
        },
    )
}

/// Make the request and `read` its answer, once more after a pause when it timed out, the
/// host asked the app to slow down (429) or failed on its side (5xx), or `read` found no
/// whole answer (`NO_ANSWER`). The host's slot is held until the answer is read.
fn send<T>(
    url: &str,
    request: impl Fn() -> Result<Response<Body>, ureq::Error>,
    read: impl Fn(Response<Body>) -> Result<T, String>,
) -> Result<T, String> {
    let host = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_default();
    for retry in [true, false] {
        let slot = Slot::take(&host);
        let wait = match request() {
            Ok(r) if retry && (r.status() == 429 || r.status().is_server_error()) => {
                retry_wait(r.headers().get("retry-after").and_then(|v| v.to_str().ok()))
            }
            Err(ureq::Error::Timeout(_)) if retry => RETRY_AFTER,
            Ok(r) => match read(r) {
                Err(e) if retry && e == NO_ANSWER => RETRY_AFTER,
                answer => return answer,
            },
            Err(_) => return Err(NO_ANSWER.into()),
        };
        drop(slot);
        std::thread::sleep(wait);
    }
    unreachable!("the second try always returns")
}

/// The wait a `Retry-After` header asks for, when it gives seconds, up to `MAX_RETRY_AFTER`.
/// A date or nothing gets the usual second.
fn retry_wait(header: Option<&str>) -> Duration {
    header
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map_or(RETRY_AFTER, |secs| {
            Duration::from_secs(secs.min(MAX_RETRY_AFTER))
        })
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

    #[test]
    fn retry_after_in_seconds_is_honoured_up_to_a_limit() {
        use std::time::{Duration, Instant};
        assert_eq!(super::retry_wait(Some("3")), Duration::from_secs(3));
        assert_eq!(super::retry_wait(Some(" 0 ")), Duration::ZERO);
        assert_eq!(super::retry_wait(Some("3600")), Duration::from_secs(15));
        assert_eq!(
            super::retry_wait(Some("Wed, 21 Oct 2026 07:28:00 GMT")),
            Duration::from_secs(1)
        );
        assert_eq!(super::retry_wait(None), Duration::from_secs(1));

        let start = Instant::now();
        let target = super::redirect_target(&serve(&[
            "429 Too Many Requests\r\nRetry-After: 2",
            "302 Found",
        ]))
        .unwrap();
        assert_eq!(target.as_deref(), Some("/acme/j/ABC"));
        assert!(
            start.elapsed() >= Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn a_body_that_stalls_is_tried_again() {
        use std::time::Duration;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            // First answer: the headers and half the body, then nothing.
            let (mut first, _) = listener.accept().unwrap();
            let _ = first.read(&mut [0; 4096]);
            let _ = write!(
                first,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 13\r\n\r\n{{\"jobs\":"
            );
            let (mut second, _) = listener.accept().unwrap();
            let _ = second.read(&mut [0; 4096]);
            let _ = write!(
                second,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 12\r\nConnection: close\r\n\r\n{{\"jobs\": []}}"
            );
            std::thread::sleep(Duration::from_secs(2));
            drop(first);
        });
        let url = format!("http://{addr}/postings");
        let json = super::read_json(&url, super::BOARD_GONE, || {
            ureq::get(&url)
                .config()
                .timeout_recv_body(Some(Duration::from_millis(300)))
                .build()
                .call()
        })
        .unwrap();
        assert_eq!(json, serde_json::json!({ "jobs": [] }));
    }
}

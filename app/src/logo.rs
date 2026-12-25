//! Employer logos: cached per job as `jobs/<id>/logo.png`, decoded into `rune::Pixels`, and
//! fetched in the background from the URL the assistant recorded (or the employer's own domain as
//! a fallback). Missing or unreadable logos silently fall back to the lettered tile.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use image::imageops::{self, FilterType};
use image::{ImageFormat, RgbaImage};
use rune::Pixels;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use url::{Host, Url};

use crate::paths::Paths;
use crate::state::State;
use crate::store::Job;

const LOGO_FILE: &str = "logo.png";
const LOGO_PX: u32 = 96;
const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_REDIRECTS: usize = 3;
const MIN_DIM: u32 = 16;
const MAX_DIM: u32 = 4096;
const USER_AGENT: &str = concat!(
    "JbAssist/",
    env!("CARGO_PKG_VERSION"),
    " (desktop app; employer logo)"
);

/// Shared boards and applicant systems whose own favicon is the platform's, not the employer's.
const PLATFORM_HOSTS: &[&str] = &[
    "linkedin.com",
    "indeed.com",
    "greenhouse.io",
    "lever.co",
    "ashbyhq.com",
    "workable.com",
    "smartrecruiters.com",
    "recruitee.com",
    "myworkdayjobs.com",
    "workday.com",
    "icims.com",
    "taleo.net",
    "bamboohr.com",
    "wellfound.com",
    "angel.co",
    "glassdoor.com",
    "ziprecruiter.com",
    "reed.co.uk",
    "totaljobs.com",
    "monster.com",
    "breezy.hr",
    "jobvite.com",
    "jazzhr.com",
    "applytojob.com",
    "dover.com",
    "rippling.com",
    "personio.de",
    "personio.com",
    "teamtailor.com",
    "pinpointhq.com",
    "workforcenow.adp.com",
    "ultipro.com",
    "paylocity.com",
    "smartapply.indeed.com",
];

/// Subdomains commonly used for career portals; strip these so the company's root domain is queried.
const CAREERS_PREFIXES: &[&str] = &[
    "www.", "careers.", "jobs.", "apply.", "hire.", "work.", "talent.", "join.",
];

/// Where applicant systems keep employers' logos, as their boards and the feed fixtures show them.
/// A logo there may go with a job on any site.
const LOGO_CDNS: &[&str] = &[
    "cdn.greenhouse.io",
    "app.ashbyhq.com",
    "lever-client-logos.s3.us-west-2.amazonaws.com",
    "lever-client-logos.s3-us-west-2.amazonaws.com",
    "c.smartrecruiters.com",
];

/// The longest logo path taken from the assistant: room for an applicant system's ids, little more.
const MAX_LOGO_PATH: usize = 160;

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(6)))
        .user_agent(USER_AGENT)
        .http_status_as_error(false)
        .max_redirects(0)
        // Through a proxy the host is looked up there, past the check below.
        .proxy(None)
        .build();
    ureq::Agent::with_parts(config, DefaultConnector::default(), PublicOnly)
});

/// Looks hosts up as usual and keeps only public addresses: a public name that points at this
/// computer or the local network is not fetched.
#[derive(Debug)]
struct PublicOnly;

impl Resolver for PublicOnly {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = DefaultResolver::default().resolve(uri, config, timeout)?;
        let mut kept = self.empty();
        for addr in found.iter().filter(|a| is_public_ip(a.ip())) {
            kept.push(*addr);
        }
        if kept.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(kept)
    }
}

/// Loads any cached `logo.png` already on disk for current jobs, and queues background fetches for
/// jobs that have a logo URL (or employer domain) not yet cached or tried.
pub fn sync(s: &mut State) {
    let mut todo: Vec<(String, String, Option<Vec<String>>, PathBuf)> = Vec::new();
    for (job, _) in &s.jobs {
        if s.per_job.get(&job.id).is_some_and(|p| p.logo.is_some()) {
            continue;
        }
        // Fast local disk loads (already normalized 96×96 PNGs).
        if let Some(px) = load_cached(&s.paths, &job.id) {
            s.per_job.entry(job.id.clone()).or_default().logo = Some(px);
            continue;
        }
        let Some((url, sites)) = candidate_url(job).filter(|_| s.handle.is_some()) else {
            continue;
        };
        let held = s.per_job.entry(job.id.clone()).or_default();
        if held.logo_tried.as_deref() == Some(url.as_str()) {
            continue;
        }
        held.logo_tried = Some(url.clone());
        todo.push((
            job.id.clone(),
            url,
            sites,
            s.paths.job_dir(&job.id).join(LOGO_FILE),
        ));
    }
    let Some(handle) = s.handle.clone().filter(|_| !todo.is_empty()) else {
        return;
    };

    std::thread::spawn(move || {
        for (job_id, url, sites, dest) in todo {
            // Skip if the job folder was deleted or renamed before we reached it.
            if !dest.parent().is_some_and(Path::is_dir) {
                continue;
            }
            if let Some(px) = fetch_and_cache(&url, sites.as_deref(), &dest) {
                handle.update(move |s, _| {
                    if s.jobs.iter().any(|(j, _)| j.id == job_id) {
                        s.per_job_mut(&job_id).logo = Some(px);
                    }
                });
            }
        }
    });
}

/// Where to fetch a job's logo, with the sites every redirect must stay on when the address is
/// the assistant's. The assistant's `logo_url` when it is on the employer's own site (the site of
/// the job's url or apply_url) or an applicant system's logo store, so a page that talks the
/// assistant into it cannot have the app send the person's details anywhere. Else a favicon
/// lookup on the employer's own domain (skipping generic job-board/ATS hosts), whose redirects
/// may go to any public host.
pub fn candidate_url(job: &Job) -> Option<(String, Option<Vec<String>>)> {
    let sites: Vec<String> = [&job.url, &job.apply_url]
        .into_iter()
        .filter_map(|raw| match Url::parse(raw.trim()).ok()?.host()? {
            Host::Domain(d) if is_public_host(Host::Domain(d)) => Some(registrable_domain(d)),
            _ => None,
        })
        .collect();
    if let Some(url) = employer_logo(&job.logo_url, &sites) {
        return Some((url, Some(sites)));
    }
    for raw in [&job.url, &job.apply_url] {
        if let Some(domain) = employer_domain(raw) {
            let mut url = Url::parse("https://www.google.com/s2/favicons").ok()?;
            url.query_pairs_mut()
                .append_pair("domain", &domain)
                .append_pair("sz", "128");
            return Some((url.to_string(), None));
        }
    }
    None
}

/// A logo address as the assistant may write one: https, no query, fragment or credentials, a
/// short path and a public host. Where it may come from is checked in [`candidate_url`].
pub fn safe_logo_url(raw: &str) -> Option<String> {
    let url = public_url(raw)?;
    (url.scheme() == "https"
        && url.query().is_none()
        && url.fragment().is_none()
        && url.path().len() <= MAX_LOGO_PATH)
        .then(|| url.to_string())
}

/// An assistant-written logo that passes [`safe_logo_url`] and is on one of `sites` or an
/// applicant system's logo store.
fn employer_logo(raw: &str, sites: &[String]) -> Option<String> {
    let url = safe_logo_url(raw)?;
    let host = Url::parse(&url)
        .ok()?
        .host_str()?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let on = |h: &str| host == h || host.ends_with(&format!(".{h}"));
    (sites.iter().any(|s| on(s)) || LOGO_CDNS.iter().any(|c| on(c))).then_some(url)
}

/// Whether the app may fetch an address: the assistant's logo and every redirect from it stay on
/// `sites`, as [`employer_logo`]; the app's own favicon lookup (no `sites`) may go to any public host.
fn may_fetch(raw: &str, sites: Option<&[String]>) -> Option<String> {
    match sites {
        Some(sites) => employer_logo(raw, sites),
        None => public_url(raw).map(String::from),
    }
}

/// `http(s)` only, no credentials, no loopback/private/local/example hosts.
fn public_url(raw: &str) -> Option<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let url = Url::parse(trimmed).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    if !is_public_host(url.host()?) {
        return None;
    }
    Some(url)
}

/// The site a host belongs to, without a public-suffix list, as the browser gate's `siteOf`: the
/// last two labels, or three under a country's "co.uk" or "com.ng" style suffix.
pub fn registrable_domain(host: &str) -> String {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let labels: Vec<&str> = host.split('.').collect();
    let n = labels.len();
    let country = n >= 3
        && labels[n - 1].len() == 2
        && matches!(
            labels[n - 2],
            "co" | "com" | "org" | "net" | "gov" | "ac" | "edu" | "ltd" | "plc" | "nhs"
        );
    labels[n.saturating_sub(if country { 3 } else { 2 })..].join(".")
}

fn is_public_host(host: Host<&str>) -> bool {
    match host {
        Host::Domain(d) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            if d.is_empty()
                || !d.contains('.')
                || d == "localhost"
                || d.ends_with(".localhost")
                || d.ends_with(".local")
                || d.ends_with(".internal")
                || d.ends_with(".example")
                || matches!(d.as_str(), "example.com" | "example.net" | "example.org")
                || d.ends_with(".example.com")
                || d.ends_with(".example.net")
                || d.ends_with(".example.org")
            {
                return false;
            }
            true
        }
        Host::Ipv4(ip) => is_public_ip(IpAddr::V4(ip)),
        Host::Ipv6(ip) => is_public_ip(IpAddr::V6(ip)),
    }
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            // "This network", shared address space (carrier NAT, Tailscale), protocol
            // assignments, benchmarking and reserved, which the standard library doesn't name.
            let special = a == 0
                || (a == 100 && (b & 0xc0) == 64)
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (b & 0xfe) == 18)
                || a >= 240;
            !(special
                || v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast())
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_ip(IpAddr::V4(v4));
            }
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80)
        }
    }
}

/// Extracts an employer's own domain from a posting URL, returning `None` for ATS/job-board hosts.
pub fn employer_domain(raw: &str) -> Option<String> {
    let url = Url::parse(raw.trim()).ok()?;
    if !matches!(url.scheme(), "https" | "http") {
        return None;
    }
    let host = match url.host()? {
        Host::Domain(d) if is_public_host(Host::Domain(d)) => {
            d.trim_end_matches('.').to_ascii_lowercase()
        }
        _ => return None,
    };
    if PLATFORM_HOSTS
        .iter()
        .any(|p| host == *p || host.ends_with(&format!(".{p}")))
    {
        return None;
    }
    let mut domain = host.as_str();
    for prefix in CAREERS_PREFIXES {
        if let Some(rest) = domain.strip_prefix(prefix)
            && rest.contains('.')
        {
            domain = rest;
            break;
        }
    }
    Some(domain.to_owned())
}

/// Reads a cached `jobs/<id>/logo.png` into `rune::Pixels`.
pub fn load_cached(paths: &Paths, job_id: &str) -> Option<Pixels> {
    let bytes = std::fs::read(paths.job_dir(job_id).join(LOGO_FILE)).ok()?;
    decode_pixels(&bytes)
}

/// Fetches an image with safe redirect checks, normalizes it into a crisp 96×96 RGBA PNG on disk,
/// and returns its `Pixels`.
fn fetch_and_cache(start_url: &str, sites: Option<&[String]>, dest: &Path) -> Option<Pixels> {
    let bytes = fetch_bytes(start_url, sites)?;
    let img = normalize_image(&bytes)?;
    save_png_atomic(&img, dest).ok()?;
    let (w, h) = img.dimensions();
    Some(Pixels::from_rgba(w, h, img.into_raw()))
}

fn fetch_bytes(start_url: &str, sites: Option<&[String]>) -> Option<Vec<u8>> {
    let mut current = may_fetch(start_url, sites)?;
    for _ in 0..=MAX_REDIRECTS {
        let mut response = AGENT
            .get(&current)
            .header(
                "Accept",
                "image/png,image/webp,image/jpeg,image/x-icon,image/*;q=0.8",
            )
            .call()
            .ok()?;
        let status = response.status().as_u16();
        if (300..400).contains(&status) {
            let loc = response.headers().get("location")?.to_str().ok()?;
            let base = Url::parse(&current).ok()?;
            let next = base.join(loc).ok()?;
            current = may_fetch(next.as_str(), sites)?;
            continue;
        }
        if !(200..300).contains(&status) {
            return None;
        }
        let bytes = response
            .body_mut()
            .with_config()
            .limit(MAX_BYTES)
            .read_to_vec()
            .ok()?;
        return (!bytes.is_empty()).then_some(bytes);
    }
    None
}

/// Decodes PNG/JPEG/WebP/GIF/ICO bytes and normalizes them into a centered 96×96 RGBA square
/// preserving aspect ratio. Rejects tiny pixels and ultra-wide banners.
fn normalize_image(bytes: &[u8]) -> Option<RgbaImage> {
    let img = image::load_from_memory(bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    if w < MIN_DIM || h < MIN_DIM || w > MAX_DIM || h > MAX_DIM {
        return None;
    }
    let long = w.max(h) as f32;
    let short = w.min(h) as f32;
    if long / short > 5.0 {
        return None;
    }
    let scale = LOGO_PX as f32 / long;
    let nw = ((w as f32 * scale).round() as u32).clamp(1, LOGO_PX);
    let nh = ((h as f32 * scale).round() as u32).clamp(1, LOGO_PX);
    let resized = img.resize_exact(nw, nh, FilterType::Lanczos3).to_rgba8();
    let mut canvas = RgbaImage::new(LOGO_PX, LOGO_PX);
    let x = ((LOGO_PX - nw) / 2) as i64;
    let y = ((LOGO_PX - nh) / 2) as i64;
    imageops::overlay(&mut canvas, &resized, x, y);
    Some(canvas)
}

fn save_png_atomic(img: &RgbaImage, dest: &Path) -> Result<(), String> {
    let mut buf = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut buf), ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let tmp = dest.with_extension(format!("png.tmp.{}", uuid::Uuid::new_v4()));
    std::fs::write(&tmp, &buf).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(&tmp, dest) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(())
}

fn decode_pixels(bytes: &[u8]) -> Option<Pixels> {
    let img = image::load_from_memory_with_format(bytes, ImageFormat::Png)
        .ok()?
        .to_rgba8();
    let (w, h) = img.dimensions();
    (w >= MIN_DIM && h >= MIN_DIM).then(|| Pixels::from_rgba(w, h, img.into_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_and_reserved_addresses_are_not_public() {
        for ip in [
            "0.1.2.3",
            "100.64.0.1",
            "100.127.255.1",
            "192.0.0.8",
            "198.18.0.1",
            "240.0.0.1",
            "10.0.0.1",
        ] {
            assert!(!is_public_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["100.63.0.1", "100.128.0.1", "198.20.0.1", "8.8.8.8"] {
            assert!(is_public_ip(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn public_url_blocks_private_and_local_hosts() {
        assert!(public_url("https://moniepoint.com/logo.png").is_some());
        assert!(
            public_url("https://www.google.com/s2/favicons?domain=stripe.com&sz=128").is_some()
        );
        assert!(public_url("http://127.0.0.1/logo.png").is_none());
        assert!(public_url("http://localhost:8080/logo.png").is_none());
        assert!(public_url("http://192.168.1.5/logo.png").is_none());
        assert!(public_url("http://169.254.169.254/latest/meta-data").is_none());
        assert!(public_url("file:///etc/passwd").is_none());
        assert!(public_url("https://user:pass@stripe.com/logo.png").is_none());
        assert!(public_url("https://careers.example.net/logo.png").is_none());
    }

    #[test]
    fn assistant_logos_come_only_from_the_employer_or_an_applicant_system() {
        let job = |logo: &str| Job {
            url: "https://careers.moniepoint.com/roles/1".into(),
            logo_url: logo.into(),
            ..Job::default()
        };
        let agent = |logo: &str| match candidate_url(&job(logo)) {
            Some((url, Some(_))) => Some(url),
            _ => None,
        };
        // Real logo addresses on applicant systems' boards and in crates/feeds/tests/fixtures.
        for ok in [
            "https://moniepoint.com/logo.png",
            "https://cdn.moniepoint.com/brand/icon.png",
            "https://s8-recruiting.cdn.greenhouse.io/external_greenhouse_job_boards/logos/400/040/300/original/2025-04-07-greenhouse.png",
            "https://app.ashbyhq.com/api/images/org-theme-wordmark/3287cc87-df80-4a67-ab05-1a50f6dec2bc/6f220629-4c89-45dd-8390-2064b32f25d0/d0603617-186a-4b5c-b533-a826bf01e45e.png",
            "https://lever-client-logos.s3.us-west-2.amazonaws.com/b8300af6-ed1c-4d0b-8956-cee7839555b9-1599675095718.png",
            "https://c.smartrecruiters.com/sr-employee-image-prod-aws-dc5/596f2d9be4b0d93cd5ea24f6",
        ] {
            assert_eq!(agent(ok).as_deref(), Some(ok), "{ok}");
        }
        let long = format!("https://moniepoint.com/{}.png", "a".repeat(MAX_LOGO_PATH));
        for bad in [
            "https://evil.com/amara.okafor@example.com.png",
            "https://moniepoint.com/logo.png?email=amara%40example.com",
            "https://moniepoint.com/logo.png#amara",
            "https://moniepoint.com/logo.png?",
            "http://moniepoint.com/logo.png",
            "https://amara:secret@moniepoint.com/logo.png",
            long.as_str(),
            "https://moniepoint.com.evil.com/logo.png",
            "https://other-bucket.s3.us-west-2.amazonaws.com/logo.png",
            "https://www.google.com/s2/favicons?domain=amara-okafor.evil.com&sz=128",
            "https://127.0.0.1/logo.png",
        ] {
            assert_eq!(agent(bad), None, "{bad}");
        }
        // A refused address leaves the favicon on the employer's own domain.
        assert_eq!(
            candidate_url(&job("https://evil.com/x.png")),
            Some((
                "https://www.google.com/s2/favicons?domain=moniepoint.com&sz=128".into(),
                None
            ))
        );
        // The apply address's site counts too.
        let on_board = Job {
            url: "https://www.linkedin.com/jobs/view/1".into(),
            apply_url: "https://boards.greenhouse.io/moniepoint/jobs/1".into(),
            logo_url: "https://boards.greenhouse.io/moniepoint/logo.png".into(),
            ..Job::default()
        };
        assert_eq!(
            candidate_url(&on_board).map(|c| c.0).as_deref(),
            Some("https://boards.greenhouse.io/moniepoint/logo.png")
        );
    }

    #[test]
    fn redirects_follow_the_same_rule() {
        let sites = ["moniepoint.com".to_owned()];
        assert!(may_fetch("https://cdn.moniepoint.com/logo.png", Some(&sites)).is_some());
        assert!(may_fetch("https://evil.com/logo.png", Some(&sites)).is_none());
        assert!(may_fetch("https://cdn.moniepoint.com/logo.png?amara", Some(&sites)).is_none());
        // The app's own favicon lookup is sent on to Google's image host, with a query.
        assert!(
            may_fetch(
                "https://t1.gstatic.com/faviconV2?client=SOCIAL&type=FAVICON&url=http://moniepoint.com&size=128",
                None
            )
            .is_some()
        );
        assert!(may_fetch("https://127.0.0.1/logo.png", None).is_none());
    }

    #[test]
    fn names_that_lead_to_this_computer_are_not_fetched() {
        let err = AGENT.get("http://localhost:1/logo.png").call().unwrap_err();
        assert!(matches!(err, ureq::Error::HostNotFound), "{err:?}");
        // Without the check the name is found, and port 1 refuses the connection.
        let plain: ureq::Agent = ureq::Agent::config_builder().proxy(None).build().into();
        let err = plain.get("http://localhost:1/logo.png").call().unwrap_err();
        assert!(!matches!(err, ureq::Error::HostNotFound), "{err:?}");
    }

    #[test]
    fn sites_without_a_suffix_list() {
        for (host, site) in [
            ("careers.moniepoint.com", "moniepoint.com"),
            ("www.oxfam.org.uk", "oxfam.org.uk"),
            ("uk.indeed.com", "indeed.com"),
            ("indeed.co.uk", "indeed.co.uk"),
            ("www.google.com.ng", "google.com.ng"),
            ("Acme.COM.", "acme.com"),
            ("localhost", "localhost"),
        ] {
            assert_eq!(registrable_domain(host), site, "{host}");
        }
    }

    #[test]
    fn employer_domain_skips_ats_and_strips_careers_subdomain() {
        assert_eq!(
            employer_domain("https://careers.moniepoint.com/jobs/123").as_deref(),
            Some("moniepoint.com")
        );
        assert_eq!(
            employer_domain("https://www.oxfam.org.uk/jobs/analyst").as_deref(),
            Some("oxfam.org.uk")
        );
        assert_eq!(
            employer_domain("https://boards.greenhouse.io/stripe/jobs/123"),
            None
        );
        assert_eq!(
            employer_domain("https://www.linkedin.com/jobs/view/123456"),
            None
        );
        assert_eq!(
            employer_domain("https://uk.indeed.com/viewjob?jk=abc"),
            None
        );
        assert_eq!(employer_domain("https://jobs.lever.co/monzo/123"), None);
    }

    #[test]
    fn candidate_url_prefers_agent_logo_then_employer_domain() {
        let with_agent = Job {
            url: "https://careers.moniepoint.com/roles/1".into(),
            logo_url: "https://cdn.moniepoint.com/brand/icon.png".into(),
            ..Job::default()
        };
        assert_eq!(
            candidate_url(&with_agent).map(|c| c.0).as_deref(),
            Some("https://cdn.moniepoint.com/brand/icon.png")
        );

        let from_company_site = Job {
            url: "https://careers.moniepoint.com/roles/1".into(),
            ..Job::default()
        };
        assert_eq!(
            candidate_url(&from_company_site).map(|c| c.0).as_deref(),
            Some("https://www.google.com/s2/favicons?domain=moniepoint.com&sz=128")
        );

        // A logo on another site than the job's is not fetched.
        let linkedin = Job {
            url: "https://www.linkedin.com/jobs/view/123".into(),
            logo_url: "https://cdn.moniepoint.com/brand/icon.png".into(),
            ..Job::default()
        };
        assert_eq!(candidate_url(&linkedin), None);
    }

    #[test]
    fn normalize_centers_and_rejects_bad_dimensions() {
        // Wide-ish 64×32 mark scales cleanly into 96×96.
        let wide = RgbaImage::from_pixel(64, 32, image::Rgba([20, 120, 220, 255]));
        let mut png = Vec::new();
        wide.write_to(&mut std::io::Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        let norm = normalize_image(&png).expect("normalizes 2:1 mark");
        assert_eq!(norm.dimensions(), (LOGO_PX, LOGO_PX));
        assert_eq!(norm.get_pixel(48, 48).0, [20, 120, 220, 255]);
        assert_eq!(norm.get_pixel(48, 0).0[3], 0); // transparent top letterbox

        // 8×8 pixel is rejected as too small.
        let tiny = RgbaImage::from_pixel(8, 8, image::Rgba([0, 0, 0, 255]));
        let mut tiny_png = Vec::new();
        tiny.write_to(&mut std::io::Cursor::new(&mut tiny_png), ImageFormat::Png)
            .unwrap();
        assert!(normalize_image(&tiny_png).is_none());

        // 600×50 banner (12:1) is rejected.
        let banner = RgbaImage::from_pixel(600, 50, image::Rgba([0, 0, 0, 255]));
        let mut banner_png = Vec::new();
        banner
            .write_to(&mut std::io::Cursor::new(&mut banner_png), ImageFormat::Png)
            .unwrap();
        assert!(normalize_image(&banner_png).is_none());
    }
}

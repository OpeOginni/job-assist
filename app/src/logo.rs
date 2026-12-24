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

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(6)))
        .user_agent(USER_AGENT)
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into()
});

/// Loads any cached `logo.png` already on disk for current jobs, and queues background fetches for
/// jobs that have a logo URL (or employer domain) not yet cached or tried.
pub fn sync(s: &mut State) {
    let mut todo: Vec<(String, String, PathBuf)> = Vec::new();
    for (job, _) in &s.jobs {
        if s.per_job.get(&job.id).is_some_and(|p| p.logo.is_some()) {
            continue;
        }
        // Fast local disk loads (already normalized 96×96 PNGs).
        if let Some(px) = load_cached(&s.paths, &job.id) {
            s.per_job.entry(job.id.clone()).or_default().logo = Some(px);
            continue;
        }
        let Some(url) = candidate_url(job).filter(|_| s.handle.is_some()) else {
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
            s.paths.job_dir(&job.id).join(LOGO_FILE),
        ));
    }
    let Some(handle) = s.handle.clone().filter(|_| !todo.is_empty()) else {
        return;
    };

    std::thread::spawn(move || {
        for (job_id, url, dest) in todo {
            // Skip if the job folder was deleted or renamed before we reached it.
            if !dest.parent().is_some_and(Path::is_dir) {
                continue;
            }
            if let Some(px) = fetch_and_cache(&url, &dest) {
                handle.update(move |s, _| {
                    if s.jobs.iter().any(|(j, _)| j.id == job_id) {
                        s.per_job_mut(&job_id).logo = Some(px);
                    }
                });
            }
        }
    });
}

/// The best safe URL to fetch a company logo from: the assistant-provided `logo_url` first, else
/// a favicon lookup on the employer's own domain (skipping generic job-board/ATS hosts).
pub fn candidate_url(job: &Job) -> Option<String> {
    if let Some(url) = safe_logo_url(&job.logo_url) {
        return Some(url);
    }
    for raw in [&job.url, &job.apply_url] {
        if let Some(domain) = employer_domain(raw) {
            let mut url = Url::parse("https://www.google.com/s2/favicons").ok()?;
            url.query_pairs_mut()
                .append_pair("domain", &domain)
                .append_pair("sz", "128");
            return Some(url.to_string());
        }
    }
    None
}

/// Validates a logo URL: `http(s)` only, no credentials, no loopback/private/local/example hosts.
pub fn safe_logo_url(raw: &str) -> Option<String> {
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
    Some(url.to_string())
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
            !(v4.is_private()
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
fn fetch_and_cache(start_url: &str, dest: &Path) -> Option<Pixels> {
    let bytes = fetch_bytes(start_url)?;
    let img = normalize_image(&bytes)?;
    save_png_atomic(&img, dest).ok()?;
    let (w, h) = img.dimensions();
    Some(Pixels::from_rgba(w, h, img.into_raw()))
}

fn fetch_bytes(start_url: &str) -> Option<Vec<u8>> {
    let mut current = safe_logo_url(start_url)?;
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
            current = safe_logo_url(next.as_str())?;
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
    fn safe_logo_url_blocks_private_and_local_hosts() {
        assert!(safe_logo_url("https://moniepoint.com/logo.png").is_some());
        assert!(
            safe_logo_url("https://www.google.com/s2/favicons?domain=stripe.com&sz=128").is_some()
        );
        assert!(safe_logo_url("http://127.0.0.1/logo.png").is_none());
        assert!(safe_logo_url("http://localhost:8080/logo.png").is_none());
        assert!(safe_logo_url("http://192.168.1.5/logo.png").is_none());
        assert!(safe_logo_url("http://169.254.169.254/latest/meta-data").is_none());
        assert!(safe_logo_url("file:///etc/passwd").is_none());
        assert!(safe_logo_url("https://user:pass@stripe.com/logo.png").is_none());
        assert!(safe_logo_url("https://careers.example.net/logo.png").is_none());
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
            url: "https://www.linkedin.com/jobs/view/123".into(),
            logo_url: "https://cdn.moniepoint.com/brand/icon.png".into(),
            ..Job::default()
        };
        assert_eq!(
            candidate_url(&with_agent).as_deref(),
            Some("https://cdn.moniepoint.com/brand/icon.png")
        );

        let from_company_site = Job {
            url: "https://careers.moniepoint.com/roles/1".into(),
            ..Job::default()
        };
        assert_eq!(
            candidate_url(&from_company_site).as_deref(),
            Some("https://www.google.com/s2/favicons?domain=moniepoint.com&sz=128")
        );

        let linkedin_no_logo = Job {
            url: "https://www.linkedin.com/jobs/view/123".into(),
            ..Job::default()
        };
        assert_eq!(candidate_url(&linkedin_no_logo), None);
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

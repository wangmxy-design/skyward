//! Skyward's own releases on GitHub: which is the newest, and the zip in
//! it for one phone, as the release workflow names each phone's.

use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;

/// Where GitHub answers which release of Skyward is the newest. This fork
/// keeps its builds there, tagged `uke-YYYYMMDD` with the image attached.
pub const LATEST: &str = "https://api.github.com/repos/wangmxy-design/skyward/releases/latest";

/// The version of GitHub's API the answer is read as.
const API_VERSION: &str = "2022-11-28";

/// The newest release, as the build of Skyward that asked sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Newest {
    /// Its version, such as 0.1.4, or the fork's tag such as uke-20261213.
    pub version: String,
    /// It is newer than the build that asked.
    pub newer: bool,
    /// Its zip for the phone; none when it has none.
    pub build: Option<Build>,
}

/// A phone's zip in a release, which holds Skyward's image for the phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
    /// The zip's own name, such as
    /// skyward-v0.1.4-ishtar-OS3.0.308.0.WMACNXM.zip.
    pub name: String,
    /// Where GitHub's API hands it out, which [`locate`] asks for where the
    /// file itself is.
    pub url: String,
    /// The release's own link to it on github.com.
    pub link: String,
    pub size: u64,
    /// Its SHA-256 as GitHub gives it, in hex.
    pub sha256: String,
}

impl Build {
    /// Where to download the file from, in the order to try: for GitHub
    /// itself, the file's own short-lived address where GitHub's API gave
    /// one, then the release's link on github.com, which some networks do
    /// not reach; for a mirror, the mirror prefixed to that link first,
    /// with the link itself kept as the fallback.
    pub fn sources(&self, located: Option<String>, route: Route) -> Vec<String> {
        match route.mirror_prefix() {
            Some(prefix) => vec![format!("{prefix}{}", self.link), self.link.clone()],
            None => located.into_iter().chain([self.link.clone()]).collect(),
        }
    }
}

/// Where an update's file is fetched from: GitHub's own addresses, or one
/// of the two mirrors that take the release's link on github.com after
/// their prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Official,
    Mirror(usize),
}

/// The two mirrors an update may use, in the order the page lists them.
/// `gh-proxy.org` was measured fastest from the tablet; `gh-proxy.com` is
/// the other.
pub const MIRRORS: [&str; 2] = ["https://gh-proxy.org/", "https://gh-proxy.com/"];

impl Route {
    /// The three choices a page offers: GitHub itself, then the mirrors.
    pub const CHOICES: [Route; 3] = [Route::Official, Route::Mirror(0), Route::Mirror(1)];

    /// The prefix a mirror puts in front of the release's link; none for
    /// GitHub's own addresses.
    pub fn mirror_prefix(self) -> Option<&'static str> {
        match self {
            Route::Official => None,
            Route::Mirror(index) => MIRRORS.get(index).copied(),
        }
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    url: String,
    name: String,
    size: u64,
    /// The digest GitHub took of the file as it was uploaded, such as
    /// `sha256:` and the SHA-256 in hex.
    digest: Option<String>,
    browser_download_url: String,
}

/// Why GitHub turned a question down, as it says.
#[derive(Deserialize)]
struct Message {
    message: String,
}

/// The newest release that `answer`, GitHub's answer at [`LATEST`], tells
/// of, and its build for the phone `codename` names, as the build of
/// version `running` that was packed for `packed` (its dated release tag,
/// where it says) sees it.
///
/// Two release shapes are read: upstream's `vX.Y.Z` tags, whose asset for
/// a phone is a zip named skyward-`tag`-`codename`-...; and this fork's
/// `uke-YYYYMMDD` tags, whose asset is the image itself, skyward-`tag`.img.
/// A fork build is dated YYYY.MMDD for the comparison; `running` is still a
/// round version such as 0.6.1. A build packed for a release is not newer
/// than that same release: the newest must come after it.
pub fn newest_for(answer: &str, codename: &str, running: &str, packed: Option<&str>) -> Result<Newest> {
    let release: Release = serde_json::from_str(answer).context("read GitHub's answer")?;
    let tag = release.tag_name;
    let this = semver::Version::parse(running).with_context(|| format!("this build's version is {running}"))?;
    let (version, newer, start, zipped) = match tag.strip_prefix('v') {
        Some(version) => {
            let newest = semver::Version::parse(version).with_context(|| format!("the newest release is tagged {tag}"))?;
            // Each zip is named skyward-, the tag, the phone's codename, and
            // the stock build the image is made on.
            (version.to_string(), newest > this, format!("skyward-{tag}-{codename}-"), true)
        }
        None => {
            let day = tag.strip_prefix("uke-").with_context(|| format!("the newest release is tagged {tag}, which is neither vX.Y.Z nor uke-YYYYMMDD"))?;
            ensure!(day.len() == 8 && day.bytes().all(|b| b.is_ascii_digit()), "the newest release is tagged {tag}, whose day is not YYYYMMDD");
            let year: u64 = day[0..4].parse().context("read the release's year")?;
            let month: u64 = day[4..6].parse().context("read the release's month")?;
            let date: u64 = day[6..8].parse().context("read the release's day")?;
            let newest = semver::Version::new(year, month, date);
            // A build packed for one of the fork's releases says which; it
            // sees a newer release only where the day comes after it.
            // Without that note, the dated release is newer than any round
            // version before it.
            let newer = match packed.and_then(dated) {
                Some(packed) => newest > packed,
                None => newest > this,
            };
            (tag.clone(), newer, format!("skyward-{tag}"), false)
        }
    };
    let build = match release.assets.into_iter().find(|a| {
        if zipped {
            a.name.starts_with(&start) && a.name.ends_with(".zip")
        } else {
            a.name == format!("{start}.img")
        }
    }) {
        None => None,
        Some(a) => {
            let sha256 = a.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")).with_context(|| format!("GitHub gives no SHA-256 of {}", a.name))?;
            ensure!(sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit()), "GitHub gives {} the SHA-256 {sha256}", a.name);
            Some(Build { sha256: sha256.to_lowercase(), name: a.name, url: a.url, link: a.browser_download_url, size: a.size })
        }
    };
    Ok(Newest { version, newer, build })
}

/// The newest release, for a build that does not say which release it was
/// packed for.
pub fn newest(answer: &str, codename: &str, running: &str) -> Result<Newest> {
    newest_for(answer, codename, running, None)
}

/// The day a fork release tag names, as a version YYYY.M.DD; none where the
/// tag is not one.
fn dated(tag: &str) -> Option<semver::Version> {
    let day = tag.strip_prefix("uke-")?;
    if day.len() != 8 || !day.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(semver::Version::new(day[0..4].parse().ok()?, day[4..6].parse().ok()?, day[6..8].parse().ok()?))
}

/// Ask GitHub for Skyward's newest release, and its zip for the phone
/// `codename` names, as the build of version `running`.
pub fn ask(agent: &ureq::Agent, codename: &str, running: &str, release: Option<&str>) -> Result<Newest> {
    let mut response = agent
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", API_VERSION)
        .header("User-Agent", format!("Skyward/{running}"))
        .call()
        .with_context(|| format!("ask {LATEST}"))?;
    let status = response.status();
    let body = response.body_mut().read_to_string().with_context(|| format!("read the answer of {LATEST}"))?;
    if !status.is_success() {
        bail!(refusal(status, &body));
    }
    newest_for(&body, codename, running, release)
}

/// Where the file a build's `url` hands out is now, as GitHub's API sends
/// the build of version `running` that asks for it on: a short-lived
/// address of the file itself, away from github.com.
pub fn locate(agent: &ureq::Agent, url: &str, running: &str) -> Result<String> {
    let mut response = agent
        .get(url)
        .header("Accept", "application/octet-stream")
        .header("X-GitHub-Api-Version", API_VERSION)
        .header("User-Agent", format!("Skyward/{running}"))
        .config()
        .max_redirects(0)
        .build()
        .call()
        .with_context(|| format!("ask {url}"))?;
    let status = response.status();
    if status.is_redirection() {
        let location = response.headers().get(ureq::http::header::LOCATION).with_context(|| format!("GitHub answered {status}, and names no address"))?;
        return Ok(location.to_str().context("GitHub names an address that is not text")?.to_string());
    }
    ensure!(!status.is_success(), "GitHub sends the file itself in its answer, at no address of its own");
    let body = response.body_mut().read_to_string().with_context(|| format!("read the answer of {url}"))?;
    bail!(refusal(status, &body))
}

/// Why GitHub turned a question down, as it says, as when too many questions
/// came from the address that asked.
fn refusal(status: ureq::http::StatusCode, body: &str) -> String {
    match serde_json::from_str::<Message>(body) {
        Ok(m) => format!("GitHub answered {status}: {}", m.message),
        Err(_) => format!("GitHub answered {status}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What GitHub answered of the newest release on 2026-11-07, with the
    /// parts that do not matter here left out.
    const ANSWERED_013: &str = r#"{"url":"https://api.github.com/repos/kirklin/skyward/releases/437365758","tag_name":"v0.1.3","name":"v0.1.3","draft":false,"prerelease":false,"assets":[{"url":"https://api.github.com/repos/kirklin/skyward/releases/assets/719751468","id":719751468,"name":"SHA256SUMS","label":"","content_type":"application/octet-stream","state":"uploaded","size":2337,"digest":"sha256:052f9ca757baeb2eac78c8e546bcc54178f6bb9bf9e5bde53fa81b3f48448957","browser_download_url":"https://github.com/kirklin/skyward/releases/download/v0.1.3/SHA256SUMS"},{"url":"https://api.github.com/repos/kirklin/skyward/releases/assets/719751598","id":719751598,"name":"skyward-v0.1.3-ishtar-OS3.0.308.0.WMACNXM.zip","label":"Xiaomi 13 Ultra (ishtar)","content_type":"application/zip","state":"uploaded","size":42739608,"digest":"sha256:62b66f7d13a0eb6c9af3359b5ec6f9c223fd9a86b1f8abab3e9d2646cb2ce534","browser_download_url":"https://github.com/kirklin/skyward/releases/download/v0.1.3/skyward-v0.1.3-ishtar-OS3.0.308.0.WMACNXM.zip"},{"url":"https://api.github.com/repos/kirklin/skyward/releases/assets/719751747","id":719751747,"name":"skyward-v0.1.3-nezha-OS4.0.4.0.XPACNXM.zip","label":"Xiaomi 17 Ultra (nezha)","content_type":"application/zip","state":"uploaded","size":43145196,"digest":"sha256:9f6165079529418d8f6635beddfdd9abf9a70c89d69eb467a9922b0db69bfaf1","browser_download_url":"https://github.com/kirklin/skyward/releases/download/v0.1.3/skyward-v0.1.3-nezha-OS4.0.4.0.XPACNXM.zip"}]}"#;

    #[test]
    fn the_newest_release_gives_the_zip_for_the_phone() {
        let n = newest(ANSWERED_013, "ishtar", "0.1.2").unwrap();
        assert_eq!(n.version, "0.1.3");
        assert!(n.newer);
        assert_eq!(
            n.build,
            Some(Build {
                name: "skyward-v0.1.3-ishtar-OS3.0.308.0.WMACNXM.zip".into(),
                url: "https://api.github.com/repos/kirklin/skyward/releases/assets/719751598".into(),
                link: "https://github.com/kirklin/skyward/releases/download/v0.1.3/skyward-v0.1.3-ishtar-OS3.0.308.0.WMACNXM.zip".into(),
                size: 42739608,
                sha256: "62b66f7d13a0eb6c9af3359b5ec6f9c223fd9a86b1f8abab3e9d2646cb2ce534".into(),
            })
        );
        assert_eq!(newest(ANSWERED_013, "nezha", "0.1.2").unwrap().build.unwrap().size, 43145196);
    }

    /// What this fork's own release answered on 2026-12-13: its tag is
    /// dated, and the recovery image is attached as it is.
    const ANSWERED_UKE: &str = r#"{"tag_name":"uke-20261213","assets":[{"url":"https://api.github.com/repos/wangmxy-design/skyward/releases/assets/1","id":1,"name":"skyward-uke-20261213.img","size":104857600,"digest":"sha256:907d76aefd89a3ece4391c8621c4eb2e7fcdfc775a1ed5947cd20b613ec20a4b","browser_download_url":"https://github.com/wangmxy-design/skyward/releases/download/uke-20261213/skyward-uke-20261213.img"},{"url":"https://api.github.com/repos/wangmxy-design/skyward/releases/assets/2","id":2,"name":"skyward-uke-20261213.img.sha256","size":91,"digest":"sha256:a18fc9a67d22fe7b4fac0e69196469c6d2ce9ea95d499b859db3509514440e93","browser_download_url":"https://github.com/wangmxy-design/skyward/releases/download/uke-20261213/skyward-uke-20261213.img.sha256"}]}"#;

    #[test]
    fn the_forks_release_gives_the_image_itself() {
        let n = newest(ANSWERED_UKE, "uke", "0.0.1").unwrap();
        assert_eq!(n.version, "uke-20261213");
        assert!(n.newer, "the dated release is newer than a build before it");
        let build = n.build.unwrap();
        assert_eq!(build.name, "skyward-uke-20261213.img");
        assert_eq!(build.sha256, "907d76aefd89a3ece4391c8621c4eb2e7fcdfc775a1ed5947cd20b613ec20a4b");
        assert_eq!(build.size, 104857600);
        assert_eq!(build.url, "https://api.github.com/repos/wangmxy-design/skyward/releases/assets/1");
        assert_eq!(build.link, "https://github.com/wangmxy-design/skyward/releases/download/uke-20261213/skyward-uke-20261213.img");
    }

    #[test]
    fn a_build_packed_for_a_release_is_up_to_date_with_it() {
        let same = newest_for(ANSWERED_UKE, "uke", "0.0.1", Some("uke-20261213")).unwrap();
        assert!(!same.newer, "the release it was packed for is the newest");
        assert_eq!(same.version, "uke-20261213");
        assert!(same.build.is_some(), "its own build is still named");
        let later = ANSWERED_UKE.replace("uke-20261213", "uke-20261219");
        let next = newest_for(&later, "uke", "0.0.1", Some("uke-20261213")).unwrap();
        assert!(next.newer, "a release on a later day is newer");
        assert_eq!(next.version, "uke-20261219");
        assert_eq!(next.build.unwrap().name, "skyward-uke-20261219.img");
    }

    #[test]
    fn a_zip_is_downloaded_from_where_github_sends_it_then_from_its_link() {
        let build = newest(ANSWERED_013, "ishtar", "0.1.2").unwrap().build.unwrap();
        let link = "https://github.com/kirklin/skyward/releases/download/v0.1.3/skyward-v0.1.3-ishtar-OS3.0.308.0.WMACNXM.zip";
        assert_eq!(build.sources(Some("https://release-assets.githubusercontent.com/a?sig=1".into()), Route::Official), ["https://release-assets.githubusercontent.com/a?sig=1", link]);
        assert_eq!(build.sources(None, Route::Official), [link], "where GitHub's API gave no address");
        assert_eq!(build.sources(None, Route::Mirror(0)), [format!("https://gh-proxy.org/{link}"), link.to_string()], "a mirror takes the link, which stays as the fallback");
        assert_eq!(build.sources(Some("https://x/".into()), Route::Mirror(1)), [format!("https://gh-proxy.com/{link}"), link.to_string()]);
    }

    /// A server on this computer that answers one request with `answer`,
    /// and gives the request it had.
    fn server(answer: String) -> (String, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/repos/kirklin/skyward/releases/assets/719751598", listener.local_addr().unwrap());
        let held = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0u8; 512];
            while !request.ends_with(b"\r\n\r\n") {
                let n = s.read(&mut chunk).unwrap();
                request.extend_from_slice(&chunk[..n]);
            }
            s.write_all(answer.as_bytes()).unwrap();
            String::from_utf8(request).unwrap()
        });
        (url, held)
    }

    #[test]
    fn github_s_api_sends_a_zip_on_to_where_the_file_is() {
        let agent = crate::http::agent(Default::default());
        let sent_on = "HTTP/1.1 302 Found\r\nLocation: https://release-assets.githubusercontent.com/a?sig=1\r\nContent-Length: 0\r\n\r\n";
        let (url, held) = server(sent_on.into());
        assert_eq!(locate(&agent, &url, "0.1.2").unwrap(), "https://release-assets.githubusercontent.com/a?sig=1", "the address, not followed");
        let request = held.join().unwrap().to_lowercase();
        assert!(request.contains("accept: application/octet-stream\r\n"), "asked for the file itself: {request}");
        assert!(request.contains("user-agent: skyward/0.1.2\r\n"), "{request}");
        let why = r#"{"message":"API rate limit exceeded for 203.0.113.7"}"#;
        let (url, _) = server(format!("HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{why}", why.len()));
        assert_eq!(locate(&agent, &url, "0.1.2").unwrap_err().to_string(), "GitHub answered 403 Forbidden: API rate limit exceeded for 203.0.113.7");
        let (url, _) = server("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nPK".into());
        assert!(locate(&agent, &url, "0.1.2").is_err(), "the file itself, with no address to download it from again");
    }

    #[test]
    fn a_release_is_newer_only_than_an_older_build() {
        assert!(!newest(ANSWERED_013, "ishtar", "0.1.3").unwrap().newer, "the same version");
        assert!(!newest(ANSWERED_013, "ishtar", "0.2.0").unwrap().newer, "a build ahead of every release");
        assert!(newest(ANSWERED_013, "ishtar", "0.1.3-rc.1").unwrap().newer, "a build before the release it led to");
        assert!(newest(ANSWERED_013, "ishtar", "0.1").is_err(), "a version this build cannot have");
    }

    #[test]
    fn a_phone_is_found_by_its_whole_codename() {
        assert_eq!(newest(ANSWERED_013, "fuxi", "0.1.2").unwrap().build, None, "a phone the release has no zip for");
        assert_eq!(newest(ANSWERED_013, "ish", "0.1.2").unwrap().build, None, "the start of another phone's codename");
        assert_eq!(newest(ANSWERED_013, "SHA256SUMS", "0.1.2").unwrap().build, None);
    }

    #[test]
    fn a_zip_needs_its_sha256_and_a_release_its_version() {
        let unsummed = ANSWERED_013.replace("\"digest\":\"sha256:62b66f7d13a0eb6c9af3359b5ec6f9c223fd9a86b1f8abab3e9d2646cb2ce534\"", "\"digest\":null");
        let e = newest(&unsummed, "ishtar", "0.1.2").unwrap_err();
        assert_eq!(e.to_string(), "GitHub gives no SHA-256 of skyward-v0.1.3-ishtar-OS3.0.308.0.WMACNXM.zip");
        assert!(newest(&unsummed, "nezha", "0.1.2").is_ok(), "another phone's zip has its own");
        let untagged = ANSWERED_013.replace("\"tag_name\":\"v0.1.3\"", "\"tag_name\":\"nightly\"");
        assert!(newest(&untagged, "ishtar", "0.1.2").is_err());
        assert!(newest("{}", "ishtar", "0.1.2").is_err());
    }
}

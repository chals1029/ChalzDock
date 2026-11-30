use crate::ai::winhttp;
use serde::Deserialize;

const RELEASES_URL_PREFIX: &str = "https://github.com/chals1029/ChalzDock/releases/";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub tag: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Error(String),
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (Version::parse(current), Version::parse(candidate)) {
        (Some(current), Some(candidate)) => candidate > current,
        _ => false,
    }
}

pub fn is_safe_release_url(url: &str) -> bool {
    url.strip_prefix(RELEASES_URL_PREFIX).is_some_and(|path| {
        path.split('/')
            .all(|segment| segment != "." && is_safe_tag(segment))
    })
}

/// Performs a synchronous network request. Call this off the UI thread.
pub fn check_latest_release() -> Result<Option<UpdateInfo>, String> {
    let response = winhttp::request(
        "GET",
        "https://api.github.com/repos/chals1029/ChalzDock/releases?per_page=5",
        &[
            ("Accept", "application/vnd.github+json"),
            ("User-Agent", "ChalzDock-Updater"),
        ],
        None,
    )?;

    if response.status != 200 {
        return Err(format!("GitHub Releases returned HTTP {}", response.status));
    }

    parse_releases(&response.body, current_version())
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Version<'a> {
    // Length first lets decimal components compare numerically without integer overflow.
    core: [(usize, &'a str); 3],
    stage: ReleaseStage<'a>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum ReleaseStage<'a> {
    Prerelease(Vec<PrereleaseIdentifier<'a>>),
    Stable,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum PrereleaseIdentifier<'a> {
    Numeric(usize, &'a str),
    Text(&'a str),
}

impl<'a> Version<'a> {
    fn parse(tag: &'a str) -> Option<Self> {
        let tag = without_tag_prefix(tag);
        let (version, build) = tag
            .split_once('+')
            .map_or((tag, None), |(version, build)| (version, Some(build)));
        if build.is_some_and(|build| !build.split('.').all(valid_identifier)) {
            return None;
        }
        let (core, stage) = match version.split_once('-') {
            Some((core, pre)) => {
                let identifiers = pre
                    .split('.')
                    .map(PrereleaseIdentifier::parse)
                    .collect::<Option<Vec<_>>>()?;
                (core, ReleaseStage::Prerelease(identifiers))
            }
            None => (version, ReleaseStage::Stable),
        };
        let mut components = core.split('.');
        let mut core = [(0, ""); 3];
        for component in &mut core {
            let digits = components.next()?;
            if digits.is_empty()
                || has_leading_zero(digits)
                || !digits.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            *component = (digits.len(), digits);
        }
        if components.next().is_some() {
            return None;
        }
        Some(Self { core, stage })
    }
}

impl<'a> PrereleaseIdentifier<'a> {
    fn parse(id: &'a str) -> Option<Self> {
        if !valid_identifier(id) {
            return None;
        }
        if id.bytes().all(|byte| byte.is_ascii_digit()) {
            return (!has_leading_zero(id)).then_some(Self::Numeric(id.len(), id));
        }
        Some(Self::Text(id))
    }
}

fn without_tag_prefix(tag: &str) -> &str {
    tag.strip_prefix(['v', 'V']).unwrap_or(tag)
}

fn has_leading_zero(digits: &str) -> bool {
    digits.len() > 1 && digits.starts_with('0')
}

fn valid_identifier(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn is_safe_tag(tag: &str) -> bool {
    !tag.is_empty()
        && !tag.contains("..")
        && tag
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

#[derive(Deserialize)]
struct Release {
    #[serde(default)]
    draft: bool,
    tag_name: Option<String>,
}

fn parse_releases(payload: &str, current: &str) -> Result<Option<UpdateInfo>, String> {
    let releases: Vec<Release> = serde_json::from_str(payload)
        .map_err(|err| format!("Invalid GitHub releases data: {err}"))?;
    let latest = releases
        .iter()
        .filter(|release| !release.draft)
        .filter_map(|release| {
            let tag = release.tag_name.as_deref().filter(|tag| is_safe_tag(tag))?;
            Some((Version::parse(tag)?, tag))
        })
        .max_by(|a, b| a.0.cmp(&b.0));

    Ok(latest
        .filter(|(_, tag)| is_newer_version(current, tag))
        .map(|(_, tag)| UpdateInfo {
            version: without_tag_prefix(tag).to_owned(),
            tag: tag.to_owned(),
            url: format!("{RELEASES_URL_PREFIX}tag/{tag}"),
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_numeric_core_before_release_stage() {
        for (current, candidate, expected) in [
            ("0.1.0", "v0.1.1-beta", true),
            ("0.1.1", "V0.1.1-beta", false),
            ("0.1.1", "v0.1.2-beta", true),
            ("0.1.1", "v0.1.1", false),
            ("0.1.1-beta", "0.1.1", true),
            ("0.9.9", "0.10.0-beta", true),
            ("0.99.99", "1.0.0", true),
            ("2.0.0-beta", "1.99.99", false),
        ] {
            assert_eq!(
                is_newer_version(current, candidate),
                expected,
                "{current} vs {candidate}"
            );
        }
    }

    #[test]
    fn compares_prerelease_identifiers_by_semver_precedence() {
        assert!(is_newer_version("0.1.1-beta.1", "0.1.1-beta.2"));
        assert!(is_newer_version("0.1.1-beta.2", "0.1.1-beta.10"));
        assert!(!is_newer_version("0.1.1-beta.10", "0.1.1-beta.2"));
        assert!(is_newer_version("0.1.1-beta.10", "0.1.1-beta.rc"));
        assert!(is_newer_version("0.1.1-beta", "0.1.1-beta.2"));
        assert!(is_newer_version("0.1.1-beta", "0.1.1"));
        assert!(!is_newer_version("0.1.1-beta", "0.1.1-beta"));
    }

    #[test]
    fn ignores_build_metadata_for_precedence() {
        assert!(!is_newer_version("0.1.1+first", "0.1.1+second"));
        assert!(is_newer_version("0.1.1-rc.1", "0.1.1+build"));
    }

    #[test]
    fn rejects_invalid_versions() {
        for invalid in [
            "",
            "latest",
            "0.1",
            "0.1.1.0",
            "0.01.1",
            "1.0.0-",
            "1.0.0-beta.01",
            "1.0.0+.",
            "vV1.0.0",
        ] {
            assert!(!is_newer_version("0.0.0", invalid), "{invalid}");
            assert!(!is_newer_version(invalid, "1.0.0"), "{invalid}");
        }
    }

    #[test]
    fn finds_highest_valid_nondraft_release_even_if_it_is_a_prerelease() {
        let payload = r#"[
            {"draft":true,"tag_name":"v9.0.0","html_url":"https://example.com/draft"},
            {"draft":false,"tag_name":"latest","html_url":"https://example.com/invalid"},
            {"draft":false,"tag_name":"v0.1.1","html_url":"https://example.com/stable"},
            {"draft":false,"tag_name":"V0.1.2-beta","html_url":"https://example.com/beta"}
        ]"#;

        assert_eq!(
            parse_releases(payload, "0.1.1").unwrap(),
            Some(UpdateInfo {
                version: "0.1.2-beta".into(),
                tag: "V0.1.2-beta".into(),
                url: "https://github.com/chals1029/ChalzDock/releases/tag/V0.1.2-beta".into(),
            })
        );
    }

    #[test]
    fn ignores_equal_releases_and_drafts() {
        let payload = r#"[
            {"draft":true,"tag_name":"v1.0.0"},
            {"draft":false,"tag_name":"v0.1.1","html_url":"https://example.com/release"}
        ]"#;

        assert_eq!(parse_releases(payload, "0.1.1").unwrap(), None);
        assert_eq!(parse_releases("[]", "0.1.1").unwrap(), None);
    }

    #[test]
    fn builds_its_own_release_url_and_ignores_unsafe_tags() {
        let payload = r#"[
            {"tag_name":"v9.0.0+build"},
            {"tag_name":"v10.0.0/../../other"},
            {"tag_name":"v11.0.0-beta..2"},
            {"tag_name":"v12.0.0%2f"},
            {"tag_name":""},
            {"tag_name":"v0.1.1","html_url":"https://example.com/untrusted"}
        ]"#;

        let update = parse_releases(payload, "0.1.1-beta").unwrap().unwrap();
        assert_eq!(update.tag, "v0.1.1");
        assert_eq!(
            update.url,
            "https://github.com/chals1029/ChalzDock/releases/tag/v0.1.1"
        );
        assert!(is_safe_release_url(&update.url));
    }

    #[test]
    fn rejects_untrusted_release_urls() {
        for url in [
            "https://example.com/chals1029/ChalzDock/releases/tag/v0.1.1",
            "https://github.com/chals1029/ChalzDock/releases-other/tag/v0.1.1",
            "http://github.com/chals1029/ChalzDock/releases/tag/v0.1.1",
            "https://github.com/chals1029/ChalzDock/releases/../issues",
            "https://github.com/chals1029/ChalzDock/releases/tag/%2e%2e",
            "https://github.com/chals1029/ChalzDock/releases/tag/v0.1.1\n",
            "https://github.com/chals1029/ChalzDock/releases/tag/v0.1.1\u{2003}",
        ] {
            assert!(!is_safe_release_url(url), "{url:?}");
        }
    }

    #[test]
    fn rejects_non_array_responses() {
        assert!(parse_releases(r#"{"message":"rate limited"}"#, "0.1.1").is_err());
    }
}

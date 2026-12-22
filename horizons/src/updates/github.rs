//! The repository also publishes Mini Todo and mobile builds. Even older Mini
//! Todo releases have plain v* tags, so the package name is part of the identity.
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{io::Read, time::Duration};

const INSTALLED: &str = env!("CARGO_PKG_VERSION");
const API: &str = "https://api.github.com/repos/woodwm/mini-todo/releases";
const DOWNLOAD: &str = "https://github.com/woodwm/mini-todo/releases/download";
pub(super) const TARGET: (&str, &str) = (std::env::consts::OS, std::env::consts::ARCH);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Release {
    pub version: String,
    pub notes: String,
    pub downloads: Vec<(String, String)>,
}

pub(super) fn packages(version: &str, target: (&str, &str)) -> Vec<(&'static str, String)> {
    match target {
        ("macos", "aarch64") => vec![
            ("DMG", format!("Bearing-{version}-macOS-arm64.dmg")),
            ("DMG", format!("Bearing-{version}.dmg")),
        ],
        ("windows", "x86_64") => vec![("ZIP", format!("bearing-{version}-windows-x86_64.zip"))],
        ("linux", "x86_64") => [("DEB", "deb"), ("RPM", "rpm"), ("TAR.GZ", "tar.gz")]
            .map(|(label, ext)| (label, format!("bearing-{version}-linux-x86_64.{ext}")))
            .into(),
        _ => vec![],
    }
}

fn newer(version: &str) -> Option<Version> {
    let v = Version::parse(version).ok()?;
    (v.pre.is_empty() && v.cmp_precedence(&Version::parse(INSTALLED).ok()?).is_gt()).then_some(v)
}

impl Release {
    // Treat persisted links as untrusted, even when they came from an earlier check.
    pub fn valid(&self) -> bool {
        newer(&self.version).is_some()
            && !self.downloads.is_empty()
            && self.downloads.iter().all(|(label, url)| {
                packages(&self.version, TARGET).iter().any(|(kind, file)| {
                    label == kind && *url == format!("{DOWNLOAD}/v{}/{file}", self.version)
                })
            })
    }
}

#[derive(Deserialize)]
struct Entry {
    tag_name: String,
    prerelease: bool,
    draft: bool,
    body: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
}

fn candidate(entry: Entry, target: (&str, &str)) -> Option<(Version, Release)> {
    if entry.draft || entry.prerelease {
        return None;
    }
    let version = entry.tag_name.strip_prefix('v')?;
    let v = newer(version)?;
    // Construct the links locally, never pass arbitrary API URLs to the browser.
    let mut downloads: Vec<_> = packages(version, target)
        .into_iter()
        .filter(|(_, file)| entry.assets.iter().any(|a| a.name == *file))
        .map(|(label, file)| (label.to_owned(), format!("{DOWNLOAD}/v{version}/{file}")))
        .collect();
    // Both names can appear during a migration. Prefer the architecture-specific DMG.
    downloads.dedup_by(|a, b| a.0 == b.0);
    if downloads.is_empty() {
        return None;
    }
    let body = entry.body.unwrap_or_default();
    let mut chars = body.trim().chars();
    let mut notes: String = chars.by_ref().take(600).collect();
    if chars.next().is_some() {
        notes.push('…');
    }
    Some((
        v,
        Release {
            version: version.into(),
            notes,
            downloads,
        },
    ))
}

pub(crate) fn check() -> Result<Option<Release>, String> {
    if packages(INSTALLED, TARGET).is_empty() {
        return Err("No downloads are available for this platform.".into());
    }
    let client = reqwest::blocking::Client::builder()
        .user_agent(concat!("Bearing/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| "Could not start the update check.")?;
    let mut best = None;
    for page in 1..=5 {
        let response = client
            .get(format!("{API}?per_page=100&page={page}"))
            .send()
            .and_then(reqwest::blocking::Response::error_for_status)
            .map_err(|_| "Could not reach GitHub. Try again later.")?;
        let entries: Vec<Entry> = serde_json::from_reader(response.take(8 * 1024 * 1024))
            .map_err(|_| "Could not read GitHub releases.")?;
        let last = entries.len() < 100;
        best = entries
            .into_iter()
            .filter_map(|e| candidate(e, TARGET))
            .chain(best)
            .max_by(|a, b| a.0.cmp_precedence(&b.0));
        if last {
            break;
        }
    }
    Ok(best.map(|(_, release)| release))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC: (&str, &str) = ("macos", "aarch64");

    fn entry(tag: &str, file: &str) -> Entry {
        Entry {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            body: None,
            assets: vec![Asset { name: file.into() }],
        }
    }

    #[test]
    #[ignore = "contacts the public GitHub releases API"]
    fn live_release_check() {
        if let Some(release) = check().unwrap() {
            assert!(release.valid());
        }
    }

    #[test]
    fn filters_by_product_channel_and_version() {
        let file = "Bearing-99.0.0.dmg";
        for tag in ["mobile-v99.0.0", "mini-todo-v99.0.0", "v98.0.0", "invalid"] {
            assert!(candidate(entry(tag, file), MAC).is_none());
        }
        assert!(candidate(entry("v99.0.0", "mini-todo.dmg"), MAC).is_none());
        assert!(candidate(entry("v99.0.0-rc.1", "Bearing-99.0.0-rc.1.dmg"), MAC).is_none());
        let mut release = entry("v99.0.0", file);
        release.draft = true;
        assert!(candidate(release, MAC).is_none());
        let mut release = entry("v99.0.0", file);
        release.prerelease = true;
        assert!(candidate(release, MAC).is_none());
        assert!(newer(INSTALLED).is_none());
        assert!(newer("0.0.0").is_none());
        assert!(newer("99.10.0").unwrap() > newer("99.9.0").unwrap());
    }

    #[test]
    fn selects_only_matching_packages() {
        for (target, file, label) in [
            (MAC, "Bearing-99.0.0-macOS-arm64.dmg", "DMG"),
            (MAC, "Bearing-99.0.0.dmg", "DMG"),
            (
                ("windows", "x86_64"),
                "bearing-99.0.0-windows-x86_64.zip",
                "ZIP",
            ),
            (
                ("linux", "x86_64"),
                "bearing-99.0.0-linux-x86_64.tar.gz",
                "TAR.GZ",
            ),
        ] {
            let (_, release) = candidate(entry("v99.0.0", file), target).unwrap();
            assert_eq!(
                release.downloads,
                vec![(label.into(), format!("{DOWNLOAD}/v99.0.0/{file}"))]
            );
            assert!(candidate(entry("v99.0.0", file), ("linux", "aarch64")).is_none());
        }
    }

    #[test]
    fn prefers_arm64_dmg_without_duplicate_actions() {
        let mut release = entry("v99.0.0", "Bearing-99.0.0.dmg");
        let name = "Bearing-99.0.0-macOS-arm64.dmg";
        release.assets.push(Asset { name: name.into() });
        let (_, release) = candidate(release, MAC).unwrap();
        assert_eq!(release.downloads.len(), 1);
        assert!(release.downloads[0].1.ends_with(name));
        assert!(candidate(entry("v99.0.0", "Bearing-99.0.0-macOS-x86_64.dmg"), MAC).is_none());
    }

    #[test]
    fn rejects_modified_cache_links() {
        for (_, file) in packages("99.0.0", TARGET) {
            let (_, mut release) = candidate(entry("v99.0.0", &file), TARGET).unwrap();
            assert!(release.valid());
            release.downloads[0].1 = "https://example.com/".into();
            assert!(!release.valid());
        }
    }
}

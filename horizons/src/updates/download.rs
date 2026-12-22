//! Runs on a worker thread. Only the verified file gets a package extension.
use super::{github, verify};
use reqwest::{
    StatusCode, Url,
    blocking::{Client, Response},
    redirect::Policy,
};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const MAX_PACKAGE: u64 = 1024 * 1024 * 1024;
const DAY: Duration = Duration::from_secs(86400);
const PARTIAL: &str = ".bearing-part-";

fn github_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(
            url.host_str(),
            Some(
                "github.com"
                    | "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
            )
        )
}

fn active(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("Download cancelled.".into())
    } else {
        Ok(())
    }
}

fn get(client: &Client, url: &str, cancel: &AtomicBool) -> Result<Response, String> {
    active(cancel)?;
    let response = client
        .get(url)
        .send()
        .map_err(|_| "Could not reach GitHub. Try again later.")?;
    if response.status() != StatusCode::OK {
        return Err(format!(
            "GitHub could not provide the update file ({}).",
            response.status()
        ));
    }
    Ok(response)
}

fn metadata(response: impl Read, limit: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    response
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read release metadata.")?;
    if bytes.is_empty() || bytes.len() as u64 > limit {
        return Err("Unexpected release metadata size.".into());
    }
    Ok(bytes)
}

fn stream(
    mut source: impl Read,
    mut file: impl Write,
    total: Option<u64>,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<(), String> {
    if total.is_some_and(|n| n == 0 || n > MAX_PACKAGE) {
        return Err("Unexpected package size.".into());
    }
    let mut buf = [0; 64 * 1024];
    let mut received = 0;
    let mut last = Instant::now();
    progress(0, total);
    loop {
        active(cancel)?;
        let n = source
            .read(&mut buf)
            .map_err(|_| "Download interrupted. Try again.")?;
        if n == 0 {
            break;
        }
        received += n as u64;
        if received > total.unwrap_or(MAX_PACKAGE) {
            return Err("The package exceeded its expected size.".into());
        }
        file.write_all(&buf[..n])
            .map_err(|_| "Could not save the update. Check available disk space.")?;
        if last.elapsed() >= Duration::from_millis(100) {
            progress(received, total);
            last = Instant::now();
        }
    }
    active(cancel)?;
    if received == 0 || total.is_some_and(|n| n != received) {
        return Err("Incomplete download. Try again.".into());
    }
    progress(received, total);
    Ok(())
}

fn expired(name: &str, age: Duration) -> bool {
    if let Some(suffix) = name.strip_prefix(PARTIAL) {
        return age > DAY
            && suffix.len() == 12
            && suffix.bytes().all(|c| c.is_ascii_alphanumeric());
    }
    if age <= DAY * 30 {
        return false;
    }
    let Some(version) = name
        .strip_prefix("Bearing-")
        .and_then(|s| {
            s.strip_suffix("-macOS-arm64.dmg")
                .or_else(|| s.strip_suffix(".dmg"))
        })
        .or_else(|| {
            name.strip_prefix("bearing-")?
                .split_once('-')
                .map(|(v, _)| v)
        })
    else {
        return false;
    };
    semver::Version::parse(version).is_ok()
        && github::packages(version, github::TARGET)
            .iter()
            .any(|(_, file)| file == name)
}

fn cleanup(cache: &Path) {
    let Ok(entries) = fs::read_dir(cache) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(info) = entry.metadata() else { continue };
        if info.is_file()
            && let Some(age) = info.modified().ok().and_then(|t| t.elapsed().ok())
            && let Some(name) = entry.file_name().to_str()
            && expired(name, age)
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

pub(super) fn run(
    url: &str,
    cancel: &AtomicBool,
    progress: impl FnMut(u64, Option<u64>),
) -> Result<verify::Package, String> {
    // The caller validates the complete package URL against the selected release.
    let (base, filename) = url.rsplit_once('/').ok_or("Invalid package URL.")?;
    let client = Client::builder()
        .user_agent(concat!("Bearing/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() <= 5 && github_url(attempt.url()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| "Could not start the download.")?;
    let sums = format!("{base}/SHA256SUMS.txt");
    let manifest = metadata(get(&client, &sums, cancel)?, 16 * 1024)?;
    let signature = if verify::signed() {
        Some(metadata(get(&client, &format!("{sums}.sig"), cancel)?, 64)?)
    } else {
        None
    };
    let expected = verify::expected(&manifest, signature.as_deref(), filename)?;
    let cache = dirs::cache_dir()
        .ok_or("No application cache available.")?
        .join("Bearing")
        .join("updates");
    fs::create_dir_all(&cache).map_err(|_| "Could not create the update cache.")?;
    if !fs::symlink_metadata(&cache).is_ok_and(|m| m.is_dir()) {
        return Err("Invalid update cache directory.".into());
    }
    cleanup(&cache);
    let mut file = tempfile::Builder::new()
        .prefix(PARTIAL)
        .rand_bytes(12)
        .tempfile_in(cache)
        .map_err(|_| "Could not create a temporary download.")?;
    let response = get(&client, url, cancel)?;
    let total = response.content_length();
    stream(response, &mut file, total, cancel, progress)?;
    verify::finish(file, filename, expected, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_with_or_without_content_length() {
        let cancel = AtomicBool::new(false);
        let input = vec![7; 100_000];
        for total in [None, Some(100_000)] {
            let mut out = Vec::new();
            let mut events = Vec::new();
            stream(&input[..], &mut out, total, &cancel, |n, t| {
                events.push((n, t))
            })
            .unwrap();
            assert_eq!(out, input);
            assert_eq!(events.first(), Some(&(0, total)));
            assert_eq!(events.last(), Some(&(100_000, total)));
        }
    }

    #[test]
    fn interrupted_or_cancelled_downloads_leave_no_partial_files() {
        let dir = tempfile::tempdir().unwrap();
        for total in [0, 2, 4, MAX_PACKAGE + 1, 3] {
            let file = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
            let cancel = AtomicBool::new(false);
            assert!(
                stream(&b"abc"[..], file, Some(total), &cancel, |_, _| {
                    if total == 3 {
                        cancel.store(true, Ordering::Relaxed);
                    }
                })
                .is_err()
            );
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        }
        assert!(metadata(&[0; 65][..], 64).is_err());
        assert!(metadata(&[][..], 64).is_err());
    }

    #[test]
    fn restricts_redirects_and_cleanup() {
        for unsafe_url in [
            "http://github.com",
            "https://github.com.evil.test",
            "https://github.com@evil.test",
            "https://github.com:8000",
        ] {
            assert!(!github_url(&Url::parse(unsafe_url).unwrap()));
        }
        assert!(github_url(
            &Url::parse("https://release-assets.githubusercontent.com/file").unwrap()
        ));
        assert!(!expired(".bearing-part-123456789abc", DAY));
        assert!(expired(".bearing-part-123456789abc", DAY * 2));
        assert!(!expired("bearing-not-ours.zip", DAY * 40));
        for (_, file) in github::packages("0.1.0", github::TARGET) {
            assert!(!expired(&file, DAY * 2));
            assert!(expired(&file, DAY * 31));
        }
    }
}

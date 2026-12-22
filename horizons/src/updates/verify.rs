//! Verify the exact manifest bytes, then publish only a matching package.
use ring::{digest, signature};
use std::{
    fs::{self, File},
    io::Read,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};
use tempfile::NamedTempFile;

const KEY: &str = include_str!("../../update-public-key.hex");
const BAD_MANIFEST: &str = "Invalid release checksums.";
const BAD_FILE: &str = "Cannot read the update package. Download it again.";

pub(super) fn signed() -> bool {
    !KEY.trim().is_empty()
}

fn authenticate(key: &str, manifest: &[u8], signature: Option<&[u8]>) -> Result<(), String> {
    let mut bytes = [0; 32];
    hex::decode_to_slice(key, &mut bytes).map_err(|_| "Invalid built-in update key.")?;
    let signature = signature.ok_or("Missing release signature.")?;
    signature::UnparsedPublicKey::new(&signature::ED25519, bytes)
        .verify(manifest, signature)
        .map_err(|_| "Invalid release signature.".into())
}

pub(super) fn expected(
    manifest: &[u8],
    signature: Option<&[u8]>,
    filename: &str,
) -> Result<[u8; 32], String> {
    if signed() {
        authenticate(KEY.trim(), manifest, signature)?;
    }
    checksum(manifest, filename)
}

// prepare-release.sh uses sha256sum in text mode with two spaces before the name.
fn checksum(manifest: &[u8], filename: &str) -> Result<[u8; 32], String> {
    let mut found = None;
    for line in std::str::from_utf8(manifest)
        .map_err(|_| BAD_MANIFEST)?
        .lines()
    {
        let (hash, name) = line.split_once("  ").ok_or(BAD_MANIFEST)?;
        if !safe_name(name) {
            return Err(BAD_MANIFEST.into());
        }
        let mut bytes = [0; 32];
        hex::decode_to_slice(hash, &mut bytes).map_err(|_| BAD_MANIFEST)?;
        if name == filename && found.replace(bytes).is_some() {
            return Err(BAD_MANIFEST.into());
        }
    }
    found.ok_or_else(|| "No checksum for this package.".into())
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-_+".contains(&c))
}

#[derive(Clone, Debug)]
pub(crate) struct Package {
    pub(super) path: PathBuf,
    checksum: [u8; 32],
}

impl Package {
    pub(super) fn recheck(&self) -> Result<(), String> {
        if !fs::symlink_metadata(&self.path).is_ok_and(|meta| meta.is_file()) {
            return Err(BAD_FILE.into());
        }
        let file = File::open(&self.path).map_err(|_| BAD_FILE)?;
        check(file, self.checksum, &AtomicBool::new(false))
    }
}

fn check(mut file: File, expected: [u8; 32], cancel: &AtomicBool) -> Result<(), String> {
    let mut hash = digest::Context::new(&digest::SHA256);
    let mut buffer = [0; 65536];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Download cancelled.".into());
        }
        let n = file.read(&mut buffer).map_err(|_| BAD_FILE)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    if hash.finish().as_ref() != expected {
        return Err("Update checksum mismatch. Download it again.".into());
    }
    Ok(())
}

// Keep the system's download protections when using the in-app downloader.
#[cfg(target_os = "macos")]
fn quarantine(path: &std::path::Path) -> Result<(), String> {
    let timestamp = chrono::Utc::now().timestamp();
    let status = std::process::Command::new("/usr/bin/xattr")
        .args(["-w", "com.apple.quarantine"])
        .arg(format!("0081;{timestamp:x};Bearing;"))
        .arg(path)
        .status();
    if !status.is_ok_and(|s| s.success()) {
        return Err("Could not mark this package as downloaded. Try your browser.".into());
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn quarantine(path: &std::path::Path) -> Result<(), String> {
    let mut zone = path.as_os_str().to_owned();
    zone.push(":Zone.Identifier");
    fs::write(zone, b"[ZoneTransfer]\r\nZoneId=3\r\n")
        .map_err(|_| "Could not mark this package as downloaded. Try your browser.".into())
}

pub(super) fn finish(
    temp: NamedTempFile,
    filename: &str,
    expected: [u8; 32],
    cancel: &AtomicBool,
) -> Result<Package, String> {
    if !safe_name(filename) {
        return Err("Invalid package name.".into());
    }
    // reopen checks file identity and provides an independent cursor at offset zero.
    check(temp.reopen().map_err(|_| BAD_FILE)?, expected, cancel)?;
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    quarantine(temp.path())?;
    let path = temp.path().with_file_name(filename);
    if cancel.load(Ordering::Relaxed) {
        return Err("Download cancelled.".into());
    }
    temp.persist(&path)
        .map_err(|_| "Cannot save the verified update.")?;
    Ok(Package {
        path,
        checksum: expected,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::KeyPair;
    use std::io::Write;

    const NAME: &str = "Bearing-1.0.0.dmg";
    const SHA: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn exact_unambiguous_checksum_required() {
        let line = format!("{SHA}  {NAME}\n");
        assert_eq!(hex::encode(checksum(line.as_bytes(), NAME).unwrap()), SHA);
        for bad in [
            line.repeat(2),
            format!("{SHA}  {NAME}.other"),
            format!("xyz  {NAME}"),
            format!("{SHA}  ../{NAME}"),
            format!("{SHA} {NAME}"),
        ] {
            assert!(checksum(bad.as_bytes(), NAME).is_err());
        }
    }

    #[test]
    fn accepts_release_script_signature() {
        // Produced by scripts/sign-release.sh with an ephemeral OpenSSL key.
        let key = "522a93425d9fcb924b0af00fa88f42d46d856410ddc1d8e0f8feda4e0fcf8c3c";
        let signature = hex::decode(concat!(
            "9e6ae6e4e724b89e865b5a8c5e572cc6e8090a631b23ae1ddf72fcd17f7bdbd4",
            "c21c2f1e5635797d11e156203271e88dd9676f055099e32ae0a34c96843bf002"
        ))
        .unwrap();
        authenticate(key, b"test release\n", Some(&signature)).unwrap();
    }

    #[test]
    fn signed_manifest_requires_exact_bytes_and_valid_key() {
        let pair = signature::Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let key = hex::encode(pair.public_key());
        let data = b"release\n";
        let sig = pair.sign(data);
        authenticate(&key, data, Some(sig.as_ref())).unwrap();
        assert!(authenticate("bad", data, Some(sig.as_ref())).is_err());
        assert!(authenticate(&key, data, None).is_err());
        assert!(authenticate(&key, b"release", Some(sig.as_ref())).is_err());
    }

    #[test]
    fn only_verified_files_are_published_and_opened() {
        let dir = tempfile::tempdir().unwrap();
        let temp = || {
            let mut temp = NamedTempFile::new_in(dir.path()).unwrap();
            temp.write_all(b"abc").unwrap();
            temp
        };
        let cancel = AtomicBool::new(false);
        let mut expected = [0; 32];
        hex::decode_to_slice(SHA, &mut expected).unwrap();
        assert!(finish(temp(), NAME, [0; 32], &cancel).is_err());
        assert!(finish(temp(), "../oops", expected, &cancel).is_err());
        assert!(finish(temp(), NAME, expected, &AtomicBool::new(true)).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        let package = finish(temp(), NAME, expected, &cancel).unwrap();
        package.recheck().unwrap();
        fs::write(&package.path, b"changed").unwrap();
        assert!(package.recheck().is_err());
    }
}

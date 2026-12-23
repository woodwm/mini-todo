//! The operating system and kind of installation, as fixed values and version numbers.
use std::fmt;

#[derive(Debug, PartialEq, Eq)]
// Each number with its width, so that 24.04 does not read as 24.4.
pub(crate) struct Version([(u32, usize); 3], usize);

impl Version {
    // Anything but up to three numbers is dropped, so a custom label cannot get in.
    #[cfg_attr(target_os = "windows", allow(dead_code))]
    fn parse(text: &str) -> Option<Self> {
        let mut numbers = [(0, 0); 3];
        let mut count = 0;
        for part in text.trim().split('.') {
            *numbers.get_mut(count)? = (part.parse().ok()?, part.len().min(4));
            count += 1;
        }
        Some(Self(numbers, count))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, (number, width)) in self.0.iter().take(self.1).enumerate() {
            let dot = if i == 0 { "" } else { "." };
            write!(f, "{dot}{number:0width$}")?;
        }
        Ok(())
    }
}

pub(crate) struct System {
    name: &'static str,
    version: Option<Version>,
}

impl fmt::Display for System {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)?;
        match &self.version {
            Some(version) => write!(f, " {version}"),
            None => f.write_str(" (version unknown)"),
        }
    }
}

impl System {
    #[cfg(target_os = "macos")]
    pub fn current() -> Self {
        let version = std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist")
            .ok()
            .and_then(|plist| {
                let (_, rest) = plist.split_once("<key>ProductVersion</key>")?;
                let (_, rest) = rest.split_once("<string>")?;
                Version::parse(rest.split_once("</string>")?.0)
            });
        Self {
            name: "macOS",
            version,
        }
    }

    #[cfg(target_os = "windows")]
    pub fn current() -> Self {
        let found = windows_version::OsVersion::current();
        Self {
            name: "Windows",
            version: Some(Version(
                [(found.major, 0), (found.minor, 0), (found.build, 0)],
                3,
            )),
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    pub fn current() -> Self {
        Self::from_os_release(&std::fs::read_to_string("/etc/os-release").unwrap_or_default())
    }

    #[cfg(any(test, not(any(target_os = "macos", target_os = "windows"))))]
    fn from_os_release(text: &str) -> Self {
        let value = |key: &str| {
            text.lines()
                .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
                .map(|value| value.trim_matches(['"', '\'']))
        };
        // Only well-known distributions are named. Others could be private builds.
        let name = match value("ID") {
            Some("ubuntu") => "Ubuntu",
            Some("debian") => "Debian",
            Some("fedora") => "Fedora",
            Some("arch") => "Arch Linux",
            Some("linuxmint") => "Linux Mint",
            Some("pop") => "Pop!_OS",
            Some("opensuse-leap" | "opensuse-tumbleweed") => "openSUSE",
            Some("rhel") => "Red Hat Enterprise Linux",
            _ => "Linux",
        };
        Self {
            name,
            version: value("VERSION_ID").and_then(Version::parse),
        }
    }
}

/// How this copy of Bearing is installed, judged from where its executable is.
#[derive(Clone, Copy)]
pub(crate) enum Install {
    AppBundle,
    SystemPackage,
    Standalone,
}

impl Install {
    pub fn current() -> Self {
        let Ok(exe) = std::env::current_exe() else {
            return Self::Standalone;
        };
        if cfg!(target_os = "macos") && exe.to_string_lossy().contains(".app/Contents/MacOS/") {
            Self::AppBundle
        } else if cfg!(target_os = "linux") && exe.starts_with("/usr") {
            Self::SystemPackage
        } else {
            Self::Standalone
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AppBundle => "macOS app bundle",
            Self::SystemPackage => "system package",
            Self::Standalone => "standalone executable",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_names_and_numbers_are_reported() {
        let system = |text| System::from_os_release(text).to_string();
        assert_eq!(system("ID=ubuntu\nVERSION_ID=\"24.04\"\n"), "Ubuntu 24.04");
        assert_eq!(
            system("ID=ada-laptop\nVERSION_ID=ada\n"),
            "Linux (version unknown)"
        );
        assert_eq!(Version::parse("15.1.0").unwrap().to_string(), "15.1.0");
        assert_eq!(Version::parse("1.2.3.4"), None);
        assert_eq!(Version::parse("15 beta"), None);
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    #[test]
    fn this_computer_has_a_version() {
        assert!(System::current().version.is_some());
    }
}

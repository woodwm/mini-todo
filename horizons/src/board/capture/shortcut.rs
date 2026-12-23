//! Quick Capture's global shortcut as data: which keys are allowed, how they read on each
//! platform, and how they are saved. Nothing here talks to the system.
use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::board) enum Platform {
    Mac,
    Windows,
    Linux,
}

#[cfg(test)]
thread_local! {
    static TEST_PLATFORM: std::cell::Cell<Option<Platform>> = const { std::cell::Cell::new(None) };
}

impl Platform {
    pub(in crate::board) fn current() -> Self {
        #[cfg(test)]
        if let Some(platform) = TEST_PLATFORM.get() {
            return platform;
        }
        if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    /// Lets one test run behave like another platform.
    #[cfg(all(test, any(windows_menu, all(target_os = "macos", feature = "preview"))))]
    pub(super) fn pretend(platform: Self) {
        TEST_PLATFORM.set(Some(platform));
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::board) struct Mods {
    pub(super) control: bool,
    /// Option on macOS.
    pub(super) alt: bool,
    pub(super) shift: bool,
    /// Command on macOS. The Windows or Super key elsewhere, which is never accepted.
    pub(super) command: bool,
}

impl Mods {
    fn count(self) -> usize {
        [self.control, self.alt, self.shift, self.command]
            .into_iter()
            .filter(|&held| held)
            .count()
    }

    /// The held modifiers as this platform writes them, such as `⌃⌘` or `Ctrl+Alt+`.
    pub(super) fn text(self, platform: Platform) -> String {
        let names = match platform {
            Platform::Mac => ["⌃", "⌥", "⇧", "⌘"],
            Platform::Windows => ["Ctrl+", "Alt+", "Shift+", "Win+"],
            Platform::Linux => ["Ctrl+", "Alt+", "Shift+", "Super+"],
        };
        [self.control, self.alt, self.shift, self.command]
            .into_iter()
            .zip(names)
            .filter_map(|(held, name)| held.then_some(name))
            .collect()
    }
}

/// The keys a shortcut can end with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::board) enum Key {
    Space,
    /// An upper-case ASCII letter.
    Letter(u8),
    /// An ASCII digit.
    Digit(u8),
    /// F1 to F12.
    Function(u8),
}

impl Key {
    pub(super) fn letter(c: char) -> Option<Self> {
        c.is_ascii_alphabetic()
            .then(|| Self::Letter(c.to_ascii_uppercase() as u8))
    }

    pub(super) fn digit(c: char) -> Option<Self> {
        c.is_ascii_digit().then_some(Self::Digit(c as u8))
    }

    /// Reads GPUI's name for a key.
    fn named(name: &str) -> Option<Self> {
        if name == "space" {
            return Some(Self::Space);
        }
        if let Some(number) = name.strip_prefix('f')
            && !number.is_empty()
        {
            return match number.parse() {
                Ok(n @ 1..=12) if !number.starts_with('0') => Some(Self::Function(n)),
                _ => None,
            };
        }
        let mut chars = name.chars();
        let c = chars.next().filter(|_| chars.next().is_none())?;
        Self::letter(c).or_else(|| Self::digit(c))
    }

    fn name(self) -> String {
        match self {
            Self::Space => "Space".into(),
            Self::Letter(c) | Self::Digit(c) => char::from(c).into(),
            Self::Function(n) => format!("F{n}"),
        }
    }

    /// The lower-case spelling that is saved and that GPUI uses.
    fn saved(self) -> String {
        self.name().to_ascii_lowercase()
    }

    /// The X11 keysym of the unshifted key.
    #[cfg(any(test, target_os = "linux", target_os = "freebsd"))]
    pub(super) fn keysym(self) -> u32 {
        match self {
            Self::Space => 0x20,
            Self::Letter(c) => u32::from(c.to_ascii_lowercase()),
            Self::Digit(c) => u32::from(c),
            Self::Function(n) => 0xffbe + u32::from(n) - 1,
        }
    }

    /// The Windows virtual-key code.
    #[cfg(any(test, target_os = "windows"))]
    pub(super) fn virtual_key(self) -> u32 {
        match self {
            Self::Space => 0x20,
            Self::Letter(c) | Self::Digit(c) => u32::from(c),
            Self::Function(n) => 0x70 + u32::from(n) - 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::board) struct Shortcut {
    pub(super) mods: Mods,
    pub(super) key: Key,
}

impl Shortcut {
    /// Accepts the keys, or says briefly why not and what would work.
    pub(super) fn check(mods: Mods, key: Option<Key>, platform: Platform) -> Result<Self, String> {
        let mac = platform == Platform::Mac;
        if mods.command && !mac {
            let name = if platform == Platform::Windows {
                "Windows"
            } else {
                "Super"
            };
            return Err(format!(
                "The {name} key belongs to your desktop. Use Ctrl or Alt, such as Ctrl+Alt+K."
            ));
        }
        let Some(key) = key else {
            let example = if mac { "⌃⌘K" } else { "Ctrl+Alt+K" };
            return Err(format!(
                "That key can’t be used. Choose a letter, number, Space or F1–F12, such as {example}."
            ));
        };
        let shortcut = Self { mods, key };
        let pressed = shortcut.text(platform);
        match key {
            Key::Space | Key::Function(_) => {
                if mods.control || mods.alt || mods.command {
                    return Ok(shortcut);
                }
                let why = if key == Key::Space {
                    "would stop you typing spaces"
                } else {
                    "is needed by other apps"
                };
                let add = Mods {
                    control: true,
                    alt: key == Key::Space,
                    ..Mods::default()
                };
                let better = Self { mods: add, key }.text(platform);
                Err(format!(
                    "{pressed} alone {why}. Add a modifier, such as {better}."
                ))
            }
            Key::Letter(_) | Key::Digit(_) => {
                if (mods.control || mods.command) && mods.count() >= 2 {
                    return Ok(shortcut);
                }
                let better = Self {
                    mods: Mods {
                        control: true,
                        alt: !mac,
                        command: mac,
                        ..Mods::default()
                    },
                    key,
                }
                .text(platform);
                if mods.count() == 0 {
                    return Err(format!(
                        "{pressed} alone would stop you typing it. Add more keys, such as {better}."
                    ));
                }
                if !mods.control && !mods.command {
                    let name = if mac { "Control or Command" } else { "Ctrl" };
                    let better = Self {
                        mods: Mods {
                            control: true,
                            alt: true,
                            ..Mods::default()
                        },
                        key,
                    }
                    .text(platform);
                    return Err(format!("Add {name}, such as {better}."));
                }
                let main = if mac { mods.command } else { mods.control };
                Err(match main.then(|| usual_command(key, mac)).flatten() {
                    Some(command) => format!(
                        "{pressed} would stop {command} working in other apps. \
                         Add another key, such as {better}."
                    ),
                    None => format!(
                        "{pressed} is likely to clash with other apps. \
                         Add another key, such as {better}."
                    ),
                })
            }
        }
    }

    pub(super) fn text(self, platform: Platform) -> String {
        format!("{}{}", self.mods.text(platform), self.key.name())
    }

    /// A stable form that does not depend on the platform, such as `control+command+k`.
    pub(super) fn save(self) -> String {
        let Mods {
            control,
            alt,
            shift,
            command,
        } = self.mods;
        let mut saved = String::new();
        for (held, name) in [
            (control, "control"),
            (alt, "alt"),
            (shift, "shift"),
            (command, "command"),
        ] {
            if held {
                let _ = write!(saved, "{name}+");
            }
        }
        saved + &self.key.saved()
    }

    /// Reads [`Self::save`]'s form. Damaged or disallowed values give nothing.
    pub(super) fn load(saved: &str, platform: Platform) -> Option<Self> {
        let mut parts = saved.trim().split('+');
        let key = Key::named(parts.next_back()?)?;
        let mut mods = Mods::default();
        for part in parts {
            let held = match part {
                "control" => &mut mods.control,
                "alt" => &mut mods.alt,
                "shift" => &mut mods.shift,
                "command" => &mut mods.command,
                _ => return None,
            };
            if std::mem::replace(held, true) {
                return None;
            }
        }
        Self::check(mods, Some(key), platform).ok()
    }

    /// The XDG shortcuts spelling that the GlobalShortcuts portal reads.
    #[cfg(any(test, target_os = "linux", target_os = "freebsd"))]
    pub(super) fn portal_trigger(self) -> String {
        let mut trigger = String::new();
        for (held, name) in [
            (self.mods.control, "CTRL+"),
            (self.mods.alt, "ALT+"),
            (self.mods.shift, "SHIFT+"),
        ] {
            if held {
                trigger += name;
            }
        }
        match self.key {
            Key::Space => trigger + "space",
            Key::Function(_) => trigger + &self.key.name(),
            Key::Letter(_) | Key::Digit(_) => trigger + &self.key.saved(),
        }
    }

    /// Windows reads Ctrl+Alt as AltGr, which types characters on some keyboards.
    pub(super) fn warning(self, platform: Platform) -> Option<&'static str> {
        (platform == Platform::Windows
            && self.mods.control
            && self.mods.alt
            && matches!(self.key, Key::Letter(_) | Key::Digit(_)))
        .then_some("Some keyboards type a special character with these keys.")
    }
}

/// What the main modifier and this key do in most apps.
fn usual_command(key: Key, mac: bool) -> Option<&'static str> {
    let Key::Letter(letter) = key else {
        return None;
    };
    Some(match letter {
        b'A' => "Select All",
        b'C' => "Copy",
        b'F' => "Find",
        b'N' => "New",
        b'P' => "Print",
        b'Q' if mac => "Quit",
        b'S' => "Save",
        b'V' => "Paste",
        b'W' => "Close",
        b'X' => "Cut",
        b'Z' => "Undo",
        _ => return None,
    })
}

/// Reads a key press as GPUI reports it. Holding Shift turns a digit into the symbol above
/// it, so the US symbols are read back as digits.
pub(super) fn from_keystroke(keystroke: &gpui_kit::Keystroke) -> (Mods, Option<Key>) {
    let held = keystroke.modifiers;
    let mut mods = Mods {
        control: held.control,
        alt: held.alt,
        shift: held.shift,
        command: held.platform,
    };
    let mut key = Key::named(&keystroke.key);
    if key.is_none() {
        const SHIFTED: &str = ")!@#$%^&*(";
        let mut chars = keystroke.key.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && let Some(digit) = SHIFTED.chars().position(|symbol| symbol == c)
        {
            mods.shift = true;
            key = Some(Key::Digit(b'0' + digit as u8));
        }
    }
    (mods, key)
}

/// One of the settings' segments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::board) enum Choice {
    /// One of the two fixed shortcuts.
    Preset(u8),
    Custom(Shortcut),
    Off,
}

impl Choice {
    /// The number that has always been saved. Custom came after Off.
    pub(super) fn number(self) -> u8 {
        match self {
            Self::Preset(n) => n,
            Self::Off => 2,
            Self::Custom(_) => 3,
        }
    }

    pub(super) fn preset(n: u8, platform: Platform) -> Shortcut {
        let second = n == 1;
        let mods = match platform {
            Platform::Mac => Mods {
                control: second,
                alt: true,
                ..Mods::default()
            },
            _ => Mods {
                control: true,
                alt: !second,
                shift: second,
                command: false,
            },
        };
        Shortcut {
            mods,
            key: Key::Space,
        }
    }

    /// Repeating a fixed shortcut chooses that one.
    pub(super) fn of(shortcut: Shortcut, platform: Platform) -> Self {
        (0..2)
            .find(|&n| Self::preset(n, platform) == shortcut)
            .map_or(Self::Custom(shortcut), Self::Preset)
    }

    /// Reads the saved number, with the saved custom shortcut. Anything unreadable falls
    /// back to the first fixed shortcut.
    pub(super) fn load(number: Option<u8>, custom: Option<Shortcut>) -> Self {
        match (number, custom) {
            (Some(1), _) => Self::Preset(1),
            (Some(2), _) => Self::Off,
            (Some(3), Some(custom)) => Self::Custom(custom),
            _ => Self::Preset(0),
        }
    }

    pub(super) fn shortcut(self, platform: Platform) -> Option<Shortcut> {
        match self {
            Self::Preset(n) => Some(Self::preset(n, platform)),
            Self::Custom(shortcut) => Some(shortcut),
            Self::Off => None,
        }
    }

    pub(in crate::board) fn label(self, platform: Platform) -> String {
        self.shortcut(platform)
            .map_or_else(|| "Off".into(), |s| s.text(platform))
    }
}

#[cfg(test)]
mod tests;

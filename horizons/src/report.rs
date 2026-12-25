//! The problem report that a user can copy or save. Bearing never sends it.
//!
//! The report is an allowlist: every field is a number, a fixed value or a trimmed source
//! path. Do not add a field that can hold free text, such as a title or an error message.
mod log;
mod source;
mod system;

pub(crate) use log::Log;
pub(crate) use source::SourcePath;
pub(crate) use system::{Install, System};

use bearing_core::ErrorKind;
use std::fmt;

/// Where to file a report. The page is public, so the URL carries nothing from the report.
pub(crate) const NEW_ISSUE_URL: &str = "https://github.com/woodwm/mini-todo/issues/new";

/// What Bearing was doing when something failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Operation {
    Save,
    SaveNote,
    Preference,
    LoadData,
    Backup,
    Export,
    Restore,
    Reload,
    Reminders,
    Calendar,
    CalendarSignIn,
    CommandLine,
    Sync,
    UpdateCheck,
    UpdateDownload,
}

impl Operation {
    const ALL: [Self; 15] = [
        Self::Save,
        Self::SaveNote,
        Self::Preference,
        Self::LoadData,
        Self::Backup,
        Self::Export,
        Self::Restore,
        Self::Reload,
        Self::Reminders,
        Self::Calendar,
        Self::CalendarSignIn,
        Self::CommandLine,
        Self::Sync,
        Self::UpdateCheck,
        Self::UpdateDownload,
    ];

    fn code(self) -> &'static str {
        match self {
            Self::Save => "save_failed",
            Self::SaveNote => "note_save_failed",
            Self::Preference => "setting_save_failed",
            Self::LoadData => "load_failed",
            Self::Backup => "backup_failed",
            Self::Export => "export_failed",
            Self::Restore => "restore_failed",
            Self::Reload => "reload_failed",
            Self::Reminders => "reminders_failed",
            Self::Calendar => "calendar_failed",
            Self::CalendarSignIn => "calendar_sign_in_failed",
            Self::CommandLine => "command_line_connection_failed",
            Self::Sync => "sync_failed",
            Self::UpdateCheck => "update_check_failed",
            Self::UpdateDownload => "update_download_failed",
        }
    }
}

// One entry for each code. `Recovery` shares its code with `Busy`.
const KINDS: [ErrorKind; 7] = [
    ErrorKind::Validation,
    ErrorKind::Storage,
    ErrorKind::Conflict,
    ErrorKind::Busy,
    ErrorKind::Editing,
    ErrorKind::Denied,
    ErrorKind::OutcomeUnknown,
];

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    Failure(Operation, Option<ErrorKind>),
    /// The panic message is never kept, because it can quote content.
    Panic(Option<(SourcePath, u32, u32)>),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Event {
    /// Seconds since 1970, UTC.
    pub at: i64,
    pub problem: Problem,
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match chrono::DateTime::from_timestamp(self.at, 0) {
            Some(at) => write!(f, "{}", at.format("%Y-%m-%d %H:%M:%S UTC"))?,
            None => f.write_str("unknown time")?,
        }
        match &self.problem {
            Problem::Failure(operation, kind) => {
                write!(f, "  {}", operation.code())?;
                if let Some(kind) = kind {
                    write!(f, " ({})", kind.code())?;
                }
                Ok(())
            }
            Problem::Panic(Some((path, line, column))) => {
                write!(f, "  panic at {}:{line}:{column}", path.as_str())
            }
            Problem::Panic(None) => f.write_str("  panic at an unknown location"),
        }
    }
}

/// Coarse counts. An exact number says more about someone than a fault needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Count {
    None,
    UnderTen,
    UnderHundred,
    UnderThousand,
    More,
}

impl From<usize> for Count {
    fn from(n: usize) -> Self {
        match n {
            0 => Self::None,
            1..10 => Self::UnderTen,
            10..100 => Self::UnderHundred,
            100..1000 => Self::UnderThousand,
            _ => Self::More,
        }
    }
}

impl Count {
    fn label(self) -> &'static str {
        match self {
            Self::None => "0",
            Self::UnderTen => "1 to 9",
            Self::UnderHundred => "10 to 99",
            Self::UnderThousand => "100 to 999",
            Self::More => "1000 or more",
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum DataState {
    Normal,
    ReloadAfterRestore,
    ReloadAfterExternalChange,
}

#[derive(Clone, Copy)]
pub(crate) enum StartupView {
    Horizons,
    Day,
    Backlog,
}

#[derive(Clone, Copy)]
pub(crate) enum Reminding {
    Off,
    Cards,
    System,
}

pub(crate) struct Report {
    pub demo: bool,
    pub state: DataState,
    pub dark: bool,
    pub startup: StartupView,
    pub daily_backups: bool,
    pub automatic_updates: bool,
    pub reminders: Reminding,
    pub calendar_events: bool,
    /// `None` while the profile needs reloading.
    pub counts: Option<(Count, Count)>,
    pub recording: bool,
    pub events: Vec<Event>,
}

fn on(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Bearing problem report")?;
        writeln!(f)?;
        writeln!(f, "Bearing: {}", env!("CARGO_PKG_VERSION"))?;
        let build = if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        };
        writeln!(f, "Build: {build}")?;
        writeln!(f, "Install: {}", Install::current().label())?;
        writeln!(f, "System: {}", System::current())?;
        writeln!(f, "Architecture: {}", std::env::consts::ARCH)?;
        writeln!(
            f,
            "Database schema: {}",
            bearing_core::store::SCHEMA_VERSION
        )?;
        let profile = if self.demo { "demo" } else { "personal" };
        writeln!(f, "Profile type: {profile}")?;
        let state = match self.state {
            DataState::Normal => "normal",
            DataState::ReloadAfterRestore => "reload needed after a restore",
            DataState::ReloadAfterExternalChange => "reload needed after an external change",
        };
        writeln!(f, "Data state: {state}")?;
        writeln!(
            f,
            "Appearance: {}",
            if self.dark { "dark" } else { "light" }
        )?;

        writeln!(f, "\nSettings")?;
        let startup = match self.startup {
            StartupView::Horizons => "Horizons",
            StartupView::Day => "Day",
            StartupView::Backlog => "Backlog",
        };
        writeln!(f, "Startup view: {startup}")?;
        writeln!(f, "Daily backups: {}", on(self.daily_backups))?;
        writeln!(f, "Automatic update checks: {}", on(self.automatic_updates))?;
        let reminders = match self.reminders {
            Reminding::Off => "off",
            Reminding::Cards => "Bearing cards",
            Reminding::System => "system notifications",
        };
        writeln!(f, "Reminders: {reminders}")?;
        writeln!(f, "Calendar events: {}", on(self.calendar_events))?;

        if let Some((tasks, boards)) = self.counts {
            writeln!(f, "\nApproximate counts")?;
            writeln!(f, "Tasks: {}", tasks.label())?;
            writeln!(f, "Boards: {}", boards.label())?;
        }

        writeln!(f, "\nRecent errors")?;
        if !self.recording {
            return writeln!(f, "Recording is off.");
        }
        if self.events.is_empty() {
            return writeln!(f, "Recording is on. Nothing recorded.");
        }
        for event in &self.events {
            writeln!(f, "{event}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_coarse() {
        for (n, label) in [
            (0, "0"),
            (1, "1 to 9"),
            (9, "1 to 9"),
            (10, "10 to 99"),
            (999, "100 to 999"),
            (1000, "1000 or more"),
        ] {
            assert_eq!(Count::from(n).label(), label);
        }
    }

    #[test]
    fn events_read_as_fixed_codes() {
        let event = |problem| Event { at: 0, problem }.to_string();
        assert_eq!(
            event(Problem::Failure(Operation::Save, Some(ErrorKind::Storage))),
            "1970-01-01 00:00:00 UTC  save_failed (storage_error)"
        );
        assert_eq!(
            event(Problem::Panic(None)),
            "1970-01-01 00:00:00 UTC  panic at an unknown location"
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Page {
    Trash,
    Settings,
    Agenda,
    Completed,
    Inbox,
    Horizons,
    CalendarGrid,
    Week,
    Month,
    Year,
    Day,
    Project(i64),
}

impl Page {
    pub(super) const PRIMARY: [Self; 3] = [Self::Inbox, Self::Horizons, Self::CalendarGrid];
    pub(super) const CALENDAR: [Self; 5] =
        [Self::Day, Self::Week, Self::Month, Self::Year, Self::Agenda];
    pub(super) const UTILITIES: [Self; 2] = [Self::Completed, Self::Settings];

    pub(super) fn parent(self) -> Self {
        match self {
            Self::Trash => Self::Settings,
            page if Self::CALENDAR.contains(&page) => Self::CalendarGrid,
            page => page,
        }
    }
    pub(super) fn is_planner(self) -> bool {
        matches!(self, Self::Week | Self::Month | Self::Year)
    }
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Inbox => "Backlog",
            Self::Agenda => "Agenda",
            Self::Completed => "Completed",
            Self::Trash => "Trash",
            Self::Settings => "Settings",
            Self::Horizons => "Horizons",
            Self::CalendarGrid => "Calendar",
            Self::Week => "Week",
            Self::Month => "Month",
            Self::Year => "Year",
            Self::Day => "Day",
            Self::Project(_) => "Project board",
        }
    }
}

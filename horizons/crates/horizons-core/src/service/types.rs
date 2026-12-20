use super::{Result, ServiceError};
use crate::domain::Horizon;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Trusted configuration. Never deserialize this from a tool request.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize)]
pub struct AccessPolicy {
    pub allow_task_notes: bool,
    pub allow_archived_projects: bool,
}

/// The caller supplies the local date. The timezone labels local times, with no conversion.
#[derive(Clone, Debug, Serialize)]
pub struct QueryContext {
    pub reference_date: NaiveDate,
    pub timezone: String,
}

macro_rules! identifier {
    ($name:ident, $min:expr) => {
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(pub i64);

        impl TryFrom<String> for $name {
            type Error = ServiceError;
            fn try_from(s: String) -> Result<Self> {
                let n = s.parse::<i64>().map_err(|_| ServiceError::InvalidId)?;
                if n < $min || n.to_string() != s {
                    return Err(ServiceError::InvalidId);
                }
                Ok(Self(n))
            }
        }

        impl From<$name> for String {
            fn from(id: $name) -> Self {
                id.0.to_string()
            }
        }
    };
}

identifier!(TaskId, 1);
identifier!(ProjectId, 1);
identifier!(ColumnId, 0);

/// An omitted column selects the first column in board order. Zero is an explicit ID.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Assignment {
    pub project: ProjectId,
    pub column: Option<ColumnId>,
}

impl Assignment {
    /// Convert to the existing domain command representation at the point of use.
    pub fn target(self) -> (i64, Option<i64>) {
        (self.project.0, self.column.map(|id| id.0))
    }
}

#[derive(Debug, Default, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Progress {
    pub completed: usize,
    pub total: usize,
}

impl Progress {
    pub(super) fn record(&mut self, done: bool) {
        self.total += 1;
        self.completed += usize::from(done);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiHorizon {
    Day,
    Week,
    Month,
    Year,
    Lifetime,
    Inbox,
}

impl From<Horizon> for ApiHorizon {
    fn from(value: Horizon) -> Self {
        match value {
            Horizon::Today => Self::Day,
            Horizon::Week => Self::Week,
            Horizon::Month => Self::Month,
            Horizon::Year => Self::Year,
            Horizon::Lifetime => Self::Lifetime,
            Horizon::Inbox => Self::Inbox,
        }
    }
}

/// Both endpoints are inclusive.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DateRange {
    pub start: NaiveDate,
    pub end: NaiveDate,
}

impl DateRange {
    pub fn validate(self) -> Result<()> {
        if self.start > self.end
            || self.start < NaiveDate::from_ymd_opt(1, 1, 1).unwrap()
            || self.end > NaiveDate::from_ymd_opt(9999, 12, 31).unwrap()
        {
            return Err(ServiceError::InvalidDateRange);
        }
        Ok(())
    }
    pub fn contains(self, date: NaiveDate) -> bool {
        (self.start..=self.end).contains(&date)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PageRequest {
    pub offset: usize,
    pub limit: usize,
}

impl Default for PageRequest {
    fn default() -> Self {
        Self {
            offset: 0,
            limit: 25,
        }
    }
}

impl PageRequest {
    pub fn validate(self) -> Result<()> {
        if !(1..=100).contains(&self.limit) {
            return Err(ServiceError::InvalidPagination);
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    pub has_more: bool,
}

impl<T> Page<T> {
    pub fn new(items: Vec<T>, page: PageRequest) -> Result<Self> {
        page.validate()?;
        let PageRequest { offset, limit } = page;
        let total = items.len();
        Ok(Self {
            items: items.into_iter().skip(offset).take(limit).collect(),
            total,
            offset,
            limit,
            has_more: total.saturating_sub(offset) > limit,
        })
    }
}

impl<T> Page<T> {
    pub fn map<U>(self, f: impl FnMut(T) -> U) -> Page<U> {
        Page {
            items: self.items.into_iter().map(f).collect(),
            total: self.total,
            offset: self.offset,
            limit: self.limit,
            has_more: self.has_more,
        }
    }
}

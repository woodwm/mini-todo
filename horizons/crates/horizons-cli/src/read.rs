//! Read commands use the same filters, visibility rules and date semantics as the core.
use crate::output::{self, data};
use chrono::NaiveDate;
use clap::{Args, ValueEnum};
use horizons_core::service::{
    AgendaRequest, ApiHorizon, ContextBudget, ContextRequest, ContextScope, DateRange,
    GetTaskRequest, HorizonsService, PageRequest, ProjectFilter, ProjectId, SearchRequest,
    TaskFilter, TaskId, Versioned,
};
use serde::Serialize;

pub(crate) fn task_id(raw: &str) -> Result<TaskId, &'static str> {
    TaskId::try_from(raw.to_owned())
        .map_err(|_| "expected a positive decimal task ID without leading zeros")
}

fn project_id(raw: &str) -> Result<ProjectId, &'static str> {
    ProjectId::try_from(raw.to_owned())
        .map_err(|_| "expected a positive decimal project ID without leading zeros")
}

pub(crate) fn date(raw: &str) -> Result<NaiveDate, &'static str> {
    raw.parse::<NaiveDate>()
        .ok()
        .filter(|d| d.to_string() == raw && raw.len() == 10 && !raw.starts_with("0000"))
        .ok_or("expected a calendar date in YYYY-MM-DD format")
}

#[derive(Args)]
struct Page {
    /// Maximum results per page (1–100)
    #[arg(long, default_value_t = PageRequest::default().limit)]
    limit: usize,
    /// Number of matching results to skip
    #[arg(long, default_value_t = 0)]
    offset: usize,
}

impl From<Page> for PageRequest {
    fn from(page: Page) -> Self {
        Self {
            limit: page.limit,
            offset: page.offset,
        }
    }
}

pub fn today(service: &HorizonsService) -> output::Result {
    data(service.today()?)
}

/// Show scheduled tasks and deadlines in an inclusive date range.
#[derive(Args)]
#[command(after_help = "horizons-cli agenda --from 2028-02-28 --to 2028-03-05")]
pub struct Agenda {
    /// First day, YYYY-MM-DD
    #[arg(long, value_parser = date)]
    from: NaiveDate,
    /// Last day, YYYY-MM-DD
    #[arg(long, value_parser = date)]
    to: NaiveDate,
    /// Include completed tasks in the range
    #[arg(long)]
    include_completed: bool,
    /// Also show overdue tasks outside the range
    #[arg(long)]
    include_overdue: bool,
}

impl Agenda {
    pub fn run(self, service: &HorizonsService) -> output::Result {
        data(service.agenda(AgendaRequest {
            range: DateRange {
                start: self.from,
                end: self.to,
            },
            include_completed: self.include_completed,
            include_overdue: self.include_overdue,
        })?)
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Scope {
    Today,
    Week,
    Month,
    Year,
}

/// Summarize open work within a task count and title length budget.
#[derive(Args)]
#[command(
    after_help = "horizons-cli context --scope week --max-tasks 12\nhorizons-cli context --project 42"
)]
pub struct Context {
    /// Planning period (defaults to today)
    #[arg(long, value_enum, conflicts_with = "project")]
    scope: Option<Scope>,
    /// Summarize one project across all dates
    #[arg(long, value_parser = project_id, value_name = "ID")]
    project: Option<ProjectId>,
    /// Maximum number of tasks (1–200)
    #[arg(long, default_value_t=ContextBudget::default().max_tasks)]
    max_tasks: usize,
    /// Combined character budget for task titles (1–20000)
    #[arg(long, default_value_t=ContextBudget::default().max_text_chars)]
    max_text_chars: usize,
}

impl Context {
    pub fn run(self, service: &HorizonsService) -> output::Result {
        let scope = match (self.project, self.scope) {
            (Some(id), _) => ContextScope::Project(id),
            (_, Some(Scope::Week)) => ContextScope::Week,
            (_, Some(Scope::Month)) => ContextScope::Month,
            (_, Some(Scope::Year)) => ContextScope::Year,
            _ => ContextScope::Today,
        };
        data(service.context(ContextRequest {
            scope,
            budget: ContextBudget {
                max_tasks: self.max_tasks,
                max_text_chars: self.max_text_chars,
            },
        })?)
    }
}

/// Search titles and tags. Use board:NAME to filter by board.
#[derive(Args)]
#[command(after_help = "horizons-cli search 'report #work is:open board:design when:upcoming'")]
pub struct Search {
    /// Quote queries containing spaces. Open results appear first.
    query: String,
    #[command(flatten)]
    page: Page,
}

impl Search {
    pub fn run(self, service: &HorizonsService) -> output::Result {
        data(service.search_tasks(SearchRequest {
            query: self.query,
            include_notes: false,
            page: self.page.into(),
        })?)
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum Horizon {
    Day,
    Week,
    Month,
    Year,
    Lifetime,
    Inbox,
}

impl From<Horizon> for ApiHorizon {
    fn from(h: Horizon) -> Self {
        match h {
            Horizon::Day => Self::Day,
            Horizon::Week => Self::Week,
            Horizon::Month => Self::Month,
            Horizon::Year => Self::Year,
            Horizon::Lifetime => Self::Lifetime,
            Horizon::Inbox => Self::Inbox,
        }
    }
}

/// List tasks in board order. All supplied filters must match.
#[derive(Args)]
#[command(after_help = "horizons-cli task list --open --priority --tag Work --limit 10")]
pub struct TaskList {
    /// Show only unfinished tasks
    #[arg(long, conflicts_with = "completed")]
    open: bool,
    /// Show only completed tasks
    #[arg(long)]
    completed: bool,
    /// Only starred tasks
    #[arg(long)]
    priority: bool,
    /// Only tasks with an overdue deadline or elapsed day schedule
    #[arg(long)]
    overdue: bool,
    /// Restrict results to a project
    #[arg(long, value_parser = project_id, value_name = "ID")]
    project: Option<ProjectId>,
    /// Only direct children of this task
    #[arg(long, value_parser = task_id, value_name = "ID")]
    parent: Option<TaskId>,
    /// Filter by planning horizon
    #[arg(long, value_enum)]
    horizon: Option<Horizon>,
    /// Require a whole tag. Repeat for multiple tags.
    #[arg(long)]
    tag: Vec<String>,
    #[command(flatten)]
    page: Page,
}

impl TaskList {
    pub fn run(self, service: &HorizonsService) -> output::Result {
        data(service.list_tasks(TaskFilter {
            completed: (self.open || self.completed).then_some(self.completed),
            priority: self.priority.then_some(true),
            overdue: self.overdue.then_some(true),
            project_id: self.project,
            parent_id: self.parent,
            horizon: self.horizon.map(Into::into),
            tags: self.tag,
            page: self.page.into(),
            ..Default::default()
        })?)
    }
}

// Flatten the version metadata beside the detail fields without running a
// second query or changing the shared service's JSON contract.
#[derive(Serialize)]
struct Detail<T> {
    generation: String,
    revision: String,
    #[serde(flatten)]
    detail: T,
}

fn detail<T: Serialize>(version: Versioned<T>) -> output::Result {
    data(Detail {
        generation: version.generation,
        revision: version.revision,
        detail: version.data,
    })
}

/// Read one task with its schedule, relationships and revision.
#[derive(Args)]
pub struct TaskGet {
    /// Task ID from task list or search
    #[arg(value_parser=task_id)]
    id: TaskId,
}

impl TaskGet {
    pub fn run(self, service: &HorizonsService) -> output::Result {
        detail(service.versioned_task(GetTaskRequest {
            id: self.id,
            include_notes: false,
        })?)
    }
}

/// List active projects and their progress.
#[derive(Args)]
pub struct ProjectList {
    #[command(flatten)]
    page: Page,
}

impl ProjectList {
    pub fn run(self, service: &HorizonsService) -> output::Result {
        data(service.list_projects(ProjectFilter {
            page: self.page.into(),
            ..Default::default()
        })?)
    }
}

/// Read project columns, progress and revision.
#[derive(Args)]
pub struct ProjectGet {
    /// Project ID from project list
    #[arg(value_parser=project_id)]
    id: ProjectId,
}

impl ProjectGet {
    pub fn run(self, service: &HorizonsService) -> output::Result {
        detail(service.versioned_project(self.id)?)
    }
}

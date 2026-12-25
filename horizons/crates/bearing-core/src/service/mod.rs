//! Read-only planning API. Each service call observes a fresh snapshot.
//! Reuse a snapshot for multiple queries that must observe the same state.
//!
//! ```
//! use bearing_core::{Workspace, service::*};
//!
//! # fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
//! let dir = tempfile::tempdir()?;
//! let reference_date = "2026-12-20".parse()?;
//! let workspace = Workspace::open(dir.path(), true, reference_date)?;
//! let query = QueryContext { reference_date, timezone: "Australia/Brisbane".into() };
//! let service = workspace.queries(query, AccessPolicy::default());
//! let snapshot = service.snapshot()?;
//! let plan = snapshot.context(ContextRequest {
//!     scope: ContextScope::Week,
//!     ..Default::default()
//! });
//! let json = serde_json::to_string(&Response::from(plan))?;
//! assert!(json.contains("api_version"));
//! # Ok(())
//! # }
//! ```
pub mod agenda;
mod context;
mod error;
mod planner;
mod projects;
pub mod search;
mod tasks;
mod types;
mod versioned;
pub use versioned::*;

pub use agenda::*;
pub use context::*;
pub use error::*;
pub use planner::*;
pub use projects::*;
pub use tasks::*;
pub use types::*;

use crate::{domain, store};
use mini_todo_core::Database;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

pub struct HorizonsService {
    database: Arc<Database>,
    query: QueryContext,
    policy: AccessPolicy,
}

/// An owned view. No connection or transaction is held during filtering or serialization.
pub struct PlanningSnapshot {
    items: Vec<domain::Item>,
    projects: Vec<domain::Project>,
    query: QueryContext,
    policy: AccessPolicy,
}

impl HorizonsService {
    /// Inject the initialized profile from the host, never an agent-supplied path.
    pub fn new(database: Arc<Database>, query: QueryContext, policy: AccessPolicy) -> Self {
        Self {
            database,
            query,
            policy,
        }
    }

    pub fn snapshot(&self) -> Result<PlanningSnapshot> {
        self.read(self.policy.allow_task_notes)
    }

    fn read(&self, notes: bool) -> Result<PlanningSnapshot> {
        if notes && !self.policy.allow_task_notes {
            return Err(ServiceError::PermissionDenied);
        }
        self.validate_date()?;
        let (items, projects) =
            store::read_snapshot(&self.database, notes).map_err(|_| ServiceError::StorageError)?;
        Ok(self.project_snapshot(items, projects))
    }

    fn validate_date(&self) -> Result<()> {
        let day = self.query.reference_date;
        DateRange {
            start: day,
            end: day,
        }
        .validate()
    }

    fn project_snapshot(
        &self,
        mut items: Vec<domain::Item>,
        mut projects: Vec<domain::Project>,
    ) -> PlanningSnapshot {
        // Deleting a board clears its name but preserves its tasks and old links for undo.
        // Distinguish those orphan links from boards hidden by policy.
        let allowed = |p: &domain::Project| {
            p.template.is_none() && (!p.archived || self.policy.allow_archived_projects)
        };
        let visibility: HashMap<_, _> = projects.iter().map(|p| (p.id, allowed(p))).collect();
        projects.retain(allowed);
        items.retain_mut(
            |task| match task.project.and_then(|id| visibility.get(&id)) {
                Some(visible) => *visible,
                None => {
                    task.project = None;
                    task.column = None;
                    true
                }
            },
        );

        // Relationships can cross boards. Never expose hidden IDs or count hidden children.
        let ids: HashSet<_> = items.iter().map(|t| t.id).collect();
        let mut progress = HashMap::<TaskId, Progress>::new();
        for task in &mut items {
            task.parent = task.parent.filter(|id| ids.contains(id));
            if let Some(id) = task.parent {
                progress.entry(TaskId(id)).or_default().record(task.done);
            }
        }
        for task in &mut items {
            let count = progress.remove(&TaskId(task.id)).unwrap_or_default();
            task.progress = (count.completed, count.total);
        }
        PlanningSnapshot {
            items,
            projects,
            query: self.query.clone(),
            policy: self.policy,
        }
    }

    pub fn list_tasks(&self, filter: TaskFilter) -> Result<Page<TaskSummary>> {
        self.read(false)?.list_tasks(filter)
    }
    pub fn get_task(&self, request: GetTaskRequest) -> Result<TaskDetail> {
        self.versioned_task(request).map(|version| version.data)
    }
    pub fn search_tasks(&self, request: SearchRequest) -> Result<Page<TaskSummary>> {
        self.read(request.include_notes)?.search_tasks(request)
    }
    pub fn list_projects(&self, filter: ProjectFilter) -> Result<Page<ProjectSummary>> {
        self.read(false)?.list_projects(filter)
    }
    pub fn get_project(&self, id: ProjectId) -> Result<ProjectDetail> {
        self.read(false)?.get_project(id)
    }
    pub fn today(&self) -> Result<TodayOverview> {
        self.read(false)?.today()
    }
    pub fn agenda(&self, request: AgendaRequest) -> Result<Agenda> {
        self.read(false)?.agenda(request)
    }
    pub fn context(&self, request: ContextRequest) -> Result<PlanningContext> {
        self.read(false)?.context(request)
    }
}

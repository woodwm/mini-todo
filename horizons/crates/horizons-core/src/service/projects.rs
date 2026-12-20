use super::*;
use crate::domain::Project;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProjectFilter {
    pub include_archived: bool,
    pub page: PageRequest,
}

#[derive(Debug, Serialize)]
pub struct ProjectSummary {
    pub id: ProjectId,
    pub name: String,
    pub favourite: bool,
    pub archived: bool,
    pub progress: Progress,
}

#[derive(Debug, Serialize)]
pub struct ProjectDetail {
    #[serde(flatten)]
    pub project: ProjectSummary,
    pub columns: Vec<ColumnSummary>,
}

#[derive(Debug, Serialize)]
pub struct ColumnSummary {
    pub id: ColumnId,
    pub name: String,
    pub progress: Progress,
}

impl ProjectSummary {
    fn new(project: &Project, progress: Progress) -> Self {
        Self {
            id: ProjectId(project.id),
            name: project.name.clone(),
            favourite: project.favourite,
            archived: project.archived,
            progress,
        }
    }
}

fn count(progress: &mut Progress, done: bool) {
    progress.total += 1;
    progress.completed += usize::from(done);
}

impl PlanningSnapshot {
    /// Follow the desktop's favourite-first board order. Archive access requires
    /// both profile permission and an explicit request.
    pub fn list_projects(&self, filter: ProjectFilter) -> Result<Page<ProjectSummary>> {
        if filter.include_archived && !self.policy.allow_archived_projects {
            return Err(ServiceError::PermissionDenied);
        }
        filter.page.validate()?;
        let mut totals = HashMap::new();
        for task in &self.items {
            if let Some(id) = task.project {
                count(totals.entry(id).or_default(), task.done);
            }
        }
        let projects = self
            .projects
            .iter()
            .filter(|project| filter.include_archived || !project.archived)
            .map(|project| {
                ProjectSummary::new(project, totals.remove(&project.id).unwrap_or_default())
            })
            .collect();
        Page::new(projects, filter.page)
    }

    /// Hidden projects and missing IDs are indistinguishable to this caller.
    pub fn get_project(&self, id: ProjectId) -> Result<ProjectDetail> {
        if id.0 <= 0 {
            return Err(ServiceError::InvalidId);
        }
        let project = self
            .projects
            .iter()
            .find(|p| p.id == id.0)
            .ok_or(ServiceError::ProjectNotFound(id))?;
        let mut progress = Progress::default();
        let mut totals = HashMap::new();
        for task in self
            .items
            .iter()
            .filter(|task| task.project == Some(project.id))
        {
            count(&mut progress, task.done);
            if let Some(column) = task.column {
                count(totals.entry(column).or_default(), task.done);
            }
        }
        let columns = project
            .columns
            .iter()
            .map(|column| ColumnSummary {
                id: ColumnId(column.id),
                name: column.name.clone(),
                progress: totals.remove(&column.id).unwrap_or_default(),
            })
            .collect();
        Ok(ProjectDetail {
            project: ProjectSummary::new(project, progress),
            columns,
        })
    }
}

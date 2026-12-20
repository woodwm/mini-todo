//! The same local CLI authority and responses apply on both paths.
use crate::output::{self, Result, data, failure};
use chrono::Local;
use horizons_core::{
    mutation::{
        Actor, ActorKind, ExecutionContext, LocalClock, MutationPolicy, MutationRequest,
        MutationService, Status,
    },
    service::*,
    store,
};
use mini_todo_core::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Serialize, Deserialize)]
pub enum Mode {
    Preview,
    Apply(Option<String>),
}

#[derive(Serialize, Deserialize)]
pub enum Request {
    Status(bool),
    Today,
    Agenda(AgendaRequest),
    Context(ContextRequest),
    Search(SearchRequest),
    TaskList(TaskFilter),
    TaskGet(GetTaskRequest),
    ProjectList(ProjectFilter),
    ProjectGet(ProjectId),
    Mutation(Mode, MutationRequest),
}

pub fn request_id() -> String {
    format!(
        "{}-{}",
        Local::now().timestamp(),
        uuid::Uuid::new_v4().simple()
    )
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

fn profile(demo: bool) -> &'static str {
    if demo { "demo" } else { "personal" }
}

pub fn uninitialized(demo: bool) -> Value {
    let now = Local::now();
    json!({"profile":profile(demo),"initialized":false,"date":now.date_naive(),"timezone":"Local","utc_offset":now.offset().to_string()})
}

impl Request {
    pub fn execute(self, db: Arc<Database>, demo: bool) -> Result {
        self.run(db, demo, &mut false)
    }

    pub(crate) fn run(self, db: Arc<Database>, demo: bool, changed: &mut bool) -> Result {
        let policy = MutationPolicy {
            allow_undo: false,
            ..MutationPolicy::full()
        };
        let query = QueryContext {
            reference_date: Local::now().date_naive(),
            timezone: "Local".into(),
        };
        let reads = HorizonsService::new(db.clone(), query, policy.read);
        match self {
            Self::Status(new_id) => {
                let mut status = uninitialized(demo);
                status["initialized"] = true.into();
                status["generation"] = reads.generation()?.into();
                if new_id {
                    status["request_id"] = request_id().into();
                }
                Ok(status)
            }
            Self::Today => data(reads.today()?),
            Self::Agenda(r) => data(reads.agenda(r)?),
            Self::Context(r) => data(reads.context(r)?),
            Self::TaskList(r) => data(reads.list_tasks(r)?),
            Self::TaskGet(r) => detail(reads.versioned_task(r)?),
            Self::ProjectList(r) => data(reads.list_projects(r)?),
            Self::ProjectGet(id) => detail(reads.versioned_project(id)?),
            Self::Search(r) => data(reads.search_tasks(r)?),
            Self::Mutation(mode, request) => {
                let context = ExecutionContext {
                    workspace_id: profile(demo).into(),
                    actor: Actor {
                        id: "local-cli".into(),
                        kind: ActorKind::Cli,
                    },
                    policy,
                    timezone: "Local".into(),
                };
                let service = MutationService::new(db.clone(), context, Arc::new(LocalClock));
                let id = request.request_id.clone();
                let generation = request.generation.clone();
                let mut result = match mode {
                    Mode::Preview => data(service.preview(request)?)?,
                    Mode::Apply(token) => {
                        let saved = if let Some(replay) =
                            service.check_retry(&request, token.as_deref())?
                        {
                            replay
                        } else {
                            store::recovery::daily(&db).map_err(|_| {
                                failure(
                                    "backup_failed",
                                    "Daily backup failed. No task changes were made.",
                                    1,
                                )
                            })?;
                            match token {
                                Some(token) => service.apply_with_preview(request, &token)?,
                                None => service.apply(request)?,
                            }
                        };
                        *changed = !saved.replayed && saved.status == Status::Applied;
                        data(saved)?
                    }
                };
                if let Some(fields) = result.as_object_mut() {
                    fields.remove("api_version");
                    fields.insert("request_id".into(), id.into());
                    fields.insert("generation".into(), generation.into());
                }
                Ok(result)
            }
        }
    }
}

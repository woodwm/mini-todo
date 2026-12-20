//! Mutation clients for tests that need the same date, actor and generation.
use chrono::{DateTime, FixedOffset};
use horizons_core::{
    mutation::*,
    service::{GetTaskRequest, HorizonsService, QueryContext, TaskId},
    store,
};
use mini_todo_core::Database;
use std::sync::Arc;

struct Fixed;

impl Clock for Fixed {
    fn now(&self) -> DateTime<FixedOffset> {
        "2028-02-29T12:00:00Z".parse().unwrap()
    }
}

pub struct Fixture {
    pub db: Arc<Database>,
    pub reader: HorizonsService,
    pub writer: MutationService,
}

impl Fixture {
    pub fn open(policy: MutationPolicy) -> (tempfile::TempDir, Self) {
        let dir = tempfile::tempdir().unwrap();
        let db = store::open(dir.path(), false, Fixed.now().date_naive()).unwrap();
        (dir, Self::new(db, policy))
    }

    pub fn new(db: Database, policy: MutationPolicy) -> Self {
        let db = Arc::new(db);
        let reader = HorizonsService::new(
            db.clone(),
            QueryContext {
                reference_date: Fixed.now().date_naive(),
                timezone: "UTC".into(),
            },
            policy.read,
        );
        let context = ExecutionContext {
            workspace_id: "test".into(),
            actor: Actor {
                id: "worker".into(),
                kind: ActorKind::Cli,
            },
            policy,
            timezone: "UTC".into(),
        };
        let writer = MutationService::new(db.clone(), context, Arc::new(Fixed));
        Self { db, reader, writer }
    }

    // Each distinct request in a profile supplies a different nonce.
    // Retrying the same operation deliberately preserves its ID.
    pub fn request(&self, nonce: &str, operations: Vec<Operation>) -> MutationRequest {
        MutationRequest {
            api_version: 1,
            request_id: format!("{}-{nonce}", Fixed.now().timestamp()),
            generation: self.reader.generation().unwrap(),
            operations,
        }
    }

    pub fn target(&self, id: TaskId) -> Target {
        let version = self
            .reader
            .versioned_task(GetTaskRequest {
                id,
                include_notes: false,
            })
            .unwrap();
        Target::Existing {
            id,
            expected_revision: version.revision,
        }
    }
}

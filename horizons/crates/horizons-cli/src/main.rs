mod args;
mod output;
mod read;
mod write;

use args::{Cli, Command, Profile, Project, Task};
use chrono::Local;
use clap::Parser;
use horizons_core::{
    mutation::{Actor, ActorKind, ExecutionContext, LocalClock, MutationPolicy, MutationService},
    service::{HorizonsService, QueryContext},
    store,
};
use output::{Result, failure};
use serde_json::json;
use std::{path::PathBuf, process::ExitCode, sync::Arc};

fn request_id() -> String {
    format!(
        "{}-{}",
        Local::now().timestamp(),
        uuid::Uuid::new_v4().simple()
    )
}

fn data_root() -> Result<PathBuf> {
    // The subprocess tests never use the user's profile. Release builds have
    // no path override and only resolve named desktop profiles.
    #[cfg(debug_assertions)]
    if let Some(root) = std::env::var_os("HORIZONS_CLI_TEST_ROOT") {
        return Ok(root.into());
    }
    dirs::data_local_dir()
        .ok_or_else(|| failure("storage_error", "Cannot locate application data.", 1))
}

fn run(cli: Cli) -> Result {
    let demo = matches!(cli.profile, Profile::Demo);
    let name = if demo { "demo" } else { "personal" };
    let dir = store::profile(&data_root()?, demo);
    let policy = MutationPolicy {
        allow_undo: false,
        ..MutationPolicy::full()
    };
    let open = || {
        store::open_existing_profile(&dir, Local::now().date_naive()).map_err(|e| match e {
            store::ProfileError::Busy => failure(
                e.code(),
                "Close Horizons or wait for the current command, then retry.",
                3,
            ),
            _ => failure(e.code(), "Unable to open the Horizons profile.", 1),
        })
    };
    let connect = || {
        let db = Arc::new(open()?.ok_or_else(|| {
            failure(
                "profile_not_initialized",
                "Open this profile in Horizons first.",
                1,
            )
        })?);
        let query = QueryContext {
            reference_date: Local::now().date_naive(),
            timezone: "Local".into(),
        };
        let reads = HorizonsService::new(db.clone(), query, policy.read);
        Ok::<_, output::Error>((db, reads))
    };
    // Finish parsing input (including stdin) before acquiring ownership.
    let write = match cli.command {
        Command::Status { new_request_id } => {
            let db = open()?;
            let now = Local::now();
            let mut status = json!({"profile":name,"initialized":db.is_some(),"date":now.date_naive(),"timezone":"Local","utc_offset":now.offset().to_string()});
            if let Some(db) = db {
                let reads = HorizonsService::new(
                    Arc::new(db),
                    QueryContext {
                        reference_date: now.date_naive(),
                        timezone: "Local".into(),
                    },
                    policy.read,
                );
                status["generation"] = reads.generation()?.into();
                if new_request_id {
                    status["request_id"] = request_id().into();
                }
            }
            return Ok(status);
        }
        Command::Today => return read::today(&connect()?.1),
        Command::Search(cmd) => return cmd.run(&connect()?.1),
        Command::Agenda(cmd) => return cmd.run(&connect()?.1),
        Command::Context(cmd) => return cmd.run(&connect()?.1),
        Command::Project(Project::List(cmd)) => return cmd.run(&connect()?.1),
        Command::Project(Project::Get(cmd)) => return cmd.run(&connect()?.1),
        Command::Task(Task::List(cmd)) => return cmd.run(&connect()?.1),
        Command::Task(Task::Get(cmd)) => return cmd.run(&connect()?.1),
        Command::Task(Task::Create(cmd)) => cmd.prepare()?,
        Command::Task(Task::Complete(cmd)) => cmd.prepare(true)?,
        Command::Task(Task::Reopen(cmd)) => cmd.prepare(false)?,
        Command::Preview(cmd) => cmd.prepare()?,
        Command::Apply(cmd) => cmd.prepare()?,
    };
    let (db, reads) = connect()?;
    let context = ExecutionContext {
        workspace_id: name.into(),
        actor: Actor {
            id: "local-cli".into(),
            kind: ActorKind::Cli,
        },
        policy,
        timezone: "Local".into(),
    };
    let service = MutationService::new(db.clone(), context, Arc::new(LocalClock));
    write.run(&service, reads.generation()?, || {
        store::recovery::daily(&db).map_err(|_| {
            failure(
                "backup_failed",
                "Daily backup failed. No task changes were made.",
                1,
            )
        })
    })
}

fn main() -> ExitCode {
    match Cli::try_parse() {
        Ok(cli) => {
            let pretty = cli.pretty;
            output::emit(run(cli), pretty)
        }
        Err(e) if !e.use_stderr() => e.exit(),
        Err(_) => output::emit(
            Err(output::invalid("Invalid arguments. See --help for usage.")),
            false,
        ),
    }
}

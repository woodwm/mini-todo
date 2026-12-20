mod args;
mod output;
mod read;
mod write;

use args::{Cli, Command, Profile, Project, Task};
use bearing_core::{ErrorKind, Workspace};
use bearing_ipc::Request;
use chrono::Local;
use clap::Parser;
use output::{Result, failure};
use std::{path::PathBuf, process::ExitCode};

fn data_root() -> Result<PathBuf> {
    // The subprocess tests never use the user's profile. Release builds have
    // no path override and only resolve named desktop profiles.
    #[cfg(debug_assertions)]
    if std::env::var_os("HORIZONS_CLI_TEST_ROOT").is_some() {
        return Err(failure(
            "storage_error",
            "Use BEARING_CLI_TEST_ROOT instead.",
            1,
        ));
    }
    #[cfg(debug_assertions)]
    if let Some(root) = std::env::var_os("BEARING_CLI_TEST_ROOT") {
        return Ok(root.into());
    }
    dirs::data_local_dir()
        .ok_or_else(|| failure("storage_error", "Cannot locate application data.", 1))
}

fn run(cli: Cli) -> Result {
    let demo = matches!(cli.profile, Profile::Demo);
    let base = data_root()?;
    // Finish parsing input (including stdin) before acquiring ownership.
    let auto_generation =
        matches!(&cli.command, Command::Task(Task::Create(c)) if c.generation.is_none());
    let mut request = match cli.command {
        Command::Status { new_request_id } => Request::Status(new_request_id),
        Command::Today => Request::Today,
        Command::Search(cmd) => cmd.prepare(),
        Command::Agenda(cmd) => cmd.prepare(),
        Command::Context(cmd) => cmd.prepare(),
        Command::Project(Project::List(cmd)) => cmd.prepare(),
        Command::Project(Project::Get(cmd)) => cmd.prepare(),
        Command::Task(Task::List(cmd)) => cmd.prepare(),
        Command::Task(Task::Get(cmd)) => cmd.prepare(),
        Command::Task(Task::Create(cmd)) => cmd.prepare()?,
        Command::Task(Task::Complete(cmd)) => cmd.prepare(true)?,
        Command::Task(Task::Reopen(cmd)) => cmd.prepare(false)?,
        Command::Preview(cmd) => cmd.prepare()?,
        Command::Apply(cmd) => cmd.prepare()?,
    };
    Workspace::migrate_profiles(&base).map_err(|e| {
        let exit = if e.kind() == ErrorKind::Busy { 3 } else { 1 };
        failure(e.code(), &e.to_string(), exit)
    })?;
    let dir = Workspace::profile(&base, demo);
    let owner = Workspace::open_existing(&dir, Local::now().date_naive());
    let run = |request: Request| match &owner {
        Ok(Some(workspace)) => request.execute(workspace, demo),
        Ok(None) if matches!(request, Request::Status(_)) => Ok(bearing_ipc::uninitialized(demo)),
        Ok(None) => Err(failure(
            "profile_not_initialized",
            "Open this profile in Horizons first.",
            1,
        )),
        Err(e) if e.kind() == ErrorKind::Busy => bearing_ipc::remote(&dir, request),
        Err(e) => Err(failure(e.code(), "Unable to open the Horizons profile.", 1)),
    };
    // Know both retry tokens before submitting a convenience capture, even if the reply is lost.
    if auto_generation && let Request::Mutation(_, r) = &mut request {
        let status = run(Request::Status(false))?;
        r.generation = status["generation"]
            .as_str()
            .ok_or_else(|| {
                failure(
                    "profile_not_initialized",
                    "Open this profile in Horizons first.",
                    1,
                )
            })?
            .to_owned();
    }
    run(request)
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

use crate::{read, write};
use clap::{Parser, Subcommand, ValueEnum};

/// Read or edit an existing Horizons profile. Data commands return JSON.
/// Uses the running desktop automatically when it owns the profile.
#[derive(Parser)]
#[command(
    version,
    after_help = "Examples:\n  horizons-cli context --scope week\n  horizons-cli --profile demo today\n  horizons-cli task create \"Review manuscript\"\n  horizons-cli preview --file plan.json\n  horizons-cli apply --file plan.json --expect-preview TOKEN"
)]
pub struct Cli {
    /// Local desktop profile
    #[arg(long, global = true, value_enum, default_value = "personal")]
    pub profile: Profile,
    /// Indent JSON output
    #[arg(long, global = true)]
    pub pretty: bool,
    /// Return JSON (the default)
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Profile {
    Personal,
    Demo,
}

#[derive(Subcommand)]
pub enum Command {
    /// Report initialization, generation, local date and UTC offset
    Status {
        /// Generate an ID to retain for a new request and its retries
        #[arg(long)]
        new_request_id: bool,
    },
    /// Show today's tasks and progress
    Today,
    /// List scheduled tasks and deadlines in an inclusive range
    Agenda(read::Agenda),
    /// Get compact planning context with bounded output
    Context(read::Context),
    /// Search titles and tags using Horizons search syntax
    Search(read::Search),
    /// List, inspect, create or complete tasks
    #[command(subcommand)]
    Task(Task),
    /// List projects or inspect a board and its columns
    #[command(subcommand)]
    Project(Project),
    /// Simulate a JSON mutation request and return a preview token
    Preview(write::Preview),
    /// Commit a JSON mutation request atomically
    Apply(write::Apply),
}

#[derive(Subcommand)]
pub enum Task {
    /// Filter and page through tasks
    List(read::TaskList),
    /// Read a task with its generation and revision
    Get(read::TaskGet),
    /// Create an Inbox task or a scheduled task
    Create(write::Create),
    /// Complete a task using the original read tokens
    Complete(write::Completion),
    /// Reopen a completed task using the original read tokens
    Reopen(write::Completion),
}

#[derive(Subcommand)]
pub enum Project {
    /// List active boards
    List(read::ProjectList),
    /// Read a project with its generation and revision
    Get(read::ProjectGet),
}

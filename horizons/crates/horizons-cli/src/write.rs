use crate::output::{Result, data, invalid};
use crate::read::{Horizon, date, task_id};
use chrono::NaiveDate;
use clap::Args;
use horizons_core::{
    mutation::{MutationRequest, MutationService, Operation, Target, When},
    service::{ApiHorizon, TaskId},
};
use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

#[derive(Args)]
#[command(
    after_help = "For safe retries, run status --new-request-id first. Retain both --request-id and --generation and reuse the same arguments. A new ID creates another task."
)]
pub struct Create {
    /// Task title. Use -- before a title beginning with a dash.
    title: String,
    /// Calendar date (YYYY-MM-DD). Implies --horizon day.
    #[arg(long, value_parser = date)]
    date: Option<NaiveDate>,
    /// Defaults to Inbox when no date is supplied.
    #[arg(long, value_enum)]
    horizon: Option<Horizon>,
    /// Start of a timed block (HH:MM).
    #[arg(long, requires_all = ["date", "end"])]
    start: Option<String>,
    /// Exclusive end of a timed block (HH:MM).
    #[arg(long, requires = "start")]
    end: Option<String>,
    /// Use the same request ID and generation to retry a capture.
    #[arg(long, requires = "generation")]
    request_id: Option<String>,
    /// Original profile generation from status --new-request-id.
    #[arg(long, requires = "request_id")]
    generation: Option<String>,
}

#[derive(Args)]
pub struct Completion {
    #[arg(value_parser=task_id)]
    id: TaskId,
    /// Expected task revision from task get.
    #[arg(long)]
    revision: String,
    /// Profile generation from task get.
    #[arg(long)]
    generation: String,
    /// Reuse the original ID on retry.
    #[arg(long)]
    request_id: Option<String>,
}

const PLAN_HELP: &str = r#"Get a generation and request ID with horizons-cli status --new-request-id.
Example input (replace the two placeholders)
  {"api_version":1,"request_id":"ID","generation":"GENERATION","operations":[{"op":"create_task","title":"Draft"}]}

Review changes and warnings from horizons-cli preview --file plan.json.
Then run horizons-cli apply --file plan.json --expect-preview TOKEN.
Retry the identical input if the response is lost. Omitting the token applies directly."#;

#[derive(Args)]
#[command(after_help=PLAN_HELP)]
pub struct Preview {
    /// Read a v1 mutation request from this file (default or - for stdin).
    #[arg(long)]
    file: Option<PathBuf>,
}

#[derive(Args)]
#[command(after_help=PLAN_HELP)]
pub struct Apply {
    /// Read a v1 mutation request from this file (default or - for stdin).
    #[arg(long)]
    file: Option<PathBuf>,
    /// Require the token returned by preview for this request.
    #[arg(long)]
    expect_preview: Option<String>,
}

enum Mode {
    Preview,
    Apply(Option<String>),
}

pub struct Write {
    mode: Mode,
    request: MutationRequest,
    use_current_generation: bool,
}

impl Create {
    pub fn prepare(self) -> Result<Write> {
        let horizon = match self.horizon {
            Some(horizon) => horizon.into(),
            None if self.date.is_some() => ApiHorizon::Day,
            None => ApiHorizon::Inbox,
        };
        if matches!(horizon, ApiHorizon::Inbox | ApiHorizon::Lifetime) == self.date.is_some() {
            return Err(invalid("Supply --date for day, week, month or year only."));
        }
        let schedule = (horizon != ApiHorizon::Inbox).then_some(When {
            horizon,
            date: self.date,
            end_date: None,
            start: self.start,
            end: self.end,
            repeat: None,
        });
        Ok(Write::single(
            Operation::CreateTask {
                title: self.title,
                reference: None,
                schedule,
                parent: None,
                project: None,
            },
            self.request_id,
            self.generation,
        ))
    }
}

impl Completion {
    pub fn prepare(self, completed: bool) -> Result<Write> {
        if self.revision.is_empty() || self.generation.is_empty() {
            return Err(invalid("Both --revision and --generation are required."));
        }
        Ok(Write::single(
            Operation::SetCompletion {
                target: Target::Existing {
                    id: self.id,
                    expected_revision: self.revision,
                },
                completed,
            },
            self.request_id,
            Some(self.generation),
        ))
    }
}

impl Preview {
    pub fn prepare(self) -> Result<Write> {
        Write::read(self.file, Mode::Preview)
    }
}

impl Apply {
    pub fn prepare(self) -> Result<Write> {
        Write::read(self.file, Mode::Apply(self.expect_preview))
    }
}

impl Write {
    fn single(op: Operation, request_id: Option<String>, generation: Option<String>) -> Self {
        Self {
            mode: Mode::Apply(None),
            use_current_generation: generation.is_none(),
            request: MutationRequest {
                api_version: 1,
                request_id: request_id.unwrap_or_else(crate::request_id),
                generation: generation.unwrap_or_default(),
                operations: vec![op],
            },
        }
    }

    // Never wait for a producer or read unbounded input while owning a profile.
    fn read(file: Option<PathBuf>, mode: Mode) -> Result<Self> {
        let input: Box<dyn Read> = match file.as_deref() {
            Some(path) if path != Path::new("-") => Box::new(
                File::open(path).map_err(|_| invalid("Cannot open mutation request file."))?,
            ),
            _ => Box::new(io::stdin().lock()),
        };
        let mut bytes = Vec::new();
        input
            .take(1_048_576 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| invalid("Cannot read mutation request."))?;
        Ok(Self {
            mode,
            request: MutationRequest::from_json(&bytes)?,
            use_current_generation: false,
        })
    }

    pub fn run(
        mut self,
        service: &MutationService,
        generation: String,
        backup: impl FnOnce() -> Result<()>,
    ) -> Result {
        if self.use_current_generation {
            self.request.generation = generation;
        }
        let request_id = self.request.request_id.clone();
        let generation = self.request.generation.clone();
        let mut result = match self.mode {
            Mode::Preview => data(service.preview(self.request)?)?,
            Mode::Apply(token) => {
                if let Some(replay) = service.check_retry(&self.request, token.as_deref())? {
                    data(replay)?
                } else {
                    backup()?;
                    data(match token {
                        Some(token) => service.apply_with_preview(self.request, &token)?,
                        None => service.apply(self.request)?,
                    })?
                }
            }
        };
        if let Some(fields) = result.as_object_mut() {
            fields.remove("api_version");
            fields.insert("request_id".into(), request_id.into());
            fields.insert("generation".into(), generation.into());
        }
        Ok(result)
    }
}

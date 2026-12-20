use horizons_core::{mutation, service};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    process::ExitCode,
};

pub type Result<T = Value> = std::result::Result<T, Error>;

pub struct Error {
    value: Value,
    exit: u8,
}

pub fn failure(code: &str, message: &str, exit: u8) -> Error {
    Error {
        value: json!({"code":code,"message":message,"retryable":exit==3}),
        exit,
    }
}

pub fn invalid(message: &'static str) -> Error {
    failure("invalid_arguments", message, 2)
}

pub fn data(value: impl Serialize) -> Result {
    serde_json::to_value(value).map_err(|_| failure("output_error", "Cannot encode response.", 1))
}

impl From<service::ServiceError> for Error {
    fn from(error: service::ServiceError) -> Self {
        use service::ServiceError::*;
        let exit = match error {
            InvalidId | InvalidBudget | InvalidDateRange | InvalidFilter | InvalidPagination => 2,
            _ => 1,
        };
        Self {
            value: json!(error.response()),
            exit,
        }
    }
}

impl From<mutation::Error> for Error {
    fn from(error: mutation::Error) -> Self {
        use mutation::Code::*;
        let exit = match error.code {
            ProfileBusy => 3,
            InvalidId | InvalidOperation | InvalidSchedule | InvalidParent | InvalidPatch
            | InvalidReference | BatchLimitExceeded => 2,
            _ => 1,
        };
        Self {
            value: json!(error),
            exit,
        }
    }
}

pub fn emit(result: Result, pretty: bool) -> ExitCode {
    let (envelope, exit) = match result {
        Ok(data) => (json!({"api_version":1,"data":data}), 0),
        Err(error) => (json!({"api_version":1,"error":error.value}), error.exit),
    };
    let mut out = io::stdout().lock();
    let encoded = if pretty {
        serde_json::to_writer_pretty(&mut out, &envelope)
    } else {
        serde_json::to_writer(&mut out, &envelope)
    };
    if encoded.is_err() || writeln!(out).is_err() || out.flush().is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::from(exit)
}

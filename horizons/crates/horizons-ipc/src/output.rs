use horizons_core::{mutation, service};
use serde::Serialize;
use serde_json::{Value, json};
pub type Result<T = Value> = std::result::Result<T, Error>;

#[derive(Debug, Serialize, serde::Deserialize)]
pub struct Error {
    pub value: Value,
    pub exit: u8,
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

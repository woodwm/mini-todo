pub use horizons_ipc::output::*;
use serde_json::json;
use std::{
    io::{self, Write},
    process::ExitCode,
};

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

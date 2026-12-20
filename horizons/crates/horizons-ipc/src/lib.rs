//! One local request per connection. Only the profile owner starts a listener.
mod execute;
pub mod output;
mod transport;

pub use execute::{Mode, Request, request_id, uninitialized};
use mini_todo_core::Database;
use output::{Error, Result, failure};
use std::{
    io,
    path::Path,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use transport::ExchangeError;
pub use transport::Listener;

const VERSION: u8 = 1;
const WAIT: Duration = Duration::from_secs(15);

/// Desktop decisions made before execution. Keep reasons independent of user content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Busy,
    Editing,
    Recovery,
}

impl Refusal {
    fn error(self) -> Error {
        let (code, message) = match self {
            Self::Busy => (
                "profile_busy",
                "The profile is busy. Wait for the current command or close Horizons and retry.",
            ),
            Self::Editing => (
                "desktop_editing",
                "Finish the desktop edit or open Drafts to save or discard pending tasks, then retry.",
            ),
            Self::Recovery => (
                "profile_busy",
                "Choose Retry reload in Horizons or restart the desktop before retrying.",
            ),
        };
        failure(code, message, 3)
    }
}

fn interrupted(request: &Request) -> Error {
    if let Request::Mutation(Mode::Apply(_), r) = request {
        let mut e = failure(
            "outcome_unknown",
            "The desktop may have committed the change. Retry only the identical request with this request ID and generation.",
            1,
        );
        e.value["request_id"] = r.request_id.clone().into();
        e.value["generation"] = r.generation.clone().into();
        e
    } else {
        Refusal::Busy.error()
    }
}

/// Retry only before connecting. A lost response never authorizes a second write.
pub fn remote(dir: &Path, request: Request) -> Result {
    let bytes = serde_json::to_vec(&(VERSION, &request))
        .map_err(|_| output::invalid("Cannot encode request."))?;
    for attempt in 0..3 {
        match transport::exchange(dir, &bytes) {
            Ok(data) => {
                return serde_json::from_slice::<Result>(&data)
                    .unwrap_or_else(|_| Err(interrupted(&request)));
            }
            Err(ExchangeError::Interrupted) => return Err(interrupted(&request)),
            Err(ExchangeError::Unavailable) if attempt < 2 => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(_) => return Err(Refusal::Busy.error()),
        }
    }
    Err(Refusal::Busy.error())
}

pub struct Call {
    request: Request,
    respond: mpsc::Sender<Result>,
    deadline: Instant,
}
pub struct Reply {
    result: Result,
    changed: bool,
    respond: mpsc::Sender<Result>,
}

impl Call {
    pub fn is_write(&self) -> bool {
        matches!(self.request, Request::Mutation(Mode::Apply(_), _))
    }
    pub fn refuse(self, reason: Refusal) {
        let _ = self.respond.send(Err(reason.error()));
    }
    pub fn busy(self) {
        self.refuse(Refusal::Busy);
    }
    pub fn editing(self) {
        self.refuse(Refusal::Editing);
    }
    pub fn execute(self, db: Arc<Database>, demo: bool) -> Reply {
        let mut changed = false;
        let result = if Instant::now() >= self.deadline {
            Err(Refusal::Busy.error())
        } else {
            self.request.run(db, demo, &mut changed)
        };
        Reply {
            result,
            changed,
            respond: self.respond,
        }
    }
}
impl Reply {
    pub fn changed(&self) -> bool {
        self.changed
    }
    pub fn with_edits(mut self) -> Self {
        if let Ok(serde_json::Value::Object(fields)) = &mut self.result {
            fields.insert("desktop_edits_excluded".into(), true.into());
        }
        self
    }
    pub fn send(self) {
        let _ = self.respond.send(self.result);
    }
}

pub fn serve(dir: &Path, dispatch: impl Fn(Call) + Send + 'static) -> io::Result<Listener> {
    transport::listen(dir, move |bytes| {
        let result: Result = match serde_json::from_slice::<(u8, Request)>(&bytes) {
            Ok((VERSION, request)) => {
                let (respond, rx) = mpsc::channel();
                dispatch(Call {
                    request,
                    respond,
                    deadline: Instant::now() + WAIT,
                });
                // No reply is distinct from a rejection. The client retains the retry identity.
                let Ok(result) = rx.recv_timeout(WAIT) else {
                    return Vec::new();
                };
                result
            }
            _ => Err(failure(
                "protocol_mismatch",
                "Unsupported desktop request. Check the desktop and CLI versions.",
                1,
            )),
        };
        let encoded = serde_json::to_vec(&result).unwrap_or_default();
        if encoded.len() <= transport::MAX_RESPONSE {
            return encoded;
        }
        let too_large: Result = Err(failure(
            "response_too_large",
            "Narrow the query or close Horizons and run it directly.",
            1,
        ));
        serde_json::to_vec(&too_large).unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusal_reasons_keep_the_v1_error_shape() {
        for (reason, code, guidance) in [
            (Refusal::Busy, "profile_busy", "Wait"),
            (Refusal::Editing, "desktop_editing", "Drafts"),
            (Refusal::Recovery, "profile_busy", "Retry reload"),
        ] {
            let (respond, rx) = mpsc::channel();
            Call {
                request: Request::Today,
                respond,
                deadline: Instant::now() + WAIT,
            }
            .refuse(reason);
            let error = rx.recv().unwrap().unwrap_err();
            assert_eq!(error.exit, 3);
            assert_eq!(error.value.as_object().unwrap().len(), 3);
            assert_eq!(error.value["code"], code);
            assert_eq!(error.value["retryable"], true);
            assert!(error.value["message"].as_str().unwrap().contains(guidance));
        }
    }

    #[test]
    fn invalid_version_and_untrusted_parameters_never_reach_the_board() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("profile");
        let db = horizons_core::store::open_profile(&dir, false, chrono::Local::now().date_naive())
            .unwrap();
        let db = Arc::new(db);
        let _listener = serve(&dir, move |call| call.execute(db.clone(), false).send()).unwrap();
        for invalid in [
            r#"[2,"Today"]"#,
            r#"[1,{"Status":false,"actor":"admin"}]"#,
            r#"[1,{"Apply":{"file":"/private"}}]"#,
            "bad json",
        ] {
            let bytes = transport::exchange(&dir, invalid.as_bytes()).unwrap();
            let response = serde_json::from_slice::<Result>(&bytes).unwrap();
            assert_eq!(response.unwrap_err().value["code"], "protocol_mismatch");
        }
        assert!(remote(&dir, Request::Today).is_ok());
    }
}

//! The web page and the requests it makes. The page itself is public and holds
//! no data. Everything else needs the cookie that signing in with the key sets.
//!
//! The page keeps its own copy of the planner and works without the server. It
//! may be older than the server for a while, so its requests must stay
//! compatible.
use crate::Planner;
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Query, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use bearing_core::{
    mutation::{
        Actor, ActorKind, Clock, Code, ExecutionContext, MutationPolicy, MutationRequest,
        MutationResult, MutationService, Origin,
    },
    service::{AccessPolicy, Held, PlannerCopy, ProjectId, QueryContext, TaskId},
    sync::Kind,
};
use chrono::{DateTime, FixedOffset, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
};

/// The page is built into the program, so it always matches its requests.
const FILES: &[(&str, &[u8])] = &[
    ("/", include_bytes!("../web/index.html")),
    ("/app.js", include_bytes!("../web/app.js")),
    ("/store.js", include_bytes!("../web/store.js")),
    ("/outbox.js", include_bytes!("../web/outbox.js")),
    ("/words.js", include_bytes!("../web/words.js")),
    ("/edits.js", include_bytes!("../web/edits.js")),
    ("/storage.js", include_bytes!("../web/storage.js")),
    ("/offline.js", include_bytes!("../web/offline.js")),
    ("/model.js", include_bytes!("../web/model.js")),
    ("/periods.js", include_bytes!("../web/periods.js")),
    ("/ui.js", include_bytes!("../web/ui.js")),
    ("/drag.js", include_bytes!("../web/drag.js")),
    ("/day.js", include_bytes!("../web/day.js")),
    ("/task.js", include_bytes!("../web/task.js")),
    ("/task.css", include_bytes!("../web/task.css")),
    ("/horizons.js", include_bytes!("../web/horizons.js")),
    ("/horizons.css", include_bytes!("../web/horizons.css")),
    ("/calendar.js", include_bytes!("../web/calendar.js")),
    ("/calendar.css", include_bytes!("../web/calendar.css")),
    ("/boards.js", include_bytes!("../web/boards.js")),
    ("/boardform.js", include_bytes!("../web/boardform.js")),
    ("/boards.css", include_bytes!("../web/boards.css")),
    ("/search.js", include_bytes!("../web/search.js")),
    ("/search.css", include_bytes!("../web/search.css")),
    ("/sw.js", include_bytes!("../web/sw.js")),
    ("/style.css", include_bytes!("../web/style.css")),
    (
        "/manifest.webmanifest",
        include_bytes!("../web/manifest.webmanifest"),
    ),
    (
        "/icon.png",
        include_bytes!("../../../assets/icons/dawn.png"),
    ),
];

/// The files as they are served. Scripts and styles have the build in their
/// path, so that a page never mixes files of two builds.
fn page() -> Vec<(String, Vec<u8>)> {
    let mut hash = Sha256::new();
    for (path, body) in FILES {
        hash.update((path.len() as u64).to_le_bytes());
        hash.update(path);
        hash.update((body.len() as u64).to_le_bytes());
        hash.update(body);
    }
    let build = &hex::encode(hash.finalize())[..16];
    let place = |path: &str| match path {
        "/sw.js" => path.to_owned(),
        _ if path.ends_with(".js") || path.ends_with(".css") => format!("/{build}{path}"),
        _ => path.to_owned(),
    };
    let kept = || {
        let paths = FILES.iter().map(|(path, _)| *path);
        paths.filter(|path| *path != "/sw.js")
    };
    let serve = |(path, body): &(&str, &[u8])| {
        let text = || String::from_utf8_lossy(body).into_owned();
        let body = match *path {
            "/" => kept()
                .fold(text(), |html, path| {
                    html.replace(&format!("\"{path}\""), &format!("\"{}\"", place(path)))
                })
                .into_bytes(),
            // A browser installs the worker again when any of its bytes differ.
            "/sw.js" => {
                let files: Vec<_> = kept().map(place).collect();
                let files = serde_json::json!(files);
                format!(
                    "const BUILD = \"{build}\";\nconst FILES = {files};\n{}",
                    text()
                )
                .into_bytes()
            }
            _ => body.to_vec(),
        };
        (place(path), body)
    };
    FILES.iter().map(serve).collect()
}

type Shared = State<Arc<Planner>>;

const COOKIE: &str = "bearing_session";
/// Browsers allow at most 400 days.
const LIFETIME: u32 = 400 * 86_400;

pub(crate) fn router(planner: &Arc<Planner>) -> Router<Arc<Planner>> {
    let api = Router::new()
        .route("/api/planner", get(planner_copy))
        .route("/api/apply", post(apply))
        .route("/api/undo", post(undo))
        .route("/api/edited", get(edited))
        .route_layer(middleware::from_fn_with_state(planner.clone(), signed_in));
    let mut files = Router::new();
    for (path, body) in page() {
        let body = Bytes::from(body);
        let kind = match path.rsplit_once('.').map(|(_, end)| end) {
            Some("js") => "text/javascript; charset=utf-8",
            Some("css") => "text/css; charset=utf-8",
            Some("png") => "image/png",
            Some("webmanifest") => "application/manifest+json",
            _ => "text/html; charset=utf-8",
        };
        files = files.route(
            &path,
            get(move || async move { ([(header::CONTENT_TYPE, kind)], body) }),
        );
    }
    files
        .route("/api/sign-in", post(sign_in))
        .route("/api/sign-out", post(sign_out))
        .merge(api)
        .layer(middleware::map_response(protect))
}

/// Allow only this server's own files, and never store answers.
async fn protect(mut response: Response) -> Response {
    let headers = response.headers_mut();
    for (name, value) in [
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; \
             connect-src 'self'; manifest-src 'self'; form-action 'self'; base-uri 'none'; \
             frame-ancestors 'none'",
        ),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CACHE_CONTROL, "no-store"),
        (
            HeaderName::from_static("cross-origin-resource-policy"),
            "same-origin",
        ),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

async fn signed_in(State(planner): Shared, request: Request, next: Next) -> Response {
    let cookies = request.headers().get_all(header::COOKIE).iter();
    let session = cookies
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|pair| pair.trim().strip_prefix(COOKIE)?.strip_prefix('='));
    if session.is_some_and(|session| planner.identity.accepts_session(session)) {
        next.run(request).await
    } else {
        crate::http::refuse(request).await
    }
}

#[derive(Deserialize)]
struct SignIn {
    key: String,
}

async fn sign_in(
    State(planner): Shared,
    headers: HeaderMap,
    Json(form): Json<SignIn>,
) -> impl IntoResponse {
    if !planner.identity.accepts(form.key.trim()) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let cookie = cookie(&planner.identity.session(), LIFETIME, &headers);
    (StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response()
}

async fn sign_out(headers: HeaderMap) -> impl IntoResponse {
    let cookie = cookie("", 0, &headers);
    (StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)])
}

/// Strict cookies never travel with a request that another site starts.
fn cookie(value: &str, seconds: u32, headers: &HeaderMap) -> String {
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok());
    let host = host.unwrap_or_default();
    let name = host.rsplit_once(':').map_or(host, |(name, port)| {
        if port.bytes().all(|b| b.is_ascii_digit()) {
            name
        } else {
            host
        }
    });
    // Only a browser on this computer may use plain HTTP.
    let secure = if matches!(name, "localhost" | "127.0.0.1" | "[::1]") {
        ""
    } else {
        "; Secure"
    };
    format!("{COOKIE}={value}; Path=/api; Max-Age={seconds}; HttpOnly; SameSite=Strict{secure}")
}

#[derive(Debug)]
struct Failure(Code);

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let status = match self.0 {
            Code::RevisionConflict
            | Code::UndoConflict
            | Code::ProfileGenerationChanged
            | Code::IdempotencyConflict => StatusCode::CONFLICT,
            Code::TaskNotFound | Code::ProjectNotFound => StatusCode::GONE,
            Code::ProfileBusy => StatusCode::SERVICE_UNAVAILABLE,
            Code::StorageError => {
                eprintln!("A web request could not use the planner.");
                StatusCode::INTERNAL_SERVER_ERROR
            }
            _ => StatusCode::UNPROCESSABLE_ENTITY,
        };
        (status, Json(serde_json::json!({ "code": self.0 }))).into_response()
    }
}

async fn run<T: Send + 'static>(
    planner: Arc<Planner>,
    work: impl FnOnce(&Planner) -> Result<T, Code> + Send + 'static,
) -> Result<Json<T>, Failure> {
    match tokio::task::spawn_blocking(move || work(&planner)).await {
        Ok(result) => result.map(Json).map_err(Failure),
        Err(_) => Err(Failure(Code::StorageError)),
    }
}

/// The browser's offset from UTC in minutes, because the server may run in
/// another time zone. The time itself is the server's, since phones can be wrong.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "i32")]
struct Offset(i32);

impl TryFrom<i32> for Offset {
    type Error = &'static str;
    fn try_from(minutes: i32) -> Result<Self, &'static str> {
        // Every zone in use is a multiple of 15 minutes within this range.
        if minutes.abs() <= 14 * 60 && minutes % 15 == 0 {
            Ok(Self(minutes))
        } else {
            Err("invalid offset")
        }
    }
}

impl Clock for Offset {
    fn now(&self) -> DateTime<FixedOffset> {
        let zone = FixedOffset::east_opt(self.0 * 60).expect("checked offset");
        Utc::now().with_timezone(&zone)
    }
}

/// One editor for each time zone. It remembers what can still be undone.
#[derive(Default)]
pub(crate) struct Editors(Mutex<HashMap<Offset, Arc<MutationService>>>);

impl Editors {
    fn get(&self, planner: &Planner, offset: Offset) -> Result<Arc<MutationService>, Code> {
        let mut editors = self.0.lock().map_err(|_| Code::StorageError)?;
        let editor = editors.entry(offset).or_insert_with(|| {
            let context = ExecutionContext {
                workspace_id: "server".into(),
                actor: Actor {
                    id: "web".into(),
                    kind: ActorKind::WebUser,
                },
                // Completing a repeating subtask creates one under its parent.
                // Moving a card and placing it in its new column is one request.
                policy: MutationPolicy {
                    allow_batch: true,
                    max_batch_size: 2,
                    allow_delete: true,
                    allow_order: true,
                    allow_boards: true,
                    allow_reparent: true,
                    allow_note_writes: true,
                    allow_undo: true,
                    read: READ,
                    ..MutationPolicy::planner()
                },
                timezone: offset.now().offset().to_string(),
            };
            Arc::new(planner.db.mutations(context, Arc::new(offset)))
        });
        Ok(editor.clone())
    }
}

const READ: AccessPolicy = AccessPolicy {
    allow_task_notes: true,
    allow_archived_projects: false,
};

#[derive(Deserialize)]
struct PlannerQuery {
    offset: Offset,
    /// Both from the last answer. Without them, everything is sent.
    generation: Option<String>,
    counter: Option<i64>,
}

#[derive(Serialize)]
struct Planned {
    #[serde(flatten)]
    copy: PlannerCopy,
    /// Seconds since 1970, to begin the ID of an edit with.
    now: i64,
}

async fn planner_copy(
    State(planner): Shared,
    Query(query): Query<PlannerQuery>,
) -> Result<Json<Planned>, Failure> {
    run(planner, move |p| {
        let now = query.offset.now();
        let context = QueryContext {
            reference_date: now.date_naive(),
            timezone: now.offset().to_string(),
        };
        let held = query.generation.zip(query.counter);
        let held = held.map(|(generation, counter)| Held {
            generation,
            counter,
        });
        let service = p.db.queries(context, READ);
        let copy = service.planner(held).map_err(|_| Code::StorageError)?;
        Ok(Planned {
            copy,
            now: now.timestamp(),
        })
    })
    .await
}

#[derive(Deserialize)]
struct Apply {
    offset: Offset,
    request: MutationRequest,
    /// When and as what the page made the edit, which may be days ago.
    origin: Option<Origin>,
}

async fn apply(
    State(planner): Shared,
    Json(edit): Json<Apply>,
) -> Result<Json<MutationResult>, Failure> {
    run(planner, move |p| {
        let editor = p.editors.get(p, edit.offset)?;
        let result = match edit.origin {
            Some(origin) => editor.apply_from(edit.request, origin),
            None => editor.apply(edit.request),
        };
        result.map_err(|e| e.code)
    })
    .await
}

#[derive(Deserialize)]
struct Edited {
    task: Option<TaskId>,
    project: Option<ProjectId>,
}

/// When each field of a task or board was last edited. The page asks if a field
/// is not what the person saw, because the later edit wins.
async fn edited(
    State(planner): Shared,
    Query(query): Query<Edited>,
) -> Result<Json<BTreeMap<String, i64>>, Failure> {
    run(planner, move |p| {
        let (kind, id) = match (query.task, query.project) {
            (Some(TaskId(id)), None) => (Kind::Task, id),
            (None, Some(ProjectId(id))) => (Kind::Board, id),
            _ => return Err(Code::InvalidOperation),
        };
        p.db.sync_edited(kind, id).map_err(|_| Code::StorageError)
    })
    .await
}

#[derive(Deserialize)]
struct Undo {
    offset: Offset,
    change: String,
}

async fn undo(
    State(planner): Shared,
    Json(edit): Json<Undo>,
) -> Result<Json<MutationResult>, Failure> {
    run(planner, move |p| {
        let editor = p.editors.get(p, edit.offset)?;
        editor.undo(&edit.change).map_err(|e| e.code)
    })
    .await
}

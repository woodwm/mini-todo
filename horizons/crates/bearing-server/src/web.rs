//! The web page and the requests it makes. The page itself is public and holds
//! no data. Everything else needs the cookie that signing in with the key sets.
use crate::Planner;
use axum::{
    Json, Router,
    extract::{Query, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use bearing_core::{
    mutation::{
        Actor, ActorKind, Clock, Code, ExecutionContext, MutationPolicy, MutationRequest,
        MutationResult, MutationService,
    },
    service::{AccessPolicy, DayPlan, QueryContext, ServiceError},
};
use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

type Shared = State<Arc<Planner>>;

const COOKIE: &str = "bearing_session";
/// Browsers allow at most 400 days.
const LIFETIME: u32 = 400 * 86_400;

pub(crate) fn router(planner: &Arc<Planner>) -> Router<Arc<Planner>> {
    let api = Router::new()
        .route("/api/plan", get(plan))
        .route("/api/apply", post(apply))
        .route("/api/undo", post(undo))
        .route_layer(middleware::from_fn_with_state(planner.clone(), signed_in));
    let page = |content_type: &'static str, body: &'static [u8]| {
        get(move || async move { ([(header::CONTENT_TYPE, content_type)], body) })
    };
    Router::new()
        .route(
            "/",
            page(
                "text/html; charset=utf-8",
                include_bytes!("../web/index.html"),
            ),
        )
        .route(
            "/app.js",
            page(
                "text/javascript; charset=utf-8",
                include_bytes!("../web/app.js"),
            ),
        )
        .route(
            "/style.css",
            page(
                "text/css; charset=utf-8",
                include_bytes!("../web/style.css"),
            ),
        )
        .route(
            "/manifest.webmanifest",
            page(
                "application/manifest+json",
                include_bytes!("../web/manifest.webmanifest"),
            ),
        )
        .route(
            "/icon.png",
            page(
                "image/png",
                include_bytes!("../../../assets/icons/dawn.png"),
            ),
        )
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
                policy: MutationPolicy {
                    allow_reparent: true,
                    allow_undo: true,
                    ..MutationPolicy::planner()
                },
                timezone: offset.now().offset().to_string(),
            };
            Arc::new(planner.db.mutations(context, Arc::new(offset)))
        });
        Ok(editor.clone())
    }
}

#[derive(Deserialize)]
struct PlanQuery {
    offset: Offset,
    /// Today if absent.
    day: Option<NaiveDate>,
}

#[derive(Serialize)]
struct Plan {
    #[serde(flatten)]
    plan: DayPlan,
    /// Seconds since 1970, to begin the ID of an edit with.
    now: i64,
}

async fn plan(
    State(planner): Shared,
    Query(query): Query<PlanQuery>,
) -> Result<Json<Plan>, Failure> {
    run(planner, move |p| {
        let now = query.offset.now();
        let today = now.date_naive();
        let context = QueryContext {
            reference_date: today,
            timezone: now.offset().to_string(),
        };
        let service = p.db.queries(context, AccessPolicy::default());
        let plan = service
            .day_plan(query.day.unwrap_or(today))
            .map_err(|error| match error {
                ServiceError::InvalidDateRange => Code::InvalidSchedule,
                _ => Code::StorageError,
            })?;
        Ok(Plan {
            plan,
            now: now.timestamp(),
        })
    })
    .await
}

#[derive(Deserialize)]
struct Apply {
    offset: Offset,
    request: MutationRequest,
}

async fn apply(
    State(planner): Shared,
    Json(edit): Json<Apply>,
) -> Result<Json<MutationResult>, Failure> {
    run(planner, move |p| {
        let editor = p.editors.get(p, edit.offset)?;
        editor.apply(edit.request).map_err(|e| e.code)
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

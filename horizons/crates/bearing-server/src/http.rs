//! The requests that join and sync. Every one needs the key.
//! `web` has the ones for browsers.
use crate::{Planner, web};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{StatusCode, header::AUTHORIZATION},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use bearing_core::sync::{
    self, Cursors, Message, PROTOCOL,
    wire::{Exchange, Hello, Status, Welcome},
};
use std::sync::Arc;

/// Room for a first sync of a very large planner.
const LIMIT: usize = 128 * 1024 * 1024;

type Shared = State<Arc<Planner>>;

pub(crate) fn router(planner: Arc<Planner>) -> Router {
    let devices = Router::new()
        .route("/v1/status", get(status))
        .route("/v1/planner", get(whole_planner))
        .route("/v1/hello", post(hello))
        .route("/v1/exchange", post(exchange))
        .layer(DefaultBodyLimit::max(LIMIT))
        // The key is checked before a body is read.
        .route_layer(middleware::from_fn_with_state(planner.clone(), authorize));
    devices.merge(web::router(&planner)).with_state(planner)
}

async fn authorize(State(planner): Shared, request: Request, next: Next) -> Response {
    let key = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok()?.strip_prefix("Bearer "));
    if key.is_some_and(|key| planner.identity.accepts(key)) {
        next.run(request).await
    } else {
        refuse(request).await
    }
}

/// Closing with a small body unread resets the connection, and the other side
/// would report an unreachable server instead of a wrong key.
pub(crate) async fn refuse(request: Request) -> Response {
    let _ = axum::body::to_bytes(request.into_body(), 64 * 1024).await;
    StatusCode::UNAUTHORIZED.into_response()
}

struct Failure(sync::Error);

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let status = match self.0 {
            sync::Error::Duplicate => StatusCode::CONFLICT,
            sync::Error::Protocol(_) => StatusCode::UPGRADE_REQUIRED,
            sync::Error::Invalid(_) | sync::Error::Gap => StatusCode::UNPROCESSABLE_ENTITY,
            _ => {
                eprintln!("Sync failed: {}", self.0);
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        status.into_response()
    }
}

/// SQLite blocks, so it runs outside the network threads.
async fn run<T: Send + 'static>(
    planner: Arc<Planner>,
    work: impl FnOnce(&Planner) -> Result<T, sync::Error> + Send + 'static,
) -> Result<Json<T>, Failure> {
    match tokio::task::spawn_blocking(move || work(&planner)).await {
        Ok(result) => result.map(Json).map_err(Failure),
        Err(_) => Err(Failure(sync::Error::Invalid("request".into()))),
    }
}

async fn status(State(planner): Shared) -> Result<Json<Status>, Failure> {
    run(planner, |p| {
        Ok(Status {
            protocol: PROTOCOL,
            server: p.identity.id.clone(),
            empty: p.db.sync_is_empty()?,
        })
    })
    .await
}

/// For a device that replaces its own planner on joining.
async fn whole_planner(State(planner): Shared) -> Result<Json<Message>, Failure> {
    run(planner, |p| p.db.sync_changes("", &Cursors::new())).await
}

async fn hello(State(planner): Shared, Json(hello): Json<Hello>) -> Result<Json<Welcome>, Failure> {
    run(planner, move |p| {
        if hello.protocol != PROTOCOL {
            return Err(sync::Error::Protocol(hello.protocol));
        }
        p.db.sync_admit(&hello.session)?;
        Ok(Welcome {
            server: p.identity.id.clone(),
            cursors: p.db.sync_cursors()?,
            copy: p.db.sync_session()?.copy,
        })
    })
    .await
}

async fn exchange(
    State(planner): Shared,
    Json(request): Json<Exchange>,
) -> Result<Json<Message>, Failure> {
    run(planner, move |p| {
        p.db.sync_receive(&request.message)?;
        p.db.sync_changes(request.message.copy(), &request.cursors)
    })
    .await
}

//! A personal sync server. It keeps one more full copy of a planner, and each
//! device exchanges changes with it. No device needs it in order to work.
//! It also serves a small web page for phones, which works offline once it was loaded.
mod http;
mod identity;
#[cfg(test)]
mod tests;
mod web;

use bearing_core::Workspace;
use identity::Identity;
use std::{
    fmt,
    net::{SocketAddr, TcpListener},
    path::Path,
    sync::Arc,
    thread::JoinHandle,
    time::Duration,
};
use tokio::sync::oneshot;

pub use identity::{key, new_key};

#[derive(Debug)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<String> for Error {
    fn from(message: String) -> Self {
        Self(message)
    }
}

struct Planner {
    identity: Identity,
    db: Workspace,
    editors: web::Editors,
}

/// A running server. It stops when dropped, after the current requests.
pub struct Server {
    address: SocketAddr,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    pub fn start(dir: &Path, listen: SocketAddr) -> Result<Self, Error> {
        let identity = Identity::open(dir)?;
        let db = Workspace::open(dir, false, chrono::Local::now().date_naive())
            .map_err(|e| Error(e.to_string()))?;
        if db
            .sync_server()
            .map_err(|e| Error(e.to_string()))?
            .is_none()
        {
            db.sync_offer(&identity.id)
                .map_err(|e| Error(e.to_string()))?;
        }
        let bind = |error| Error(format!("Could not listen on {listen}. {error}"));
        let listener = TcpListener::bind(listen).map_err(bind)?;
        listener.set_nonblocking(true).map_err(bind)?;
        let address = listener.local_addr().map_err(bind)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| Error(e.to_string()))?;
        let planner = Arc::new(Planner {
            identity,
            db,
            editors: Default::default(),
        });
        let (stop, stopped) = oneshot::channel();
        let thread = std::thread::spawn(move || {
            runtime.block_on(async move {
                tokio::spawn(back_up(planner.clone()));
                let listener = tokio::net::TcpListener::from_std(listener).expect("listener");
                let _ = axum::serve(listener, http::router(planner))
                    .with_graceful_shutdown(async {
                        let _ = stopped.await;
                    })
                    .await;
            });
            // Idle connections must not hold up the exit.
            runtime.shutdown_timeout(Duration::from_secs(5));
        });
        Ok(Self {
            address,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Keep the same seven daily copies as the desktop.
async fn back_up(planner: Arc<Planner>) {
    loop {
        let db = planner.db.clone();
        if let Ok(Err(error)) = tokio::task::spawn_blocking(move || db.daily()).await {
            eprintln!("Daily backup failed: {error}");
        }
        tokio::time::sleep(Duration::from_secs(60 * 60)).await;
    }
}

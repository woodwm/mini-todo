#[cfg(not(debug_assertions))]
compile_error!("CLI integration tests require isolated debug profiles");

use bearing_core::Workspace;
use serde_json::Value;
use std::{
    path::PathBuf,
    process::{Command, Stdio},
    sync::Mutex,
};

// Avoid forking another CLI process while a short-lived fixture lock is held.
// Release before waiting so concurrent commands and the IPC server still overlap.
static FIXTURE_SPAWN: Mutex<()> = Mutex::new(());
use tempfile::TempDir;

pub struct Profile {
    pub root: TempDir,
}

impl Profile {
    // Fixtures that seed through Workspace::open should acquire the lock just once.
    // A parallel subprocess can briefly inherit an open lock across fork/exec.
    pub fn uninitialized() -> Self {
        Self {
            root: tempfile::tempdir().unwrap(),
        }
    }

    pub fn new() -> Self {
        let profile = Self::uninitialized();
        let _guard = FIXTURE_SPAWN.lock().unwrap();
        drop(profile.open());
        profile
    }

    pub fn dir(&self) -> PathBuf {
        Workspace::profile(self.root.path(), false)
    }

    pub fn open(&self) -> Workspace {
        self.open_at(chrono::Local::now().date_naive())
    }

    pub fn open_at(&self, day: chrono::NaiveDate) -> Workspace {
        Workspace::open(&self.dir(), false, day).unwrap()
    }

    pub fn command(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_bearing"));
        cmd.current_dir(self.root.path())
            .env("BEARING_CLI_TEST_ROOT", self.root.path());
        cmd
    }

    fn invoke(&self, args: &[&str], code: i32) -> Value {
        let child = {
            let _guard = FIXTURE_SPAWN.lock().unwrap();
            self.command()
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        };
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?}: {out:?}");
        assert!(out.stderr.is_empty(), "{out:?}");
        let json: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(json["api_version"], 1);
        assert_eq!(json.as_object().unwrap().len(), 2);
        json
    }

    pub fn ok(&self, args: &[&str]) -> Value {
        self.invoke(args, 0).get("data").unwrap().clone()
    }

    pub fn err(&self, args: &[&str], code: i32) -> Value {
        self.invoke(args, code).get("error").unwrap().clone()
    }
}

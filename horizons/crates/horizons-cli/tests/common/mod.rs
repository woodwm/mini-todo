#[cfg(not(debug_assertions))]
compile_error!("CLI integration tests require isolated debug profiles");

use horizons_core::Workspace;
use serde_json::Value;
use std::{path::PathBuf, process::Command};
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
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_horizons-cli"));
        cmd.current_dir(self.root.path())
            .env("HORIZONS_CLI_TEST_ROOT", self.root.path());
        cmd
    }

    fn invoke(&self, args: &[&str], code: i32) -> Value {
        let out = self.command().args(args).output().unwrap();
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

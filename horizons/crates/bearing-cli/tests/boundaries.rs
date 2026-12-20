// Cargo metadata includes optional, renamed and target-specific declarations,
// even on hosts where their cfg does not match.
use serde_json::Value;
use std::process::Command;

#[test]
fn storage_is_owned_by_core() {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--locked", "--no-deps", "--format-version", "1"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: Value = serde_json::from_slice(&output.stdout).unwrap();
    let packages = metadata["packages"].as_array().unwrap();
    for name in ["bearing", "bearing-ipc", "bearing-cli"] {
        let package = packages.iter().find(|p| p["name"] == name).unwrap();
        for dep in package["dependencies"].as_array().unwrap() {
            if dep["kind"].is_null() {
                let dependency = dep["name"].as_str().unwrap();
                assert!(
                    !matches!(dependency, "mini-todo-core" | "rusqlite"),
                    "{name} must access {dependency} through bearing-core"
                );
            }
        }
    }
}

#[test]
fn branded_help() {
    let output = Command::new(env!("CARGO_BIN_EXE_bearing"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("Usage: bearing"));
    assert!(!help.to_lowercase().contains("horizons"));
}

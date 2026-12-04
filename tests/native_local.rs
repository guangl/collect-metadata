#![cfg(feature = "native")]

use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

fn call(request: Value) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_collect-metadata-engine"))
        .env("DATABASE_URL", "invalid-unused-nas-dsn")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(&request).unwrap())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn local_scan_and_validation_work_without_a_server() {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("Steins Gate (2011)");
    std::fs::create_dir(&folder).unwrap();
    let video = folder.join("Steins.Gate.S01E01.mkv");
    std::fs::write(&video, []).unwrap();
    let scan = call(json!({"action": "scan", "folder": folder}));
    assert_eq!(scan["data"]["files"], 1);
    let works = scan["data"]["works"].as_array().unwrap();
    assert_eq!(works.len(), 1);
    let paths = &works[0]["source_files"];
    assert_eq!(paths.as_array().unwrap().len(), 1);
    let bad_output = call(json!({"action":"collect", "paths":paths, "directory":video}));
    assert_eq!(bad_output["error"], "请选择本机输出目录。");
}

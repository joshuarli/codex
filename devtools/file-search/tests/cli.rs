use std::fs;
use std::path::Path;
use std::process::Command;
use std::process::Output;

fn search(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_codex-file-search"))
        .arg("--cwd")
        .arg(root)
        .args(args)
        .output()
        .expect("run codex-file-search")
}

#[test]
fn search_reports_unicode_scalar_indices_as_json() {
    let dir = tempfile::tempdir().expect("create fixture directory");
    fs::write(dir.path().join("café.rs"), b"").expect("write matching file");
    fs::write(dir.path().join("nope.txt"), b"").expect("write nonmatching file");

    let result = search(dir.path(), &["--json", "--compute-indices", "café"]);
    assert!(result.status.success(), "{result:?}");
    assert!(result.stderr.is_empty(), "{result:?}");
    let row: serde_json::Value = serde_json::from_slice(&result.stdout).expect("read JSONL");
    assert_eq!(row["path"], "café.rs");
    assert_eq!(row["match_type"], "file");
    assert_eq!(row["indices"], serde_json::json!([0, 1, 2, 3]));
}

#[test]
fn missing_pattern_lists_files_in_the_selected_directory() {
    let dir = tempfile::tempdir().expect("create fixture directory");
    fs::write(dir.path().join("listing-witness"), b"").expect("write listing witness");

    let result = search(dir.path(), &[]);
    assert!(result.status.success(), "{result:?}");
    assert!(String::from_utf8_lossy(&result.stdout).contains("listing-witness"));
    assert!(String::from_utf8_lossy(&result.stderr).contains("No search pattern specified."));
}

#[test]
fn nonexistent_directory_returns_an_operational_error() {
    let dir = tempfile::tempdir().expect("create fixture directory");
    let result = search(&dir.path().join("missing"), &[]);
    assert!(!result.status.success(), "{result:?}");
    assert!(result.stdout.is_empty(), "{result:?}");
    assert!(String::from_utf8_lossy(&result.stderr).contains("No search pattern specified."));
}

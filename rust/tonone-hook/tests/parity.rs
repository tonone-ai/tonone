//! noop parity + harness self-tests. Hook ports: add tests/parity_<hook>.rs with `mod common;`.
mod common;
use common::*;
use common::TempDir;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

fn stub(hook: &str) -> PathBuf {
    crate_dir().join("tests/fixtures").join(hook).join("hook.js")
}

#[test]
fn noop_parity() {
    assert_parity("noop", &stub("noop"));
}

#[test]
fn noop_large_stdin_no_deadlock() {
    let big = vec![b'x'; 4 * 1024 * 1024];
    assert_fixture_parity("noop", &stub("noop"), &big, "4MB");
}

#[test]
fn unknown_hook_exits_zero() {
    let h = TempDir::new();
    let r = run_cmd(hook_cmd(BIN, &["does-not-exist"], &h.0), b"{}");
    assert_eq!(r, Run { stdout: String::new(), code: 0 });
}

#[test]
fn harness_detects_exit_code_and_stdout_mismatch() {
    let h = TempDir::new();
    let mut c = Command::new("sh");
    c.args(["-c", "echo hi; exit 3"]).current_dir(&h.0);
    assert_eq!(run_cmd(c, b""), Run { stdout: "hi\n".into(), code: 3 });
}

#[test]
fn mask_rules() {
    let root = Path::new("/tmp/x");
    let s = "a 2026-01-02T03:04:05.123Z b 123e4567-e89b-12d3-a456-426614174000 c 1700000000000 d 42 /tmp/x/f";
    assert_eq!(mask(s, root), "a <TS> b <UUID> c <NUM> d 42 <ROOT>/f");
    assert_eq!(mask("héllo", root), "héllo");
}

#[test]
fn stdin_never_closed_exits_zero_after_timeout() {
    use std::process::Stdio;
    let t = std::time::Instant::now();
    let mut child = Command::new(BIN)
        .arg("noop")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let held = child.stdin.take(); // keep the pipe open
    let status = child.wait().unwrap();
    drop(held);
    assert_eq!(status.code(), Some(0));
    assert!(t.elapsed() < Duration::from_secs(6), "took {:?}", t.elapsed());
}

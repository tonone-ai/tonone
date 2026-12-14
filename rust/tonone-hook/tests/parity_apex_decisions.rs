//! Parity: `tonone-hook apex_decisions` vs team/apex/hooks/apex-decisions.js (hook mode).
//!
//! JS reads: stdin event (`cwd`), env CLAUDE_PROJECT_DIR / TONONE_DECISIONS / TONONE_METRICS,
//! process cwd, `.git` + `.tonone/decisions.jsonl` up the tree. Writes: `.tonone/metrics.jsonl`
//! (TONONE_METRICS=on). The compared snapshot is the whole temp tree (timestamps masked).
//! The JS never runs git; "git repos" here are `.git` dirs/files, plus one real `git init`.
//! TZ=UTC for both sides (the Rust port reads zone-less ISO times as UTC; JS reads them as local).
//!
//! Fixtures: tests/fixtures/apex_decisions/*.json =
//! { cwd (relative to temp root, default "proj"), stdin | stdin_raw, dirs[], files{path:str},
//!   lines{path:[obj|str]} (one JSON/raw line each), symlinks{link:target}, chmod{path:octal},
//!   env{K:str|null} } ; "{{ROOT}}" expands to the per-run temp root.
mod common;
use common::*;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

const HOOK: &str = "apex_decisions";

fn js() -> PathBuf {
    plugin_root().join("team/apex/hooks/apex-decisions.js")
}

struct Setup {
    home: TempDir,
    cwd: PathBuf,
    env: Vec<(String, Option<String>)>,
    stdin: Vec<u8>,
    chmods: Vec<PathBuf>,
}

fn write(p: &Path, body: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, body).unwrap();
}

fn prepare(sc: &Value) -> Setup {
    let home = TempDir::new();
    let root = home.0.to_string_lossy().into_owned();
    let sub = |s: &str| s.replace("{{ROOT}}", &root);
    let cwd = home.0.join(sc["cwd"].as_str().unwrap_or("proj"));
    fs::create_dir_all(&cwd).unwrap();
    for d in sc["dirs"].as_array().into_iter().flatten() {
        fs::create_dir_all(home.0.join(d.as_str().unwrap())).unwrap();
    }
    for (p, body) in sc["files"].as_object().into_iter().flatten() {
        write(&home.0.join(p), body.as_str().unwrap().as_bytes());
    }
    for (p, lines) in sc["lines"].as_object().into_iter().flatten() {
        let mut text = String::new();
        for l in lines.as_array().unwrap() {
            match l.as_str() {
                Some(raw) => text.push_str(raw),
                None => text.push_str(&serde_json::to_string(l).unwrap()),
            }
            text.push('\n');
        }
        write(&home.0.join(p), text.as_bytes());
    }
    for (link, target) in sc["symlinks"].as_object().into_iter().flatten() {
        let l = home.0.join(link);
        fs::create_dir_all(l.parent().unwrap()).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(sub(target.as_str().unwrap()), l).unwrap();
    }
    let mut chmods = vec![];
    for (p, mode) in sc["chmod"].as_object().into_iter().flatten() {
        let path = home.0.join(p);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(u32::from_str_radix(mode.as_str().unwrap(), 8).unwrap())).unwrap();
        }
        chmods.push(path);
    }
    let mut env: Vec<(String, Option<String>)> = ["CLAUDE_PROJECT_DIR", "TONONE_DECISIONS", "TONONE_METRICS", "TONONE_DECISION_BY"]
        .iter()
        .map(|k| (k.to_string(), None))
        .collect();
    env.push(("TZ".into(), Some("UTC".into())));
    for (k, v) in sc["env"].as_object().into_iter().flatten() {
        env.push((k.clone(), v.as_str().map(sub)));
    }
    let stdin = match sc["stdin_raw"].as_str() {
        Some(r) => sub(r).into_bytes(),
        None => sub(&serde_json::to_string(&sc["stdin"]).unwrap()).into_bytes(),
    };
    Setup { home, cwd, env, stdin, chmods }
}

fn exec(program: &str, args: &[&str], s: &Setup) -> Run {
    let mut c = hook_cmd(program, args, &s.home.0);
    c.current_dir(&s.cwd);
    for (k, v) in &s.env {
        match v {
            Some(v) => c.env(k, v),
            None => c.env_remove(k),
        };
    }
    run_cmd(c, &s.stdin)
}

fn restore_perms(s: &Setup) {
    #[cfg(unix)]
    for p in &s.chmods {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o755));
    }
}

/// Run both implementations on two identical setups; assert parity; return the JS run.
fn run_setups(label: &str, a: &Setup, b: &Setup) -> Run {
    let j = exec("node", &[js().to_str().unwrap()], a);
    let r = exec(BIN, &[HOOK], b);
    restore_perms(a);
    restore_perms(b);
    assert_eq!(mask(&j.stdout, &a.home.0), mask(&r.stdout, &b.home.0), "[{HOOK}/{label}] stdout differs");
    assert_eq!(j.code, r.code, "[{HOOK}/{label}] exit code differs");
    assert_eq!(snapshot(&a.home.0), snapshot(&b.home.0), "[{HOOK}/{label}] side-effect tree differs");
    j
}

fn run_scenario(label: &str, sc: &Value) -> Run {
    run_setups(label, &prepare(sc), &prepare(sc))
}

fn load_fixtures() -> Vec<(String, Value)> {
    let dir = crate_dir().join("tests/fixtures").join(HOOK);
    let mut files: Vec<PathBuf> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    files.iter().map(|f| (f.file_name().unwrap().to_string_lossy().into_owned(), serde_json::from_slice(&fs::read(f).unwrap()).unwrap())).collect()
}

fn parallel(cases: &[(String, Value)]) -> Vec<(String, Run)> {
    let n = 6;
    let results = std::sync::Mutex::new(vec![]);
    std::thread::scope(|s| {
        for t in 0..n {
            let results = &results;
            s.spawn(move || {
                for (label, sc) in cases.iter().skip(t).step_by(n) {
                    let r = run_scenario(label, sc);
                    results.lock().unwrap().push((label.clone(), r));
                }
            });
        }
    });
    results.into_inner().unwrap()
}

#[test]
fn scenario_fixtures_parity() {
    let cases = load_fixtures();
    assert!(cases.len() >= 110, "fixture set shrank: {}", cases.len());
    let runs = parallel(&cases);
    // Not vacuous: plenty of fixtures print, plenty stay silent, all exit 0.
    let printed = runs.iter().filter(|(_, r)| !r.stdout.is_empty()).count();
    let silent = runs.len() - printed;
    assert!(printed >= 60 && silent >= 20, "printed={printed} silent={silent}");
    assert!(runs.iter().all(|(l, r)| r.code == 0 || panic!("{l} exit {}", r.code)));
    let metrics: Vec<_> = runs.iter().filter(|(l, _)| l.starts_with("metrics_") || l.starts_with("env_project_dir_dot")).collect();
    assert!(!metrics.is_empty());
}

fn base_scenario(files: Value) -> Value {
    json!({"cwd":"proj","dirs":["proj/.git"],"files":files,"stdin":{"cwd":"{{ROOT}}/proj"}})
}

fn rec_newest(i: usize, text: &str) -> String {
    rec(i, text).replace("2026-01-01", "2030-01-01")
}

fn rec(i: usize, text: &str) -> String {
    format!("{{\"id\":\"D-{i}\",\"ts\":\"2026-01-01T00:00:00.000Z\",\"title\":\"t{i}\",\"decision\":\"{text}\",\"why\":\"w\",\"reversible\":true,\"status\":\"active\",\"by\":\"apex\"}}\n")
}

const LOG: &str = "proj/.tonone/decisions.jsonl";

#[test]
fn big_file_tail_only() {
    // 1MiB boundary: exactly MAX (full read), MAX+1 (tail, first line dropped), and shifted tails.
    for extra in [0usize, 1, 2, 77, 200] {
        let target = 1024 * 1024 + extra;
        let mut body = String::new();
        let mut i = 1;
        while body.len() + 500 < target {
            body.push_str(&rec(i, &"p".repeat(200)));
            i += 1;
        }
        body.push_str(&"#".repeat(target - body.len() - 1));
        body.push('\n');
        assert_eq!(body.len(), target);
        let r = run_scenario(&format!("tail+{extra}"), &base_scenario(json!({LOG: body})));
        assert!(r.stdout.contains("D-"), "tail+{extra}: {}", r.stdout);
    }
    // exactly at the limit with a tail record we can see
    let mut body = String::new();
    let mut i = 1;
    while body.len() < 1024 * 1024 - 400 {
        body.push_str(&rec(i, &"q".repeat(100)));
        i += 1;
    }
    let pad = 1024 * 1024 - body.len() - rec_newest(9999, "last").len();
    body.push_str(&" ".repeat(pad));
    body.push_str(&rec_newest(9999, "last"));
    assert_eq!(body.len(), 1024 * 1024);
    let r = run_scenario("exactly 1MiB", &base_scenario(json!({LOG: body.clone()})));
    assert!(r.stdout.contains("D-9999"), "{}", r.stdout);
    // one more byte: the first line is dropped even if complete
    let r = run_scenario("1MiB+1", &base_scenario(json!({LOG: format!(" {body}")})));
    assert!(r.stdout.contains("D-9999"));
}

#[test]
fn big_file_tail_without_newline_and_multibyte_boundary() {
    // tail has no newline at all -> nothing
    let body = "x".repeat(2 * 1024 * 1024);
    assert_eq!(run_scenario("no newline", &base_scenario(json!({LOG: body}))).stdout, "");
    // one-line 1.5MB file with a newline right at the end of the tail
    let body = format!("{}\n{}", "y".repeat(1_500_000), rec(1, "after").trim_end());
    let r = run_scenario("newline then record", &base_scenario(json!({LOG: body})));
    assert!(r.stdout.contains("D-1"), "{}", r.stdout);
    // multi-byte chars straddling the cut: lossy decoding in the dropped first line only
    for shift in 0..4 {
        let mut body = String::new();
        body.push_str(&"é".repeat(600_000 + shift));
        body.push('\n');
        body.push_str(&rec(7, "ünï ✓ 🐘"));
        run_scenario(&format!("multibyte {shift}"), &base_scenario(json!({LOG: body})));
    }
}

#[test]
fn invalid_utf8_file_bytes() {
    let mut a = prepare(&base_scenario(json!({})));
    let mut b = prepare(&base_scenario(json!({})));
    let mut body = rec(1, "ok").into_bytes();
    body.extend_from_slice(b"{\"id\":\"D-2\",\"title\":\"bad \xff\xfe bytes \xe2\x82\",\"decision\":\"x\"}\n");
    body.extend_from_slice(b"\xc3\x28 garbage line\n");
    for s in [&mut a, &mut b] {
        write(&s.home.0.join(LOG), &body);
    }
    let r = run_setups("invalid utf8", &a, &b);
    assert!(r.stdout.contains("D-2"), "{}", r.stdout);
}

#[test]
fn large_stdin() {
    let file = json!({LOG: rec(1, "visible")});
    let mk = |n: usize| {
        let mut sc = base_scenario(file.clone());
        sc["stdin_raw"] = json!(format!("{{\"cwd\":\"{{{{ROOT}}}}/proj\",\"pad\":\"{}\"}}", "z".repeat(n)));
        sc
    };
    for n in [100_000usize, 3 * 1024 * 1024, 4 * 1024 * 1024 - 200] {
        let r = run_scenario(&format!("stdin {n}"), &mk(n));
        assert!(r.stdout.contains("D-1"), "{n}");
    }
    // over the 4M-unit cap: JS prints nothing
    let r = run_scenario("stdin 5MB valid", &mk(5 * 1024 * 1024));
    assert_eq!(r.stdout, "");
    // multi-byte padding: the cap counts UTF-16 units, not bytes (3.5M units = 7MB of UTF-8 as 2-byte chars is over the cap
    // only by bytes, not units; here 2.5M 2-byte chars = 5MB bytes, 2.5M units: still under)
    let mut sc = base_scenario(file.clone());
    sc["stdin_raw"] = json!(format!("{{\"cwd\":\"{{{{ROOT}}}}/proj\",\"pad\":\"{}\"}}", "é".repeat(2_500_000)));
    assert!(run_scenario("stdin multibyte under cap", &sc).stdout.contains("D-1"));
    // 5MB garbage with no log: both silent. (With a log, JS is silent and Rust prints: documented divergence.)
    let sc = json!({"cwd":"proj","dirs":["proj/.git"],"stdin_raw":"x".repeat(5 * 1024 * 1024)});
    assert_eq!(run_scenario("stdin 5MB garbage no log", &sc).stdout, "");
    let sc = json!({"cwd":"proj","dirs":["proj/.git"],"stdin_raw":"x".repeat(1024 * 1024)});
    assert_eq!(run_scenario("stdin 1MB garbage", &sc).stdout, "");
}

#[test]
fn utf16_truncation_splits_surrogates() {
    // The first entry is cut at a fixed UTF-16 offset; vary the prefix so some cuts land inside an emoji.
    let mut lone = 0;
    for n in 0..4 {
        let text = format!("{}{}", "a".repeat(n), "\u{1F418}".repeat(1500));
        let line = rec(1, &text);
        let r = run_scenario(&format!("emoji cut {n}"), &base_scenario(json!({LOG: line})));
        if r.stdout.contains("\\ud83d\u{2026}") {
            lone += 1;
        }
    }
    assert!(lone >= 1, "no cut landed inside a surrogate pair; adjust the prefix range");
    // same for a first learning
    for n in 0..4 {
        let text = format!("{}{}", "b".repeat(n), "\u{1F418}".repeat(1500));
        let line = format!("{{\"id\":\"L-1\",\"kind\":\"learning\",\"ts\":\"2026-01-01T00:00:00Z\",\"lesson\":\"{text}\",\"confirmed\":1}}\n");
        run_scenario(&format!("emoji learning cut {n}"), &base_scenario(json!({LOG: line})));
    }
}

#[test]
fn real_git_repo() {
    let make = || {
        let s = prepare(&json!({"cwd":"repo/pkg/deep","dirs":["repo/pkg/deep"],
            "lines":{"repo/.tonone/decisions.jsonl":[{"id":"D-1","ts":"2026-01-01T00:00:00Z","title":"git root","decision":"found by walk","why":"w"}]},
            "stdin":{"cwd":"{{ROOT}}/repo/pkg/deep"}}));
        let ok = std::process::Command::new("git").args(["init", "-q"]).current_dir(s.home.0.join("repo")).status().map(|s| s.success()).unwrap_or(false);
        (s, ok)
    };
    let ((a, ok_a), (b, ok_b)) = (make(), make());
    if !(ok_a && ok_b) {
        eprintln!("git not available; skipping real_git_repo");
        return;
    }
    // stdout + exit only: `git init` writes machine-specific files into .git, so no tree snapshot here.
    let j = exec("node", &[js().to_str().unwrap()], &a);
    let r = exec(BIN, &[HOOK], &b);
    assert_eq!(mask(&j.stdout, &a.home.0), mask(&r.stdout, &b.home.0));
    assert!(j.stdout.contains("git root"));
    assert_eq!(j.code, r.code);
}

#[test]
fn process_cwd_used_when_stdin_has_no_cwd_and_missing_cwd_dir() {
    // stdin cwd points at a deleted/nonexistent dir while the process cwd holds the log: stdin wins, so silent.
    let sc = json!({"cwd":"proj","dirs":["proj/.git"],
        "lines":{LOG:[{"id":"D-1","ts":"2026-01-01T00:00:00Z","title":"t","decision":"d","why":"w"}]},
        "stdin":{"cwd":"{{ROOT}}/gone/er"}});
    assert_eq!(run_scenario("nonexistent stdin cwd", &sc).stdout, "");
}

#[test]
fn output_shape_is_exact() {
    let sc = base_scenario(json!({LOG: rec(1, "use \\\"pg\\\"")}));
    let r = run_scenario("shape", &sc);
    assert!(r.stdout.starts_with("{\"hookSpecificOutput\":{\"hookEventName\":\"SessionStart\",\"additionalContext\":\"Project decisions recorded"), "{}", r.stdout);
    assert!(r.stdout.ends_with("\"}}\n"), "{:?}", r.stdout);
    assert_eq!(r.code, 0);
}

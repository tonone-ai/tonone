//! Parity: `tonone-hook notify` vs hooks/tonone-notify.js (Stop + Notification).
//!
//! JS reads: stdin event (hook_event_name, message, cwd, workspace.current_dir), HOME/.config/tonone/config.json
//! ({notify:{sound,soundFile}}), PATH (osascript, afplay). BEHAVIOUR CHANGE under test: JS runs them with
//! spawnSync (blocks ~2.5s); Rust spawns them detached and returns at once. stdout and exit code are identical.
//! Fake `osascript`/`afplay` on an isolated PATH log their argv atomically to $HOME/<name>.log; the Rust side
//! waits for the logs JS produced before comparing the home tree.
//!
//! Fixtures: tests/fixtures/notify/*.json =
//! { stdin | stdin_raw, files:{relpath:..}, env:{K:str|null}, absent:["afplay"], fake_extra:"shell", cwd }.
mod common;
use common::*;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn sub(s: &str, root: &Path) -> String {
    s.replace("{{ROOT}}", root.to_str().unwrap()).replace("{{PLUGIN}}", plugin_root().to_str().unwrap())
}

/// Raw snapshot: relative path -> content with only the temp root replaced (no digit masking:
/// number formatting is part of what is under test). Directories and symlinks are listed too.
fn snap(root: &Path) -> BTreeMap<String, String> {
    fn walk(dir: &Path, root: &Path, acc: &mut BTreeMap<String, String>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
            let ft = e.file_type().unwrap();
            if ft.is_symlink() {
                acc.insert(rel, format!("-> {}", fs::read_link(&p).unwrap().display()));
            } else if ft.is_dir() {
                acc.insert(format!("{rel}/"), "<dir>".into());
                walk(&p, root, acc);
            } else {
                let body = String::from_utf8_lossy(&fs::read(&p).unwrap_or_default()).into_owned();
                acc.insert(rel, body.replace(root.to_str().unwrap(), "<ROOT>"));
            }
        }
    }
    let mut acc = BTreeMap::new();
    walk(root, root, &mut acc);
    acc
}

fn write_files(home: &Path, sc: &Value) {
    for (rel, spec) in sc["files"].as_object().into_iter().flatten() {
        let p = home.join(sub(rel, home));
        if let Some(d) = p.parent() {
            fs::create_dir_all(d).unwrap();
        }
        match spec {
            Value::String(s) => fs::write(&p, sub(s, home)).unwrap(),
            Value::Object(o) => {
                if o.get("dir").and_then(Value::as_bool) == Some(true) {
                    fs::create_dir_all(&p).unwrap();
                } else if let Some(h) = o.get("hex").and_then(Value::as_str) {
                    let b: Vec<u8> = (0..h.len() / 2).map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap()).collect();
                    fs::write(&p, b).unwrap();
                } else if let Some(n) = o.get("repeat_of").and_then(Value::as_str) {
                    // {"repeat_of": "unit", "times": N, "prefix": "..", "suffix": ".."}
                    let times = o["times"].as_u64().unwrap() as usize;
                    let s = format!("{}{}{}", o["prefix"].as_str().unwrap_or(""), n.repeat(times), o["suffix"].as_str().unwrap_or(""));
                    fs::write(&p, s).unwrap();
                }
                #[cfg(unix)]
                if let Some(m) = o.get("mode").and_then(Value::as_str) {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&p, fs::Permissions::from_mode(u32::from_str_radix(m, 8).unwrap())).unwrap();
                }
            }
            _ => panic!("bad file spec for {rel}"),
        }
    }
}

fn load_fixtures(hook: &str) -> Vec<(String, Value)> {
    let dir = crate_dir().join("tests/fixtures").join(hook);
    let mut files: Vec<PathBuf> =
        fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    files
        .iter()
        .map(|f| (f.file_name().unwrap().to_string_lossy().into_owned(), serde_json::from_slice(&fs::read(f).unwrap()).unwrap()))
        .collect()
}

fn stdin_of(sc: &Value, root: &Path) -> Vec<u8> {
    match sc["stdin_raw"].as_str() {
        Some(r) => sub(r, root).into_bytes(),
        None if sc.get("stdin").is_some() => serde_json::to_string(&sc["stdin"]).unwrap().into_bytes(),
        None => Vec::new(),
    }
}

const HOOK: &str = "notify";

fn js() -> PathBuf {
    plugin_root().join("hooks/tonone-notify.js")
}

struct Setup {
    home: TempDir,
    _aux: TempDir,
    cwd: PathBuf,
    env: Vec<(String, Option<String>)>,
    stdin: Vec<u8>,
}

const FAKE: &str = r#"#!/bin/sh
{ for a in "$@"; do printf 'ARG<%s>\n' "$a"; done; echo END; } > "$HOME/@NAME@.log.tmp" && /bin/mv "$HOME/@NAME@.log.tmp" "$HOME/@NAME@.log"
@EXTRA@
"#;

fn find_node() -> PathBuf {
    std::env::var("PATH").unwrap().split(':').map(|d| Path::new(d).join("node")).find(|p| p.is_file()).expect("node on PATH")
}

fn install_fake(bin: &Path, name: &str, extra: &str) {
    use std::os::unix::fs::PermissionsExt;
    let p = bin.join(name);
    fs::write(&p, FAKE.replace("@NAME@", name).replace("@EXTRA@", extra)).unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
}

fn prepare(sc: &Value) -> Setup {
    let home = TempDir::new();
    let aux = TempDir::new();
    let root = home.0.clone();
    let cwd = home.0.join(sc["cwd"].as_str().unwrap_or("proj"));
    fs::create_dir_all(&cwd).unwrap();
    write_files(&home.0, sc);
    let bin = aux.0.join("bin");
    fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(find_node(), bin.join("node")).unwrap();
    let extra = sc["fake_extra"].as_str().unwrap_or("");
    for name in ["osascript", "afplay"] {
        if !sc["absent"].as_array().into_iter().flatten().any(|a| a == name) {
            install_fake(&bin, name, extra);
        }
    }
    let mut env: Vec<(String, Option<String>)> = vec![("PATH".into(), Some(bin.to_string_lossy().into_owned()))];
    for (k, v) in sc["env"].as_object().into_iter().flatten() {
        env.retain(|(n, _)| n != k);
        env.push((k.clone(), v.as_str().map(|s| sub(s, &root))));
    }
    let stdin = stdin_of(sc, &root);
    Setup { home, _aux: aux, cwd, env, stdin }
}

fn exec(program: &str, pre: &[&str], s: &Setup) -> Run {
    let mut c = hook_cmd(program, pre, &s.home.0);
    c.current_dir(&s.cwd);
    for (k, v) in &s.env {
        match v {
            Some(v) => c.env(k, v),
            None => c.env_remove(k),
        };
    }
    run_cmd(c, &s.stdin)
}

fn logs(home: &Path) -> Vec<String> {
    ["osascript.log", "afplay.log"].iter().filter(|n| home.join(n).exists()).map(|n| n.to_string()).collect()
}

/// JS logs synchronously; Rust spawns detached, so wait for the same log files to appear
/// (and give a negative case a grace period to prove nothing was spawned).
fn wait_for(home: &Path, want: &[String]) {
    let start = Instant::now();
    while logs(home) != want && start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(5));
    }
    if want.is_empty() {
        std::thread::sleep(Duration::from_millis(150));
    }
}

fn run_scenario(label: &str, sc: &Value) -> (Run, BTreeMap<String, String>) {
    let (a, b) = (prepare(sc), prepare(sc));
    let j = exec("node", &[js().to_str().unwrap()], &a);
    let want = logs(&a.home.0);
    let r = exec(BIN, &[HOOK], &b);
    wait_for(&b.home.0, &want);
    assert_eq!(j.stdout, r.stdout, "[{HOOK}/{label}] stdout differs");
    assert_eq!(j.code, r.code, "[{HOOK}/{label}] exit code differs");
    let (sj, sr) = (snap(&a.home.0), snap(&b.home.0));
    assert_eq!(sj, sr, "[{HOOK}/{label}] osascript/afplay argv logs or files differ");
    (r, sr)
}

#[test]
fn scenario_fixtures_parity() {
    let cases = load_fixtures(HOOK);
    assert!(cases.len() >= 100, "fixture set shrank: {}", cases.len());
    let n = 6;
    let cases = &cases;
    std::thread::scope(|s| {
        for t in 0..n {
            s.spawn(move || {
                for (label, sc) in cases.iter().skip(t).step_by(n) {
                    run_scenario(label, sc);
                }
            });
        }
    });
}

#[test]
fn fixtures_are_not_vacuous() {
    let (mut both, mut one, mut none, mut crashed) = (0, 0, 0, 0);
    for (label, sc) in load_fixtures(HOOK) {
        let (r, tree) = run_scenario(&label, &sc);
        match (tree.contains_key("osascript.log"), tree.contains_key("afplay.log")) {
            (true, true) => both += 1,
            (true, false) => one += 1,
            _ => none += 1,
        }
        if r.code == 1 {
            crashed += 1;
        }
    }
    assert!(both >= 30 && one >= 10 && none >= 10 && crashed >= 3, "both={both} one={one} none={none} crashed={crashed}");
}

/// The one deliberate behaviour change: a hanging osascript/afplay must not block the hook.
#[test]
fn does_not_wait_for_the_notifier() {
    let sc = serde_json::json!({"stdin": {"hook_event_name": "Stop", "cwd": "/a/b"}, "fake_extra": "/bin/sleep 5"});
    let s = prepare(&sc);
    let t = Instant::now();
    let r = exec(BIN, &[HOOK], &s);
    let took = t.elapsed();
    assert_eq!((r.stdout.as_str(), r.code), ("", 0));
    assert!(took < Duration::from_millis(1500), "hook blocked for {took:?}");
    wait_for(&s.home.0, &["osascript.log".to_string(), "afplay.log".to_string()]);
    let log = fs::read_to_string(s.home.0.join("osascript.log")).unwrap();
    assert!(log.contains("display notification \"Done \u{2014} your turn\" with title \"Claude Code\" subtitle \"b\""), "{log}");
}

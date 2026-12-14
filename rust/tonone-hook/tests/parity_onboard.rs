//! Parity: `tonone-hook onboard` vs hooks/tonone-onboard.js.
//!
//! JS reads: env CLAUDE_PLUGIN_ROOT (agents/, skills/, .claude-plugin/plugin.json, lib/signals/project-shape.js),
//! HOME/.config/tonone/onboarded, cwd (handed to the shape module), CLAUDECODE/GROK_* (host.js). Writes the
//! marker JSON (timestamp masked) and prints the banner. Fake plugin trees live under {{ROOT}}/plugin in
//! the fixtures, with stub project-shape modules (resolve, reject, hang past the 2s budget, print, throw...).
//!
//! Fixtures: tests/fixtures/onboard/*.json = { env:{K:str|null}, files:{relpath: str|{hex}|{dir}|{symlink}|{mode,..}}, cwd }.
//! Rust runs the shape module through a `node` child (T4 keeps project-shape in JS); the marker-exists path never does.
mod common;
use common::*;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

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
                if let Some(t) = o.get("symlink").and_then(Value::as_str) {
                    std::os::unix::fs::symlink(sub(t, home), &p).unwrap();
                } else if o.get("dir").and_then(Value::as_bool) == Some(true) {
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

const HOOK: &str = "onboard";

fn js() -> PathBuf {
    plugin_root().join("hooks/tonone-onboard.js")
}

struct Setup {
    home: TempDir,
    cwd: PathBuf,
    env: Vec<(String, Option<String>)>,
    args: Vec<String>,
    stdin: Vec<u8>,
}

fn prepare(sc: &Value) -> Setup {
    let home = TempDir::new();
    let root = home.0.clone();
    let cwd = home.0.join(sc["cwd"].as_str().unwrap_or("proj"));
    fs::create_dir_all(&cwd).unwrap();
    write_files(&home.0, sc);
    let mut env: Vec<(String, Option<String>)> = vec![
        ("CLAUDECODE".into(), Some("1".into())),
        ("CLAUDE_CODE_ENTRYPOINT".into(), None),
        ("TONONE_JEV_OFFLINE".into(), Some("1".into())),
    ];
    for (k, v) in sc["env"].as_object().into_iter().flatten() {
        env.retain(|(n, _)| n != k);
        env.push((k.clone(), v.as_str().map(|s| sub(s, &root))));
    }
    let stdin = stdin_of(sc, &root);
    let args = sc["args"].as_array().into_iter().flatten().map(|a| a.as_str().unwrap().to_string()).collect();
    Setup { home, cwd, env, args, stdin }
}

fn exec(program: &str, pre: &[&str], s: &Setup) -> Run {
    let mut a: Vec<&str> = pre.to_vec();
    a.extend(s.args.iter().map(String::as_str));
    let mut c = hook_cmd(program, &a, &s.home.0);
    c.current_dir(&s.cwd);
    for (k, v) in &s.env {
        match v {
            Some(v) => c.env(k, v),
            None => c.env_remove(k),
        };
    }
    run_cmd(c, &s.stdin)
}

fn run_scenario(label: &str, sc: &Value) -> (Run, BTreeMap<String, String>) {
    let (a, b) = (prepare(sc), prepare(sc));
    let j = exec("node", &[js().to_str().unwrap()], &a);
    let r = exec(BIN, &[HOOK], &b);
    let (js_out, rs_out) = (mask(&j.stdout, &a.home.0), mask(&r.stdout, &b.home.0));
    assert_eq!(js_out, rs_out, "[{HOOK}/{label}] stdout differs");
    assert_eq!(j.code, r.code, "[{HOOK}/{label}] exit code differs");
    let mk = |m: BTreeMap<String, String>, root: &Path| m.into_iter().map(|(k, v)| (k, mask(&v, root))).collect::<BTreeMap<_, _>>();
    let (sj, sr) = (mk(snap(&a.home.0), &a.home.0), mk(snap(&b.home.0), &b.home.0));
    assert_eq!(sj, sr, "[{HOOK}/{label}] side-effect tree differs");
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
    let (mut banner, mut shaped, mut silent, mut marker) = (0, 0, 0, 0);
    for (label, sc) in load_fixtures(HOOK) {
        let (r, tree) = run_scenario(&label, &sc);
        if r.stdout.contains("installed!") {
            banner += 1;
        }
        if r.stdout.contains("Run /tonone-onboard to confirm") {
            shaped += 1;
        }
        if r.stdout.is_empty() {
            silent += 1;
        }
        if tree.get(".config/tonone/onboarded").is_some_and(|m| m.contains("\"roster\":\"")) {
            marker += 1;
        }
    }
    assert!(banner >= 60 && shaped >= 8 && silent >= 8 && marker >= 8, "banner={banner} shaped={shaped} silent={silent} marker={marker}");
}

/// Real plugin root, real lib/signals/project-shape.js, empty cwd.
#[test]
fn real_plugin_banner_matches() {
    run_scenario("real", &serde_json::json!({}));
    run_scenario("real_unicode_cwd", &serde_json::json!({"cwd": "pro ject ü 日本"}));
}

/// The marker-exists path (every session after the first) must not start node.
#[test]
fn later_sessions_return_fast_without_node() {
    let sc = serde_json::json!({"files": {".config/tonone/onboarded": "{}"}, "env": {"PATH": "/nonexistent"}});
    let s = prepare(&sc);
    let t = std::time::Instant::now();
    let r = exec(BIN, &[HOOK], &s);
    assert_eq!((r.stdout.as_str(), r.code), ("", 0));
    assert!(t.elapsed() < std::time::Duration::from_millis(500));
}

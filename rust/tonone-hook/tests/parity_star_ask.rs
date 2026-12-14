//! Parity: `tonone-hook star_ask` vs hooks/tonone-star-ask.js.
//!
//! JS reads: stdin payload {session_id, source}; env CI, TONONE_NO_STAR_ASK, TONONE_CONFIG_DIR,
//! CLAUDECODE/CLAUDE_CODE_ENTRYPOINT/GROK_* (host.js), HOME. State file <config dir>/star-ask.json
//! is byte-compared. No network, no gh: the JS hook only prints a message.
//!
//! Fixtures: tests/fixtures/star_ask/*.json =
//! { stdin | stdin_raw, env:{K:str|null}, files:{relpath: str|{hex}|{dir}|{repeat_of,..}}, default_dirs, cwd }.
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

const HOOK: &str = "star_ask";

fn js() -> PathBuf {
    plugin_root().join("hooks/tonone-star-ask.js")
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
        ("CI".into(), None),
        ("TONONE_NO_STAR_ASK".into(), None),
        ("TONONE_CONFIG_DIR".into(), None),
    ];
    if sc["default_dirs"].as_bool().unwrap_or(true) {
        env[4].1 = Some(format!("{}/cfg", root.display()));
    }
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
    let (js_out, rs_out) = (j.stdout.replace(a.home.0.to_str().unwrap(), "<ROOT>"), r.stdout.replace(b.home.0.to_str().unwrap(), "<ROOT>"));
    assert_eq!(js_out, rs_out, "[{HOOK}/{label}] stdout differs");
    assert_eq!(j.code, r.code, "[{HOOK}/{label}] exit code differs");
    let (sj, sr) = (snap(&a.home.0), snap(&b.home.0));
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
    let (mut asked, mut wrote, mut silent) = (0, 0, 0);
    for (label, sc) in load_fixtures(HOOK) {
        let (r, tree) = run_scenario(&label, &sc);
        if r.stdout.contains("systemMessage") {
            asked += 1;
        }
        if tree.contains_key("cfg/star-ask.json") {
            wrote += 1;
        }
        if r.stdout.is_empty() {
            silent += 1;
        }
    }
    assert!(asked >= 8 && wrote >= 30 && silent >= 40, "asked={asked} wrote={wrote} silent={silent}");
}

/// Six sessions in one HOME, both implementations in lockstep: the 5th distinct startup asks, the 6th starts over.
#[test]
fn sequence_of_sessions() {
    let (a, b) = (TempDir::new(), TempDir::new());
    for i in 0..12 {
        let id = if i == 3 { "s1".to_string() } else { format!("s{i}") }; // duplicate of s1: not counted
        let src = if i == 6 { "resume" } else { "startup" };
        let stdin = format!("{{\"session_id\":\"{id}\",\"source\":\"{src}\"}}");
        let run = |prog: &str, pre: &[&str], h: &TempDir| {
            let mut c = hook_cmd(prog, pre, &h.0);
            c.env("CLAUDECODE", "1").env_remove("CI").env_remove("TONONE_NO_STAR_ASK").env("TONONE_CONFIG_DIR", h.0.join("cfg"));
            run_cmd(c, stdin.as_bytes())
        };
        let j = run("node", &[js().to_str().unwrap()], &a);
        let r = run(BIN, &[HOOK], &b);
        assert_eq!((&j.stdout, j.code), (&r.stdout, r.code), "step {i}");
        assert_eq!(snap(&a.0), snap(&b.0), "state at step {i}");
    }
}

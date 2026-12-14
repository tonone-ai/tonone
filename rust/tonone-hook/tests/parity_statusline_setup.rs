//! Parity: `tonone-hook statusline_setup` vs hooks/tonone-statusline-setup.js.
//!
//! JS reads: argv (--yes/--never), env CI, TONONE_STATUSLINE, TONONE_CONFIG_DIR, CLAUDE_CONFIG_DIR,
//! CLAUDECODE / CLAUDE_CODE_ENTRYPOINT / GROK_* (host.js), HOME (os.homedir). Writes:
//! <claude dir>/settings.json (byte-compared: key order, indent, number format) and
//! <config dir>/statusline. Everything runs in a temp HOME; the real ~/.claude is never touched.
//!
//! Fixtures: tests/fixtures/statusline_setup/*.json =
//! { args:[..], env:{K:str|null}, files:{relpath: str | {hex} | {dir} | {mode,..} | {repeat_of,times,prefix,suffix}},
//!   default_dirs (default true: CLAUDE_CONFIG_DIR={{ROOT}}/claude, TONONE_CONFIG_DIR={{ROOT}}/cfg), cwd }.
//! `{{ROOT}}` = temp HOME, `{{PLUGIN}}` = plugin root (for the "ours" command string).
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

const HOOK: &str = "statusline_setup";

fn js() -> PathBuf {
    plugin_root().join("hooks/tonone-statusline-setup.js")
}

struct Setup {
    home: TempDir,
    cwd: PathBuf,
    env: Vec<(String, Option<String>)>,
    args: Vec<String>,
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
        ("TONONE_STATUSLINE".into(), None),
        ("CLAUDE_CONFIG_DIR".into(), None),
        ("TONONE_CONFIG_DIR".into(), None),
    ];
    if sc["default_dirs"].as_bool().unwrap_or(true) {
        env[4].1 = Some(format!("{}/claude", root.display()));
        env[5].1 = Some(format!("{}/cfg", root.display()));
    }
    for (k, v) in sc["env"].as_object().into_iter().flatten() {
        env.retain(|(n, _)| n != k);
        env.push((k.clone(), v.as_str().map(|s| sub(s, &root))));
    }
    let args = sc["args"].as_array().into_iter().flatten().map(|a| a.as_str().unwrap().to_string()).collect();
    Setup { home, cwd, env, args }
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
    run_cmd(c, b"")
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
    // some scenarios must install, some must leave settings alone, some must stay silent
    let (mut installed, mut silent, mut state_only) = (0, 0, 0);
    for (label, sc) in load_fixtures(HOOK) {
        let (r, tree) = run_scenario(&label, &sc);
        let wrote_cmd = tree.get("claude/settings.json").is_some_and(|s| s.contains("tonone-statusline.js"));
        if wrote_cmd {
            installed += 1;
        }
        if r.stdout.is_empty() {
            silent += 1;
        }
        if tree.contains_key("cfg/statusline") {
            state_only += 1;
        }
    }
    assert!(installed >= 15 && silent >= 30 && state_only >= 30, "installed={installed} silent={silent} state={state_only}");
}

#[test]
fn never_replaces_existing_statusline() {
    let sc = serde_json::json!({"files": {"claude/settings.json": "{\"statusLine\":{\"type\":\"command\",\"command\":\"my-bar\"},\"z\":1}"}});
    let (r, tree) = run_scenario("foreign", &sc);
    assert_eq!(r.stdout, "");
    assert_eq!(tree["claude/settings.json"], "{\"statusLine\":{\"type\":\"command\",\"command\":\"my-bar\"},\"z\":1}");
    assert_eq!(tree["cfg/statusline"], "never\n");
}

#[test]
fn install_bytes_preserve_key_order() {
    let sc = serde_json::json!({"files": {"claude/settings.json": "{\"b\":1,\"10\":2,\"2\":3,\"a\":[1,{\"x\":null}],\"statusLine\":\"old\",\"c\":1e21}"}});
    let (r, tree) = run_scenario("order", &sc);
    assert!(r.stdout.starts_with("{\"systemMessage\":\"tonone: status bar installed"));
    let s = &tree["claude/settings.json"];
    assert!(s.starts_with("{\n  \"2\": 3,\n  \"10\": 2,\n  \"b\": 1,"), "{s}");
    assert!(s.ends_with("}\n") && s.contains("\"c\": 1e+21"), "{s}");
}

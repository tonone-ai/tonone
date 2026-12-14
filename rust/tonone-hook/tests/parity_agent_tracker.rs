//! Parity: agent_tracker (Rust) vs hooks/tonone-agent-tracker.js (oracle).
#![allow(dead_code)]
mod common;
use common::*;

const HOOK: &str = "agent_tracker";
const JS_REL: &str = "hooks/tonone-agent-tracker.js";
const MIN_FIXTURES: usize = 150;

// ---- shared runner (duplicated in the four T3 parity files; tests/common is off limits) ----
//
// Fixture format: tests/fixtures/<hook>/<name>.json is the raw stdin; optional <name>.setup.json
// describes the sandbox. Layout per side: <tmp>/home (HOME), <tmp>/<repo_dir> (repo; cwd = repo/<cwd_sub>),
// <tmp>/tmp (TMPDIR), <tmp>/outside, <tmp>/remote.git (bare, when remote=true).
// Setup keys: repo_dir, cwd_sub, git, git_identity(false), git_config{}, remote, global_gitconfig,
// files, raw_files(hex), big_files(bytes), dirs, symlinks({{OUTSIDE}}), home_files, tmp_files, files_after,
// sh[] (run in repo after files), chmod{path:mode}, mtimes{path:age_secs}, env{}, env_remove[], no_tmp_dir.
// Paths: "x" = repo-relative, "{{HOME}}/x", "{{TMP}}/x" absolute. Placeholders in contents/stdin/env/sh:
// {{HOME}} {{REPO}} {{TMP}} {{ROOT}} {{OUTSIDE}} {{REMOTE}} {{TS:<minutes>}} {{DATE:<minutes>}} {{NOW[-+ms]}}.
// `expect` (checked on the JS oracle so a case cannot pass by both sides idling):
// code (default 0), stdout (substring), stdout_empty, has{relpath:substring}, lacks[relpath], git_log(substring).
// Compared per side: stdout, exit code, every file under home/repo/tmp/outside (masked), git log/status/remote.
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

#[allow(dead_code)]
struct Out {
    stdout: String,
    code: i32,
    tree: BTreeMap<String, String>,
    git: String,
}

#[allow(dead_code)]
struct Sb {
    t: TempDir,
    home: PathBuf,
    repo: PathBuf,
    cwd: PathBuf,
    tmp: PathBuf,
    outside: PathBuf,
    remote: PathBuf,
    tz: Option<String>,
}

fn node() -> &'static str {
    static N: OnceLock<String> = OnceLock::new();
    N.get_or_init(|| {
        let o = Command::new("sh").args(["-c", "command -v node"]).output().expect("sh");
        String::from_utf8(o.stdout).unwrap().trim().to_string()
    })
}

fn js_path() -> PathBuf {
    plugin_root().join(JS_REL).canonicalize().expect("JS hook")
}

fn clean_env(c: &mut Command, sb_home: &Path, tz: Option<&str>) {
    c.env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .env("HOME", sb_home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_AUTHOR_NAME", "T")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "T")
        .env("GIT_COMMITTER_EMAIL", "t@example.com");
    if let Some(tz) = tz {
        c.env("TZ", tz);
    }
}

/// `date` formatted time at now+minutes in `tz` (None = system zone).
fn stamp(minutes: i64, tz: Option<&str>, date_only: bool) -> String {
    let secs = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs() as i64 + minutes * 60;
    let fmt = if date_only { "+%Y-%m-%d" } else { "+%Y-%m-%d %H:%M" };
    let mut c = Command::new("date");
    if cfg!(target_os = "macos") {
        c.args(["-r", &secs.to_string(), fmt]);
    } else {
        c.args(["-d", &format!("@{secs}"), fmt]);
    }
    c.env_remove("TZ");
    if let Some(tz) = tz {
        c.env("TZ", tz);
    }
    String::from_utf8(c.output().expect("date").stdout).unwrap().trim().to_string()
}

fn sub(s: &str, sb: &Sb) -> String {
    let mut s = s
        .replace("{{HOME}}", sb.home.to_str().unwrap())
        .replace("{{REPO}}", sb.repo.to_str().unwrap())
        .replace("{{TMP}}", sb.tmp.to_str().unwrap())
        .replace("{{ROOT}}", sb.t.0.to_str().unwrap())
        .replace("{{OUTSIDE}}", sb.outside.to_str().unwrap())
        .replace("{{REMOTE}}", sb.remote.to_str().unwrap());
    for (tag, date_only) in [("{{TS:", false), ("{{DATE:", true)] {
        while let Some(i) = s.find(tag) {
            let j = i + s[i..].find("}}").expect("unterminated placeholder");
            let n: i64 = s[i + tag.len()..j].parse().expect("minutes");
            s.replace_range(i..j + 2, &stamp(n, sb.tz.as_deref(), date_only));
        }
    }
    while let Some(i) = s.find("{{NOW") {
        let j = i + s[i..].find("}}").expect("unterminated placeholder");
        let off: i64 = s[i + 5..j].parse().unwrap_or(0);
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis() as i64;
        s.replace_range(i..j + 2, &(now + off).to_string());
    }
    s
}

fn git_run(dir: &Path, sb: &Sb, args: &[&str]) -> String {
    let mut c = Command::new("git");
    c.args(args).current_dir(dir).stdin(Stdio::null()).stderr(Stdio::null());
    clean_env(&mut c, &sb.home, sb.tz.as_deref());
    String::from_utf8_lossy(&c.output().expect("git").stdout).into_owned()
}

fn write_file(p: &Path, data: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

fn hex_bytes(s: &str) -> Vec<u8> {
    s.split_whitespace().map(|h| u8::from_str_radix(h, 16).unwrap()).collect()
}

fn at(sb: &Sb, key: &str) -> PathBuf {
    let k = sub(key, sb);
    if k.starts_with('/') { PathBuf::from(k) } else { sb.repo.join(k) }
}

fn build(s: &Value) -> Sb {
    let t = TempDir::new();
    let env_tz = s["env"].get("TZ").and_then(Value::as_str).map(String::from);
    let tz = if s["env_remove"].as_array().is_some_and(|a| a.iter().any(|k| k == "TZ")) { None } else { Some(env_tz.unwrap_or_else(|| "UTC".into())) };
    let sb = Sb {
        home: t.0.join("home"),
        repo: t.0.join(s["repo_dir"].as_str().unwrap_or("repo")),
        cwd: PathBuf::new(),
        tmp: t.0.join("tmp"),
        outside: t.0.join("outside"),
        remote: t.0.join("remote.git"),
        tz,
        t,
    };
    let mut sb = sb;
    for d in [&sb.home, &sb.repo, &sb.outside] {
        fs::create_dir_all(d).unwrap();
    }
    if s["no_tmp_dir"].as_bool() != Some(true) {
        fs::create_dir_all(&sb.tmp).unwrap();
    }
    if let Some(g) = s["global_gitconfig"].as_str() {
        write_file(&sb.home.join(".gitconfig"), sub(g, &sb).as_bytes());
    }
    if s["git"].as_bool() == Some(true) {
        git_run(&sb.repo, &sb, &["init", "-q"]);
        git_run(&sb.repo, &sb, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        if s["git_identity"].as_bool() != Some(false) {
            git_run(&sb.repo, &sb, &["config", "user.name", "T"]);
            git_run(&sb.repo, &sb, &["config", "user.email", "t@example.com"]);
        }
        for (k, v) in s["git_config"].as_object().into_iter().flatten() {
            git_run(&sb.repo, &sb, &["config", k, v.as_str().unwrap()]);
        }
    }
    if s["remote"].as_bool() == Some(true) {
        fs::create_dir_all(&sb.remote).unwrap();
        git_run(&sb.remote, &sb, &["init", "-q", "--bare"]);
        git_run(&sb.remote, &sb, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        let r = sb.remote.to_str().unwrap().to_string();
        git_run(&sb.repo, &sb, &["remote", "add", "origin", &r]);
    }
    let obj = |k: &str| s[k].as_object().cloned().unwrap_or_default();
    for (k, v) in obj("outside_files") {
        write_file(&sb.outside.join(k), sub(v.as_str().unwrap(), &sb).as_bytes());
    }
    for (k, v) in obj("files") {
        write_file(&at(&sb, &k), sub(v.as_str().unwrap(), &sb).as_bytes());
    }
    for (k, v) in obj("home_files") {
        write_file(&sb.home.join(k), sub(v.as_str().unwrap(), &sb).as_bytes());
    }
    for (k, v) in obj("tmp_files") {
        write_file(&sb.tmp.join(k), sub(v.as_str().unwrap(), &sb).as_bytes());
    }
    for (k, v) in obj("raw_files") {
        write_file(&at(&sb, &k), &hex_bytes(v.as_str().unwrap()));
    }
    for (k, v) in obj("big_files") {
        write_file(&at(&sb, &k), &vec![b'a'; v.as_u64().unwrap() as usize]);
    }
    for d in s["dirs"].as_array().into_iter().flatten() {
        fs::create_dir_all(at(&sb, d.as_str().unwrap())).unwrap();
    }
    for (k, v) in obj("symlinks") {
        let p = at(&sb, &k);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        symlink(sub(v.as_str().unwrap(), &sb), p).unwrap();
    }
    for step in s["sh"].as_array().into_iter().flatten() {
        let mut c = Command::new("sh");
        c.args(["-c", &sub(step.as_str().unwrap(), &sb)]).current_dir(&sb.repo).stdin(Stdio::null());
        clean_env(&mut c, &sb.home, sb.tz.as_deref());
        let o = c.output().expect("sh step");
        assert!(o.status.success(), "setup step failed: {step}\n{}", String::from_utf8_lossy(&o.stderr));
    }
    for (k, v) in obj("files_after") {
        write_file(&at(&sb, &k), sub(v.as_str().unwrap(), &sb).as_bytes());
    }
    for (k, v) in obj("chmod") {
        fs::set_permissions(at(&sb, &k), fs::Permissions::from_mode(v.as_u64().unwrap() as u32)).unwrap();
    }
    let base = SystemTime::now();
    for (k, v) in obj("mtimes") {
        let age = Duration::from_secs(v.as_u64().unwrap());
        fs::File::options().write(true).open(at(&sb, &k)).unwrap().set_modified(base - age).unwrap();
    }
    sb.cwd = match s["cwd_sub"].as_str() {
        Some(c) => {
            fs::create_dir_all(sb.repo.join(c)).unwrap();
            sb.repo.join(c)
        }
        None => sb.repo.clone(),
    };
    sb
}

fn command(js: bool, sb: &Sb, s: &Value) -> Command {
    let mut c = if js {
        let mut c = Command::new(node());
        c.arg(js_path());
        c
    } else {
        let mut c = Command::new(BIN);
        c.arg(HOOK);
        c
    };
    clean_env(&mut c, &sb.home, sb.tz.as_deref());
    c.current_dir(&sb.cwd).env("TMPDIR", &sb.tmp);
    for (k, v) in s["env"].as_object().into_iter().flatten() {
        c.env(k, sub(v.as_str().unwrap(), sb));
    }
    for k in s["env_remove"].as_array().into_iter().flatten() {
        c.env_remove(k.as_str().unwrap());
    }
    c
}

/// "YYYY-MM-DD HH:MM" -> <TS>
fn mask_dt(s: &str) -> String {
    let b = s.as_bytes();
    let pat = b"dddd-dd-dd dd:dd";
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        let hit = i + 16 <= b.len() && !(i > 0 && b[i - 1].is_ascii_digit()) && b[i..i + 16].iter().zip(pat).all(|(c, p)| if *p == b'd' { c.is_ascii_digit() } else { c == p });
        if hit {
            out.push_str("<TS>");
            i += 16;
        } else {
            let ch = s[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn norm_name(rel: &str) -> String {
    match rel.rfind(".tmp.") {
        Some(i) if !rel[i + 5..].is_empty() && rel[i + 5..].bytes().all(|b| b.is_ascii_digit()) => format!("{}.tmp.<PID>", &rel[..i]),
        _ => rel.to_string(),
    }
}

fn snap(root: &Path, dir: &Path, acc: &mut BTreeMap<String, String>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.file_name().unwrap() == ".git" {
            continue;
        }
        let rel = norm_name(&p.strip_prefix(root).unwrap().to_string_lossy());
        let ft = fs::symlink_metadata(&p).unwrap().file_type();
        if ft.is_symlink() {
            let t = fs::read_link(&p).unwrap();
            acc.insert(rel, format!("-> {}", mask(&t.to_string_lossy(), root)));
        } else if ft.is_dir() {
            acc.insert(format!("{rel}/"), String::new());
            snap(root, &p, acc);
        } else {
            let body = String::from_utf8_lossy(&fs::read(&p).unwrap_or_default()).into_owned();
            acc.insert(rel, mask(&mask_dt(&body), root));
        }
    }
}

fn finish(sb: &Sb, r: Run) -> Out {
    let mut tree = BTreeMap::new();
    for d in [&sb.home, &sb.repo, &sb.tmp, &sb.outside] {
        if d.exists() {
            tree.insert(format!("{}/", d.strip_prefix(&sb.t.0).unwrap().display()), String::new());
            snap(&sb.t.0, d, &mut tree);
        }
    }
    let mut git = String::new();
    if sb.repo.join(".git").exists() {
        let rb = ["rebase-merge", "rebase-apply"].iter().any(|d| sb.repo.join(".git").join(d).exists());
        git = format!(
            "log={:?}|status={:?}|head={:?}|rebasing={rb}",
            git_run(&sb.repo, sb, &["log", "--format=%s"]),
            git_run(&sb.repo, sb, &["status", "--porcelain"]),
            git_run(&sb.repo, sb, &["symbolic-ref", "-q", "HEAD"]),
        );
    }
    if sb.remote.exists() {
        git.push_str(&format!("|remote={:?}", git_run(&sb.remote, sb, &["log", "--all", "--format=%s"])));
    }
    Out { stdout: mask_dt(&mask(&r.stdout, &sb.t.0)), code: r.code, tree, git }
}

fn stdin_for(raw: &[u8], sb: &Sb) -> Vec<u8> {
    match std::str::from_utf8(raw) {
        Ok(t) if t.contains("{{") => sub(t, sb).into_bytes(),
        _ => raw.to_vec(),
    }
}

fn run_side(js: bool, stdin: &[u8], s: &Value) -> Out {
    let sb = build(s);
    let r = run_cmd(command(js, &sb, s), &stdin_for(stdin, &sb));
    finish(&sb, r)
}

/// None = parity; Some(description) = mismatch. Also returns the JS side for expectation checks.
fn compare(label: &str, stdin: &[u8], setup: &Value) -> (Option<String>, Out) {
    let (j, r) = (run_side(true, stdin, setup), run_side(false, stdin, setup));
    let mut diffs = Vec::new();
    if j.stdout != r.stdout {
        diffs.push(format!("stdout\n  js:   {:?}\n  rust: {:?}", j.stdout, r.stdout));
    }
    if j.code != r.code {
        diffs.push(format!("exit code js={} rust={}", j.code, r.code));
    }
    if j.tree != r.tree {
        let keys: std::collections::BTreeSet<_> = j.tree.keys().chain(r.tree.keys()).collect();
        for k in keys {
            if j.tree.get(k) != r.tree.get(k) {
                diffs.push(format!("tree {k}\n  js:   {:?}\n  rust: {:?}", j.tree.get(k).map(|v| clip(v)), r.tree.get(k).map(|v| clip(v))));
            }
        }
    }
    if j.git != r.git {
        diffs.push(format!("git state\n  js:   {:?}\n  rust: {:?}", j.git, r.git));
    }
    let d = (!diffs.is_empty()).then(|| format!("[{HOOK}/{label}]\n{}", diffs.join("\n")));
    (d, j)
}

fn clip(s: &str) -> String {
    if s.len() > 600 { format!("{}...({} bytes)", &s[..s.char_indices().map(|c| c.0).take_while(|i| *i <= 600).last().unwrap_or(0)], s.len()) } else { s.to_string() }
}

fn assert_case(label: &str, stdin: &[u8], setup: &Value) -> Out {
    let (d, j) = compare(label, stdin, setup);
    if let Some(d) = d {
        panic!("{d}");
    }
    j
}

/// Oracle expectations from setup.expect, applied to the JS run.
fn check_expect(label: &str, j: &Out, setup: &Value) -> Vec<String> {
    let e = &setup["expect"];
    let mut bad = Vec::new();
    let want = e["code"].as_i64().unwrap_or(0) as i32;
    if j.code != want {
        bad.push(format!("[{label}] JS exit {} expected {want}", j.code));
    }
    if let Some(s) = e["stdout"].as_str()
        && !j.stdout.contains(s)
    {
        bad.push(format!("[{label}] JS stdout lacks {s:?}: {:?}", j.stdout));
    }
    if e["stdout_empty"].as_bool() == Some(true) && !j.stdout.is_empty() {
        bad.push(format!("[{label}] JS stdout should be empty: {:?}", j.stdout));
    }
    for (k, v) in e["has"].as_object().into_iter().flatten() {
        match j.tree.get(k) {
            None => bad.push(format!("[{label}] JS tree lacks {k}; has {:?}", j.tree.keys().collect::<Vec<_>>())),
            Some(t) if !t.contains(v.as_str().unwrap()) => bad.push(format!("[{label}] JS {k} lacks {v}: {:?}", clip(t))),
            _ => {}
        }
    }
    for k in e["lacks"].as_array().into_iter().flatten() {
        if j.tree.contains_key(k.as_str().unwrap()) {
            bad.push(format!("[{label}] JS tree should lack {k}"));
        }
    }
    if let Some(g) = e["git_log"].as_str()
        && !j.git.contains(g)
    {
        bad.push(format!("[{label}] JS git state lacks {g:?}: {:?}", j.git));
    }
    bad
}

/// Every fixture (skipping names with a prefix in `skip`). Returns (name, JS outcome).
fn run_fixtures(skip: &[&str]) -> Vec<(String, Out)> {
    let dir = crate_dir().join("tests/fixtures").join(HOOK);
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap_or_else(|_| panic!("no fixtures dir {}", dir.display()))
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json") && !p.to_string_lossy().ends_with(".setup.json"))
        .collect();
    files.sort();
    assert!(files.len() >= MIN_FIXTURES, "fixture set went missing ({} files)", files.len());
    let (mut fails, mut outs) = (Vec::new(), Vec::new());
    for f in files {
        let name = f.file_stem().unwrap().to_string_lossy().into_owned();
        if skip.iter().any(|p| name.starts_with(p)) {
            continue;
        }
        let setup: Value = match fs::read_to_string(f.with_extension("setup.json")) {
            Ok(t) => serde_json::from_str(&t).unwrap_or_else(|e| panic!("{name}.setup.json: {e}")),
            Err(_) => Value::Null,
        };
        let (d, j) = compare(&name, &fs::read(&f).unwrap(), &setup);
        fails.extend(d);
        fails.extend(check_expect(&name, &j, &setup));
        outs.push((name, j));
    }
    assert!(fails.is_empty(), "{} problem(s):\n{}", fails.len(), fails.join("\n\n"));
    outs
}

fn setup_of(name: &str) -> (Vec<u8>, Value) {
    let d = crate_dir().join("tests/fixtures").join(HOOK);
    let stdin = fs::read(d.join(format!("{name}.json"))).unwrap();
    let setup = serde_json::from_str(&fs::read_to_string(d.join(format!("{name}.setup.json"))).unwrap()).unwrap();
    (stdin, setup)
}

impl Drop for Sb {
    fn drop(&mut self) {
        // tests chmod dirs read-only; make everything removable so TempDir cleanup works
        fn open(p: &Path) {
            let Ok(m) = fs::symlink_metadata(p) else { return };
            if m.is_dir() {
                let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o755));
                if let Ok(rd) = fs::read_dir(p) {
                    rd.flatten().for_each(|e| open(&e.path()));
                }
            }
        }
        open(&self.t.0);
    }
}

/// Several runs in one sandbox, in order; Out of the last run + the tree after all of them.
fn run_seq(js: bool, stdins: &[Vec<u8>], s: &Value) -> Out {
    let sb = build(s);
    let mut last = Run { stdout: String::new(), code: 0 };
    for i in stdins {
        last = run_cmd(command(js, &sb, s), &stdin_for(i, &sb));
    }
    finish(&sb, last)
}

/// Spawn all runs at once (threads) against one sandbox.
fn run_concurrent(js: bool, stdins: &[Vec<u8>], s: &Value) -> (Sb, Vec<Run>) {
    let sb = build(s);
    let handles: Vec<_> = stdins
        .iter()
        .map(|i| {
            let (cmd, input) = (command(js, &sb, s), stdin_for(i, &sb));
            std::thread::spawn(move || run_cmd(cmd, &input))
        })
        .collect();
    let runs = handles.into_iter().map(|h| h.join().unwrap()).collect();
    (sb, runs)
}

fn compare_seq(label: &str, stdins: &[Vec<u8>], s: &Value) -> Out {
    let (j, r) = (run_seq(true, stdins, s), run_seq(false, stdins, s));
    assert_eq!(j.stdout, r.stdout, "[{HOOK}/{label}] stdout");
    assert_eq!(j.code, r.code, "[{HOOK}/{label}] code");
    assert_eq!(j.tree, r.tree, "[{HOOK}/{label}] tree");
    assert_eq!(j.git, r.git, "[{HOOK}/{label}] git");
    j
}

// ---- tests ----

fn ev(v: Value) -> Vec<u8> {
    v.to_string().into_bytes()
}

#[test]
fn fixtures_parity() {
    let outs = run_fixtures(&[]);
    assert!(outs.iter().all(|(_, o)| o.stdout.is_empty()), "agent tracker never prints");
    assert!(outs.iter().all(|(_, o)| o.code == 0), "agent tracker always exits 0");
}

#[test]
fn start_start_complete_sequence() {
    let seq = vec![
        ev(serde_json::json!({"session_id": "s1", "tool_input": {"description": "one", "model": "opus"}, "tool_output": {"agentId": "a1"}})),
        ev(serde_json::json!({"session_id": "s1", "tool_input": {"prompt": "two two two"}, "tool_output": {"agentId": "a2"}})),
        ev(serde_json::json!({"session_id": "s1", "tool_input": {"description": "one"}, "tool_output": {"agentId": "a1", "output": "done"}})),
        ev(serde_json::json!({"session_id": "s1", "tool_input": {"prompt": "two two two"}})),
        ev(serde_json::json!({"session_id": "s1", "tool_input": {"description": "never started"}})),
    ];
    let o = compare_seq("seq", &seq, &serde_json::json!({}));
    let t = &o.tree["tmp/tonone-agents-s1.json"];
    assert_eq!(t.matches("\"finished\":<NUM>").count(), 2, "{t}");
    assert!(!o.tree.keys().any(|k| k.contains(".tmp.")), "no temp files left: {:?}", o.tree.keys());
}

#[test]
fn sessions_are_separate_files() {
    let seq = vec![
        ev(serde_json::json!({"session_id": "s1", "tool_input": {"description": "x"}, "tool_output": {"agentId": "a"}})),
        ev(serde_json::json!({"session_id": "s2", "tool_input": {"description": "y"}, "tool_output": {"agentId": "b"}})),
    ];
    let o = compare_seq("two", &seq, &serde_json::json!({}));
    assert!(o.tree.contains_key("tmp/tonone-agents-s1.json") && o.tree.contains_key("tmp/tonone-agents-s2.json"));
}

#[test]
fn default_tmpdir_is_slash_tmp() {
    // no TMPDIR/TMP/TEMP: both write to /tmp. Unique ids per side, compared after normalising the id.
    let tag = format!("{}-{}", std::process::id(), SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos());
    let mut texts = Vec::new();
    for (js, who) in [(true, "js"), (false, "rs")] {
        let id = format!("parity-{who}-{tag}");
        let path = PathBuf::from(format!("/tmp/tonone-agents-{id}.json"));
        let _ = fs::remove_file(&path);
        let setup = serde_json::json!({});
        let sb = build(&setup);
        let mut c = command(js, &sb, &setup);
        c.env_remove("TMPDIR");
        let r = run_cmd(c, &ev(serde_json::json!({"session_id": id, "tool_input": {"description": "d"}, "tool_output": {"agentId": "a1"}})));
        assert_eq!(r.code, 0);
        let t = fs::read_to_string(&path).expect("state written to /tmp");
        let _ = fs::remove_file(&path);
        texts.push(mask(&t, &sb.t.0));
    }
    assert_eq!(texts[0], texts[1]);
    assert!(texts[0].contains("\"id\":\"a1\""));
}

#[test]
fn concurrent_runs_leave_valid_json() {
    let stdins: Vec<Vec<u8>> = (0..12)
        .map(|i| ev(serde_json::json!({"session_id": "s1", "tool_input": {"description": format!("d{i}")}, "tool_output": {"agentId": format!("a{i}")}})))
        .collect();
    let (sb, runs) = run_concurrent(false, &stdins, &serde_json::json!({}));
    assert!(runs.iter().all(|r| r.code == 0 && r.stdout.is_empty()));
    let v: Value = serde_json::from_str(&fs::read_to_string(sb.tmp.join("tonone-agents-s1.json")).unwrap()).expect("valid json after races");
    let n = v["agents"].as_array().unwrap().len();
    assert!((1..=12).contains(&n), "{n}");
    let left: Vec<_> = fs::read_dir(&sb.tmp).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left.len(), 1, "temp files left: {left:?}");
}

#[test]
fn known_divergence_number_out_of_range_in_stdin() {
    // JS parses 1e999 as Infinity (session "Infinity"); serde_json rejects the whole event (event.rs, shared).
    let input = br#"{"session_id":1e999,"tool_input":{"description":"d"},"tool_output":{"agentId":"a"}}"#;
    let j = run_side(true, input, &serde_json::json!({}));
    let r = run_side(false, input, &serde_json::json!({}));
    assert!(j.tree.contains_key("tmp/tonone-agents-Infinity.json"), "{:?}", j.tree.keys());
    assert!(!r.tree.contains_key("tmp/tonone-agents-Infinity.json"), "if this starts passing, drop the divergence note");
    assert_eq!((j.code, r.code), (0, 0));
}

#[test]
fn known_divergence_object_key_order_from_stdin() {
    // nested objects from stdin lose insertion order in Rust (serde_json Map is sorted); documented shortcut.
    let input = br#"{"session_id":"s1","tool_input":{"description":"d"},"tool_output":{"agentId":{"b":1,"a":2}}}"#;
    let j = run_side(true, input, &serde_json::json!({}));
    let r = run_side(false, input, &serde_json::json!({}));
    assert!(j.tree["tmp/tonone-agents-s1.json"].contains(r#""id":{"b":1,"a":2}"#));
    assert!(r.tree["tmp/tonone-agents-s1.json"].contains(r#""id":{"a":2,"b":1}"#));
}

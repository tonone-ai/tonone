//! Parity: elephant_autorecord (Rust) vs elephant/hooks/elephant-autorecord.js (oracle).
mod common;
use common::*;

const HOOK: &str = "elephant_autorecord";
const JS_FILE: &str = "elephant-autorecord.js";
const COMPARE_STDERR: bool = false;

// ---- shared runner (duplicated in the three elephant parity files; tests/common is off limits) ----
//
// Fixture format: tests/fixtures/<hook>/<name>.json is the raw stdin; an optional
// <name>.setup.json describes the sandbox. Keys: repo_dir, git, email, name, global_gitconfig,
// files, raw_files (hex), big_files (bytes), dirs, symlinks (@OUTSIDE = dir outside the repo),
// outside_files, chmod, stage, lock{path,age_secs} (@HOME/ prefix), env, env_remove, empty_path,
// home_trailing_slash, home_files.
// JS oracle and Rust binary each get a fresh temp tree: <tmp>/home (HOME) and <tmp>/<repo_dir> (cwd).
// Compared: stdout, exit code, every file under the tree (except .git, masked) and the git index state.
use serde_json::Value;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime};

struct Out {
    stdout: String,
    stderr: String,
    code: i32,
    tree: BTreeMap<String, String>,
    git: String,
}

fn node() -> &'static str {
    static N: OnceLock<String> = OnceLock::new();
    N.get_or_init(|| {
        let o = Command::new("sh").args(["-c", "command -v node"]).output().expect("sh");
        String::from_utf8(o.stdout).unwrap().trim().to_string()
    })
}

fn js_path() -> PathBuf {
    plugin_root().join("../elephant/hooks").join(JS_FILE).canonicalize().expect("elephant JS hook")
}

fn run_full(mut cmd: Command, stdin: &[u8], timeout: Duration) -> (String, String, i32) {
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("spawn");
    let mut sin = child.stdin.take().unwrap();
    let data = stdin.to_vec();
    let w = std::thread::spawn(move || {
        let _ = sin.write_all(&data);
    });
    let (mut so, mut se) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let ro = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = so.read_to_end(&mut b);
        b
    });
    let re = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = se.read_to_end(&mut b);
        b
    });
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            panic!("hook timed out after {timeout:?}");
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    let _ = w.join();
    let (o, e) = (ro.join().unwrap(), re.join().unwrap());
    (String::from_utf8_lossy(&o).into_owned(), String::from_utf8_lossy(&e).into_owned(), status.code().unwrap_or(-1))
}

fn git(repo: &Path, home: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .args(args)
        .current_dir(repo)
        .env("HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .expect("git");
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn write(p: &Path, data: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

fn hex_bytes(s: &str) -> Vec<u8> {
    s.split_whitespace().map(|h| u8::from_str_radix(h, 16).unwrap()).collect()
}

/// "YYYY-MM-DD HH:MM" (local, what autorecord writes) -> <TS>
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

fn snap(root: &Path, dir: &Path, acc: &mut BTreeMap<String, String>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.file_name().unwrap() == ".git" {
            continue;
        }
        let rel = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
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

fn run_side(js: bool, stdin: &[u8], s: &Value) -> Out {
    let t = TempDir::new();
    let home = t.0.join("home");
    let repo = t.0.join(s["repo_dir"].as_str().unwrap_or("repo"));
    let outside = t.0.join("outside");
    for d in [&home, &repo, &outside] {
        fs::create_dir_all(d).unwrap();
    }
    if let Some(g) = s["global_gitconfig"].as_str() {
        write(&home.join(".gitconfig"), g.as_bytes());
    }
    let is_git = s["git"].as_bool().unwrap_or(false);
    if is_git {
        git(&repo, &home, &["init", "-q"]);
        for (key, cfg) in [("email", "user.email"), ("name", "user.name")] {
            if let Some(v) = s[key].as_str() {
                git(&repo, &home, &["config", cfg, v]);
            }
        }
    }
    let obj = |k: &str| s[k].as_object().cloned().unwrap_or_default();
    for (k, v) in obj("outside_files") {
        write(&outside.join(k), v.as_str().unwrap().as_bytes());
    }
    for (k, v) in obj("files") {
        write(&repo.join(k), v.as_str().unwrap().as_bytes());
    }
    for (k, v) in obj("home_files") {
        write(&home.join(k), v.as_str().unwrap().as_bytes());
    }
    for (k, v) in obj("raw_files") {
        write(&repo.join(k), &hex_bytes(v.as_str().unwrap()));
    }
    for (k, v) in obj("big_files") {
        write(&repo.join(k), &vec![b'a'; v.as_u64().unwrap() as usize]);
    }
    for d in s["dirs"].as_array().into_iter().flatten() {
        fs::create_dir_all(repo.join(d.as_str().unwrap())).unwrap();
    }
    for (k, v) in obj("symlinks") {
        let target = v.as_str().unwrap().replace("@OUTSIDE", outside.to_str().unwrap());
        symlink(target, repo.join(k)).unwrap();
    }
    for (k, v) in obj("chmod") {
        fs::set_permissions(repo.join(k), fs::Permissions::from_mode(v.as_u64().unwrap() as u32)).unwrap();
    }
    for f in s["stage"].as_array().into_iter().flatten() {
        git(&repo, &home, &["add", "--", f.as_str().unwrap()]);
    }
    if let Some(l) = s.get("lock") {
        let p = l["path"].as_str().unwrap();
        let p = match p.strip_prefix("@HOME/") {
            Some(r) => home.join(r),
            None => repo.join(p),
        };
        write(&p, b"");
        let age = Duration::from_secs(l["age_secs"].as_u64().unwrap());
        fs::File::options().write(true).open(&p).unwrap().set_modified(SystemTime::now() - age).unwrap();
    }

    let (prog, args): (String, Vec<String>) = if js {
        (node().to_string(), vec![js_path().to_string_lossy().into_owned()])
    } else {
        (BIN.to_string(), vec![HOOK.to_string()])
    };
    let argv: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut cmd = hook_cmd(&prog, &argv, &home);
    cmd.current_dir(&repo).env("GIT_CONFIG_NOSYSTEM", "1").env("USER", "tester").env_remove("XDG_CONFIG_HOME");
    if s["home_trailing_slash"].as_bool() == Some(true) {
        let mut h: OsString = home.clone().into_os_string();
        h.push("/");
        cmd.env("HOME", h);
    }
    for (k, v) in obj("env") {
        cmd.env(k, v.as_str().unwrap());
    }
    for k in s["env_remove"].as_array().into_iter().flatten() {
        cmd.env_remove(k.as_str().unwrap());
    }
    if s["empty_path"].as_bool() == Some(true) {
        let empty = t.0.join("emptybin");
        fs::create_dir_all(&empty).unwrap();
        cmd.env("PATH", empty);
    }
    let (stdout, stderr, code) = run_full(cmd, stdin, Duration::from_secs(30));

    let mut tree = BTreeMap::new();
    snap(&t.0, &t.0, &mut tree);
    let git_state = if repo.join(".git").exists() {
        format!("{}|{}", git(&repo, &home, &["diff", "--cached", "--name-only"]), git(&repo, &home, &["status", "--porcelain"]))
    } else {
        String::new()
    };
    Out { stdout: mask(&stdout, &t.0), stderr: mask(&stderr, &t.0), code, tree, git: git_state }
}

/// None = parity; Some(description) = mismatch. Returns the JS side for outcome assertions.
fn compare(label: &str, stdin: &[u8], setup: &Value) -> (Option<String>, Out) {
    let (j, r) = (run_side(true, stdin, setup), run_side(false, stdin, setup));
    let mut diffs = Vec::new();
    if j.stdout != r.stdout {
        diffs.push(format!("stdout\n  js:   {:?}\n  rust: {:?}", j.stdout, r.stdout));
    }
    if j.code != r.code {
        diffs.push(format!("exit code js={} rust={}", j.code, r.code));
    }
    if COMPARE_STDERR && j.stderr != r.stderr {
        diffs.push(format!("stderr\n  js:   {:?}\n  rust: {:?}", j.stderr, r.stderr));
    }
    if j.tree != r.tree {
        diffs.push(format!("tree\n  js:   {:?}\n  rust: {:?}", j.tree, r.tree));
    }
    if j.git != r.git {
        diffs.push(format!("git state\n  js:   {:?}\n  rust: {:?}", j.git, r.git));
    }
    let d = (!diffs.is_empty()).then(|| format!("[{HOOK}/{label}]\n{}", diffs.join("\n")));
    (d, j)
}

fn assert_case(label: &str, stdin: &[u8], setup: &Value) -> Out {
    let (d, j) = compare(label, stdin, setup);
    if let Some(d) = d {
        panic!("{d}");
    }
    j
}

/// Every fixture except those whose name starts with a SKIP prefix. Returns (name, JS outcome).
fn run_fixtures(skip_prefixes: &[&str]) -> Vec<(String, Out)> {
    let dir = crate_dir().join("tests/fixtures").join(HOOK);
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap_or_else(|_| panic!("no fixtures dir {}", dir.display()))
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json") && !p.to_string_lossy().ends_with(".setup.json"))
        .collect();
    files.sort();
    assert!(files.len() > 20, "fixture set went missing");
    let (mut fails, mut outs) = (Vec::new(), Vec::new());
    for f in files {
        let name = f.file_stem().unwrap().to_string_lossy().into_owned();
        if skip_prefixes.iter().any(|p| name.starts_with(p)) {
            continue;
        }
        let setup: Value = match fs::read_to_string(f.with_extension("setup.json")) {
            Ok(t) => serde_json::from_str(&t).unwrap(),
            Err(_) => Value::Null,
        };
        let (d, j) = compare(&name, &fs::read(&f).unwrap(), &setup);
        fails.extend(d);
        outs.push((name, j));
    }
    assert!(fails.is_empty(), "{} fixture(s) differ:\n{}", fails.len(), fails.join("\n\n"));
    outs
}

fn outcome<'a>(outs: &'a [(String, Out)], name: &str) -> &'a Out {
    &outs.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no fixture {name}")).1
}

fn msg_event(m: &str) -> Vec<u8> {
    serde_json::json!({"tool_input": {"command": format!("git commit -m \"{m}\"")}}).to_string().into_bytes()
}

#[test]
fn fixtures_parity() {
    let outs = run_fixtures(&["fresh_lock"]);
    let wrote = |n: &str| outcome(&outs, n).tree.get("repo/ELEPHANT.md").is_some_and(|t| t.contains(" : ")) || outcome(&outs, n).tree.keys().any(|k| k.ends_with("ELEPHANT.md") && outcome(&outs, n).tree[k].contains("<TS> : "));
    let mut bad: Vec<String> = Vec::new();
    // the oracle must actually exercise each branch (not both silently idle)
    for n in ["inline_basic", "inline_input_shape_pre", "inline_single_quotes", "inline_apostrophe_truncates_quirk", "inline_second_occurrence", "heredoc_claude_style", "heredoc_eof_terminated",
              "heredoc_unquoted_marker", "heredoc_half_quoted", "pathspec_chained_after_and", "important_feat_bang", "important_breaking_change_body",
              "caveman_fillers", "caveman_len_101", "caveman_emoji_at_boundary_lone_surrogate", "local_existing_header_current", "local_missing_trailing_newline", "local_header_stale_text", "local_header_duplicated",
              "local_no_header_body_only", "local_empty_file", "legacy_migrate", "author_name_only", "author_global_gitconfig", "repo_dir_unicode_spaces", "stale_lock_removed", "gitignored_elephant_md",
              "not_a_git_repo", "tool_input_empty_falls_to_input", "heredoc_crlf", "home_empty_string"] {
        if !wrote(n) {
            bad.push(format!("{n}: JS should write a memory line"));
        }
    }
    for n in ["inline_am_combined_pathspec_quirk", "inline_amend_not_matched", "inline_a_then_m", "pathspec_unknown_flag_value", "pathspec_dashdash", "pathspec_before_m", "noise_merge_pr", "noise_v_semver", "noise_bump_version", "noise_release_semver",
              "no_git_commit_text", "empty_stdin", "malformed_with_text", "inline_empty_msg", "inline_whitespace_only_msg", "heredoc_empty_message", "inline_no_closing_quote", "cmd_zero_falsy_with_text",
              "raw_has_git_commit_but_cmd_empty", "top_level_string", "top_level_array", "empty_object"] {
        if wrote(n) {
            bad.push(format!("{n}: JS should not write"));
        }
    }
    let o = outcome(&outs, "inline_basic");
    if o.git.split('|').next().unwrap() != "ELEPHANT.md\n" {
        bad.push("autorecord stages ELEPHANT.md".into());
    }
    if outcome(&outs, "gitignored_elephant_md").git.starts_with("ELEPHANT.md") {
        bad.push("gitignored file is not staged".into());
    }
    for n in ["cmd_number_with_gitcommit_text_crash", "cmd_array_crash", "cmd_object_crash", "local_is_directory_crash", "global_is_dir_crash_after_local", "global_parent_is_file_crash_after_local"] {
        if outcome(&outs, n).code != 1 {
            bad.push(format!("{n}: JS crash is exit 1"));
        }
    }
    assert!(bad.is_empty(), "oracle expectations: {bad:#?}");
    assert!(outcome(&outs, "global_is_dir_crash_after_local").tree["repo/ELEPHANT.md"].contains("feat: gd"), "local entry is written before the global crash");
    assert!(outs.iter().all(|(_, o)| o.stdout.is_empty()), "autorecord never prints to stdout");
}

#[test]
fn fresh_lock_waits_then_writes_unlocked() {
    // live (non-stale) lock: 20 retries of 50-150ms, then writes without the lock; lock file is left alone
    let setup: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(crate_dir().join("tests/fixtures/elephant_autorecord/fresh_lock_waits_then_writes_unlocked.setup.json")).unwrap()).unwrap();
    let stdin = std::fs::read(crate_dir().join("tests/fixtures/elephant_autorecord/fresh_lock_waits_then_writes_unlocked.json")).unwrap();
    let o = assert_case("fresh_lock", &stdin, &setup);
    assert!(o.tree.contains_key("repo/ELEPHANT.md.lock"), "foreign lock must survive");
    assert!(o.tree["repo/ELEPHANT.md"].contains("feat: fresh lock"));
}

#[test]
fn large_stdin_no_deadlock() {
    let setup = serde_json::json!({"git": true, "email": "dev@example.com"});
    let big = |pre: &str, post: &str| format!("{{\"tool_input\":{{\"command\":\"{pre}{}{post}\"}}}}", "x".repeat(1_000_000)).into_bytes();
    let heredoc_body = "line\\n".repeat(200_000);
    let heredoc = format!("{{\"tool_input\":{{\"command\":\"git commit -m \\\"$(cat <<'EOF'\\nfeat: big heredoc\\n{heredoc_body}\\nCo-Authored-By: X\\nEOF\\n)\\\"\"}}}}").into_bytes();
    let cases = [
        ("tail", big("echo ", " && git commit -m \\\"feat: big tail\\\"")),
        ("head", big("git commit -m \\\"feat: big head\\\" && echo ", "")),
        ("none", big("echo ", "")),
        ("junk4mb", vec![b'x'; 4 << 20]),
        ("big_msg", big("git commit -m \\\"", "\\\"")),
        ("heredoc_1mb", heredoc),
    ];
    for (l, d) in cases {
        let o = assert_case(l, &d, &setup);
        if matches!(l, "tail" | "head" | "heredoc_1mb") {
            assert!(o.tree["repo/ELEPHANT.md"].contains("feat: big"), "{l}: should record");
        }
    }
}

#[test]
fn dedup_across_runs_same_tree() {
    // run the Rust binary twice in one sandbox: second commit with the same subject adds nothing
    let t = TempDir::new();
    let (home, repo) = (t.0.join("home"), t.0.join("repo"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&repo).unwrap();
    let run = || {
        let mut c = hook_cmd(BIN, &[HOOK], &home);
        c.current_dir(&repo).env("GIT_CONFIG_NOSYSTEM", "1").env("USER", "tester");
        run_full(c, &msg_event("feat: twice"), Duration::from_secs(30));
    };
    run();
    let first = std::fs::read_to_string(repo.join("ELEPHANT.md")).unwrap();
    run();
    assert_eq!(first, std::fs::read_to_string(repo.join("ELEPHANT.md")).unwrap());
    assert_eq!(first.matches("feat: twice").count(), 1);
    assert!(first.ends_with(" — @tester\n"));
}

#[test]
fn timestamp_is_local_time() {
    let date = || {
        let o = Command::new("date").arg("+%Y-%m-%d %H:%M").output().unwrap();
        String::from_utf8(o.stdout).unwrap().trim().to_string()
    };
    for tz in ["UTC", "America/New_York", "Asia/Kolkata", "Pacific/Auckland"] {
        let t = TempDir::new();
        let (home, repo) = (t.0.join("home"), t.0.join("repo"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&repo).unwrap();
        let mut c = hook_cmd(BIN, &[HOOK], &home);
        c.current_dir(&repo).env("TZ", tz).env("USER", "tester");
        let before = Command::new("date").env("TZ", tz).arg("+%Y-%m-%d %H:%M").output().unwrap();
        let _ = date;
        run_full(c, &msg_event("feat: tz"), Duration::from_secs(30));
        let after = Command::new("date").env("TZ", tz).arg("+%Y-%m-%d %H:%M").output().unwrap();
        let (b, a) = (String::from_utf8(before.stdout).unwrap().trim().to_string(), String::from_utf8(after.stdout).unwrap().trim().to_string());
        let body = std::fs::read_to_string(repo.join("ELEPHANT.md")).unwrap();
        let line = body.lines().find(|l| l.contains("feat: tz")).unwrap();
        let ts = &line[..16];
        assert!(ts == b || ts == a, "{tz}: {ts} not in [{b}, {a}]");
    }
}

#[test]
fn matching_tz_between_js_and_rust() {
    // same TZ for both implementations: unmasked timestamp lines agree up to the minute
    for tz in ["Asia/Kolkata", "America/St_Johns"] {
        let setup = serde_json::json!({"git": true, "email": "a@b.c", "env": {"TZ": tz}});
        assert_case(tz, &msg_event("feat: tz parity"), &setup);
    }
}

#[test]
fn concurrent_runs_do_not_lose_entries() {
    // JS design goal: O_EXCL advisory lock serializes concurrent sessions
    let t = TempDir::new();
    let (home, repo) = (t.0.join("home"), t.0.join("repo"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&repo).unwrap();
    let hs: Vec<_> = (0..6)
        .map(|i| {
            let (home, repo) = (home.clone(), repo.clone());
            std::thread::spawn(move || {
                let mut c = hook_cmd(BIN, &[HOOK], &home);
                c.current_dir(&repo).env("GIT_CONFIG_NOSYSTEM", "1").env("USER", "tester");
                run_full(c, &msg_event(&format!("feat: concurrent {i}")), Duration::from_secs(45));
            })
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    let body = std::fs::read_to_string(repo.join("ELEPHANT.md")).unwrap();
    for i in 0..6 {
        assert_eq!(body.matches(&format!("feat: concurrent {i} —")).count(), 1, "{body}");
    }
    assert_eq!(body.matches("---\n> Team memory").count(), 1);
    assert!(!repo.join("ELEPHANT.md.lock").exists());
}

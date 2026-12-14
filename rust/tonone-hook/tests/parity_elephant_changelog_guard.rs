//! Parity: elephant_changelog_guard (Rust) vs elephant/hooks/elephant-changelog-guard.js (oracle).
mod common;
use common::*;

const HOOK: &str = "elephant_changelog_guard";
const JS_FILE: &str = "elephant-changelog-guard.js";
const COMPARE_STDERR: bool = true;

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

fn big(prefix: &str, filler: usize, suffix: &str) -> Vec<u8> {
    format!("{prefix}{}{suffix}", "x".repeat(filler)).into_bytes()
}

#[test]
fn fixtures_parity() {
    let outs = run_fixtures(&[]);
    let msg = "elephant: CHANGELOG.md not staged";
    // the oracle must actually exercise each branch (not both silently idle)
    for n in ["active_unstaged", "staged_nested_not_root", "staged_other_file", "legacy_memory_active", "not_a_git_repo", "cmd_multi_space", "cmd_hyphen_suffix", "cmd_quoted_still_matches", "cmd_array_single", "cmd_nbsp_sep", "unicode_repo_dir", "elephant_md_is_dir"] {
        assert!(outcome(&outs, n).stderr.contains(msg), "{n}: JS should warn");
    }
    for n in ["active_changelog_staged", "staged_lowercase", "staged_mixed_case", "staged_many_with_changelog", "inactive_no_memory", "tool_input_shape_ignored_quirk", "cmd_pr_list", "cmd_prefix_word", "cmd_suffix_word", "cmd_uppercase", "cmd_array_split", "empty_stdin", "malformed_json", "unicode_changelog_staged"] {
        assert_eq!(outcome(&outs, n).stderr, "", "{n}: JS should be silent");
    }
    assert!(outs.iter().all(|(_, o)| o.code == 0 && o.stdout.is_empty()), "advisory hook: exit 0, no stdout");
}

#[test]
fn large_stdin_no_deadlock() {
    let setup: serde_json::Value = serde_json::json!({"git": true, "files": {"ELEPHANT.md": "x"}});
    // 1 MB command with the trigger at the end, at the start, and absent; plus 4 MB junk
    let tail = big("{\"input\":{\"command\":\"", 1_000_000, " && gh pr create\"}}");
    let head = big("{\"input\":{\"command\":\"gh pr create ", 1_000_000, "\"}}");
    let none = big("{\"input\":{\"command\":\"", 1_000_000, "\"}}");
    for (l, d) in [("tail", tail), ("head", head), ("none", none), ("junk4mb", vec![b'x'; 4 << 20])] {
        assert_case(l, &d, &setup);
    }
}

#[test]
fn binary_and_odd_bytes() {
    let setup: serde_json::Value = serde_json::json!({"git": true, "files": {"ELEPHANT.md": "x"}});
    for (l, d) in [
        ("nul_bytes", b"\0\0\0".to_vec()),
        ("invalid_utf8_garbage", vec![0xff, 0xfe, 0xfd]),
        ("utf16_bom", vec![0xff, 0xfe, b'{', 0, b'}', 0]),
        ("deep_nesting", format!("{}{}", "[".repeat(100), "]".repeat(100)).into_bytes()),
    ] {
        assert_case(l, &d, &setup);
    }
}

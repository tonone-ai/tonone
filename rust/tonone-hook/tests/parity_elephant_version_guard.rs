//! Parity: elephant_version_guard (Rust) vs elephant/hooks/elephant-version-guard.js (oracle).
mod common;
use common::*;

const HOOK: &str = "elephant_version_guard";
const JS_FILE: &str = "elephant-version-guard.js";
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

fn big(prefix: &str, filler: usize, suffix: &str) -> Vec<u8> {
    format!("{prefix}{}{suffix}", "x".repeat(filler)).into_bytes()
}

#[test]
fn fixtures_parity() {
    let outs = run_fixtures(&[]);
    let deny = |n: &str| outcome(&outs, n).stdout.contains("\"permissionDecision\":\"deny\"");
    let silent = |n: &str| {
        let o = outcome(&outs, n);
        o.stdout.is_empty() && o.code == 0
    };
    let crash = |n: &str| outcome(&outs, n).code == 1;
    let mut bad: Vec<String> = Vec::new();
    // the oracle must actually hit each branch (not both silently idle)
    for n in ["drift_json_vs_regex", "drift_three_values", "drift_with_not_found_row", "json_jq_battery", "json_walker_battery", "regex_battery", "regex_battery_input_shape", "regex_pattern_lengths",
              "regex_astral_and_units", "regex_multiline_anchors", "regex_perf_long_line", "rows_weird_names_not_found", "rows_weird_names_present", "rows_version_padding", "symlink_escape_quirk",
              "cmd_plain", "cmd_c_flag", "cmd_c_flag_quoted_space", "cmd_cflag_value", "cmd_nopager", "cmd_chained_and", "cmd_semicolon", "cmd_pipe", "cmd_subshell", "cmd_spaced_after_op", "cmd_tab_after_op",
              "cmd_delete_in_quotes", "cmd_push_hyphen_suffix", "cmd_push_dot", "cmd_flag_with_push_value", "cmd_flag_value_push_only", "cmd_double_flags", "cmd_flag_value_flag", "cmd_path_git_not_detected_check", "cmd_input_shape",
              "cmd_tool_input_empty_falls_to_input", "cmd_tool_input_null_falls_to_input", "unicode_repo_dir_drift", "spaces_repo_dir_drift", "path_inside_via_dotdot", "path_trailing_slash", "path_dot_slash", "path_double_slash", "path_space_name", "path_unicode_name", "whitespace_wrapped_valid", "rows_json_number_versions"] {
        if n == "cmd_path_git_not_detected_check" {
            if !silent("cmd_path_git") {
                bad.push("/usr/bin/git push is not detected by the JS (quirk)".into());
            }
            continue;
        }
        if !deny(n) {
            bad.push(format!("{n}: JS should deny"));
        }
    }
    for n in ["no_registry", "registry_invalid_json", "registry_bom", "registry_is_dir", "sources_empty", "sources_object_len0", "sources_primitive_elements", "all_agree", "agree_json_regex", "one_present_only",
              "none_present", "cmd_tool_input_wins", "cmd_newline_before_not_detected", "cmd_env_prefix_not_detected", "cmd_in_commit_msg", "cmd_in_single_quotes", "cmd_unterminated_quote", "cmd_delete_flag", "cmd_delete_short",
              "cmd_pull", "cmd_push_suffix_word", "cmd_lonely_dash", "cmd_uppercase", "cmd_gitx_push", "cmd_push_underscore", "cmd_push_digit", "cmd_empty", "cmd_number_without_push",
              "cmd_zero_falsy", "push_only_in_other_field", "empty_stdin", "malformed_with_push", "truncated", "top_level_string_push", "top_level_array_push", "empty_object", "path_dotdot_escape", "path_absolute",
              "path_dot", "path_deep_escape", "path_empty", "path_dir_dot_dot_inside", "path_nul_char", "path_backslash", "file_too_big", "invalid_utf8_irrelevant_cmd", "trailing_garbage", "unknown_type", "missing_type", "type_json_non_string_jq", "type_json_jq_dash_prefix"] {
        if !silent(n) {
            bad.push(format!("{n}: JS should be silent"));
        }
    }
    for n in ["registry_null_crash", "sources_string_crash", "sources_object_crash", "sources_true_crash", "sources_number_crash", "sources_object_len3_crash", "sources_null_element_crash", "sources_null_after_valid_crash",
              "file_is_dir_crash", "file_is_dir_unknown_type_crash", "cmd_number_with_push_crash", "cmd_array_with_push_crash", "cmd_object_with_push_crash", "cmd_true_with_push_crash"] {
        if !crash(n) {
            bad.push(format!("{n}: JS should crash with exit 1"));
        }
    }
    assert!(bad.is_empty(), "oracle expectations: {bad:#?}");
    assert!(outs.iter().all(|(_, o)| o.code == 0 || o.code == 1), "JS exits 0 or crashes with 1, never 2");
    // symlink escape (documented JS quirk): the outside file's version is read
    assert!(outcome(&outs, "symlink_escape_quirk").stdout.contains("9.9.9"));
}

#[test]
fn large_stdin_no_deadlock() {
    let setup: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(crate_dir().join("tests/fixtures/elephant_version_guard/cmd_plain.setup.json")).unwrap()).unwrap();
    let tail = big("{\"tool_input\":{\"command\":\"echo ", 1_000_000, " && git push\"}}");
    let head = big("{\"tool_input\":{\"command\":\"git push ", 1_000_000, "\"}}");
    let no_push = big("{\"tool_input\":{\"command\":\"echo ", 1_000_000, "\"}}");
    let many_git = format!("{{\"tool_input\":{{\"command\":\"{}git push\"}}}}", "; git x ".repeat(100_000)).replace("git push", "; git push").into_bytes();
    let many_flags = format!("{{\"tool_input\":{{\"command\":\"git {}push\"}}}}", "-a ".repeat(300_000)).into_bytes();
    let quotes = format!("{{\"tool_input\":{{\"command\":\"{}git push\"}}}}", "' \\\" ".repeat(100_000)).replace("git push", "; git push").into_bytes();
    for (l, d) in [("tail", tail), ("head", head), ("none", no_push), ("many_git", many_git), ("many_flags", many_flags), ("quotes", quotes), ("junk4mb", vec![b'x'; 4 << 20])] {
        let o = assert_case(l, &d, &setup);
        if l == "tail" || l == "head" || l == "many_git" || l == "many_flags" || l == "quotes" {
            assert!(o.stdout.contains("deny"), "{l}: expected drift deny");
        }
    }
}

#[test]
fn large_registry_and_many_sources() {
    let mut files = serde_json::Map::new();
    let mut srcs = vec![serde_json::json!({"file": "VERSION", "type": "regex", "pattern": "(.+)"})];
    files.insert("VERSION".into(), "0.0.0-anchor\n".into());
    for i in 0..300 {
        files.insert(format!("f{i}.txt"), format!("v{i}\n").into());
        srcs.push(serde_json::json!({"file": format!("f{i}.txt"), "type": "regex", "pattern": "(.+)"}));
    }
    files.insert(".elephant-versions.json".into(), serde_json::json!({"sources": srcs}).to_string().into());
    let setup = serde_json::json!({"files": files});
    let o = assert_case("300 sources", br#"{"tool_input":{"command":"git push"}}"#, &setup);
    assert!(o.stdout.contains("301 values across 301 files"));
}

#[test]
fn jq_absent_and_present_agree_on_simple_paths() {
    // same registry with and without jq on PATH must give the same versions for plain dot paths
    let reg = r#"{"sources":[{"file":"VERSION","type":"regex","pattern":"(.+)"},{"file":"d.json","type":"json","jq":".a.b"},{"file":"d.json","type":"json","jq":".v"}]}"#;
    let mk = |empty| serde_json::json!({"files": {"VERSION": "0.0.0-anchor\n", "d.json": r#"{"a":{"b":"2.0.0"},"v":"1.0.0"}"#, ".elephant-versions.json": reg}, "empty_path": empty});
    let stdin = br#"{"tool_input":{"command":"git push"}}"#;
    let a = assert_case("jq", stdin, &mk(false));
    let b = assert_case("walker", stdin, &mk(true));
    assert_eq!(a.stdout, b.stdout);
}

#[test]
fn pathological_regex_depth_does_not_crash() {
    // JS (V8) matches this; our recursive engine must stop cleanly (exit 0, no signal) instead of overflowing
    let reg = r#"{"sources":[{"file":"VERSION","type":"regex","pattern":"(.+)"},{"file":"data.txt","type":"regex","pattern":"(?:x|y)*v=(\\d)"},{"file":"data.txt","type":"regex","pattern":"((?:x|y)+)$"}]}"#;
    let setup = serde_json::json!({"files": {"VERSION": "0.0.0-anchor\n", "data.txt": "x".repeat(2_000_000), ".elephant-versions.json": reg}});
    let o = run_side(false, br#"{"tool_input":{"command":"git push"}}"#, &setup);
    assert_eq!(o.code, 0, "engine crashed or errored: {}", o.stderr);
}

#[test]
fn deep_json_registry() {
    // serde_json caps nesting at 128; JS does not. Both must still agree for sane depth.
    let nest = format!("{}1{}", "[".repeat(60), "]".repeat(60));
    let reg = format!(r#"{{"sources":[{{"file":"VERSION","type":"regex","pattern":"(.+)"}}],"deep":{nest}}}"#);
    let setup = serde_json::json!({"files": {"VERSION": "1.0.0\n", ".elephant-versions.json": reg}});
    assert_case("deep60", br#"{"tool_input":{"command":"git push"}}"#, &setup);
}

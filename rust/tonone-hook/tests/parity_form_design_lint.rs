//! Parity: `tonone-hook form_design_lint` vs team/form/hooks/form-design-lint.js.
//!
//! JS reads: stdin event; env TONONE_DESIGN_LINT, TONONE_METRICS, CLAUDE_PROJECT_DIR,
//! TMPDIR/TMP/TEMP (state file dedupe); cwd (relative paths, metrics fallback); the
//! edited file; `<root>/.tonone/design.json`, `<root>/DESIGN.md`; and requires
//! ../scripts/design-lint/*.js (ported in-crate). Side effects: the dedupe state file in
//! the temp dir and `.tonone/metrics.jsonl`, both under the per-run HOME and diffed.
//!
//! Fixtures are scenarios, not raw stdin: tests/fixtures/form_design_lint/*.json =
//! { env:{K:str|null}, mkdirs:[..], files:{rel:content}, copy:{rel:"repo/relative/src"},
//!   gen:{rel:{prefix,repeat,times}}, cwd:"rel", stdin:{..} | stdin_raw:"..",
//!   expect:"loud"|"quiet" }.  `{{ROOT}}` in strings is the per-run HOME.
mod common;
use common::*;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

const HOOK: &str = "form_design_lint";

fn js() -> PathBuf {
    plugin_root().join("team/form/hooks/form-design-lint.js")
}

struct Setup {
    home: TempDir,
    cwd: PathBuf,
    env: Vec<(String, Option<String>)>,
    stdin: Vec<u8>,
}

fn prepare(sc: &Value) -> Setup {
    let home = TempDir::new();
    let root = home.0.to_string_lossy().into_owned();
    let sub = |s: &str| s.replace("{{ROOT}}", &root);
    fs::create_dir_all(home.0.join("tmp")).unwrap();
    for d in sc["mkdirs"].as_array().into_iter().flatten() {
        fs::create_dir_all(home.0.join(sub(d.as_str().unwrap()))).unwrap();
    }
    let put = |rel: &str, body: &[u8]| {
        let p = home.0.join(sub(rel));
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, body).unwrap();
    };
    for (rel, body) in sc["files"].as_object().into_iter().flatten() {
        put(rel, sub(body.as_str().unwrap()).as_bytes());
    }
    for (rel, src) in sc["copy"].as_object().into_iter().flatten() {
        put(rel, &fs::read(plugin_root().join(src.as_str().unwrap())).unwrap());
    }
    for (rel, g) in sc["gen"].as_object().into_iter().flatten() {
        let body = format!("{}{}", g["prefix"].as_str().unwrap(), g["repeat"].as_str().unwrap().repeat(g["times"].as_u64().unwrap() as usize));
        put(rel, body.as_bytes());
    }
    let mut env: Vec<(String, Option<String>)> = ["TONONE_DESIGN_LINT", "TONONE_METRICS", "CLAUDE_PROJECT_DIR", "TMP", "TEMP"].iter().map(|k| (k.to_string(), None)).collect();
    env.push(("TMPDIR".into(), Some(home.0.join("tmp").to_string_lossy().into_owned())));
    for (k, v) in sc["env"].as_object().into_iter().flatten() {
        env.push((k.clone(), v.as_str().map(sub)));
    }
    let stdin = match sc["stdin_raw"].as_str() {
        Some(r) => sub(r).into_bytes(),
        None => sub(&serde_json::to_string(&sc["stdin"]).unwrap()).into_bytes(),
    };
    let cwd = home.0.join(sc["cwd"].as_str().unwrap_or("."));
    Setup { home, cwd, env, stdin }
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

fn compare(label: &str, js_s: &Setup, js_r: &Run, rs_s: &Setup, rs_r: &Run) {
    assert_eq!(mask(&js_r.stdout, &js_s.home.0), mask(&rs_r.stdout, &rs_s.home.0), "[{HOOK}/{label}] stdout differs");
    assert_eq!(js_r.code, rs_r.code, "[{HOOK}/{label}] exit code differs");
    assert_eq!(snapshot(&js_s.home.0), snapshot(&rs_s.home.0), "[{HOOK}/{label}] side-effect tree differs");
}

fn run_scenario(label: &str, sc: &Value) -> Run {
    let (a, b) = (prepare(sc), prepare(sc));
    let j = exec("node", &[js().to_str().unwrap()], &a);
    let r = exec(BIN, &[HOOK], &b);
    compare(label, &a, &j, &b, &r);
    match sc["expect"].as_str() {
        Some("loud") => assert!(j.stdout.contains("design-lint:"), "[{label}] expected output, got {:?}", j.stdout),
        Some("quiet") => assert_eq!(j.stdout, "", "[{label}] expected silence"),
        _ => {}
    }
    Run { stdout: mask(&j.stdout, &a.home.0), code: j.code }
}

fn load_fixtures() -> Vec<(String, Value)> {
    let dir = crate_dir().join("tests/fixtures").join(HOOK);
    let mut files: Vec<PathBuf> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    files.iter().map(|f| (f.file_name().unwrap().to_string_lossy().into_owned(), serde_json::from_slice(&fs::read(f).unwrap()).unwrap())).collect()
}

fn parallel(cases: &[(String, Value)]) {
    let n = 4;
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
fn scenario_fixtures_parity() {
    let cases = load_fixtures();
    assert!(cases.len() >= 300, "fixture set shrank: {}", cases.len());
    parallel(&cases);
}

#[test]
fn fixtures_exercise_every_immediate_rule() {
    // Not vacuous: every immediate rule id must appear in JS output for some fixture.
    let cases = load_fixtures();
    let mut seen = std::collections::BTreeSet::new();
    let probe: Vec<_> = cases.iter().filter(|(n, _)| n.contains("repo_positive") || n.contains("repo-positive")).collect();
    assert!(probe.len() >= 15, "positive fixtures missing: {}", probe.len());
    for (label, sc) in probe {
        let out = run_scenario(label, sc).stdout;
        for rule in ["gradient-text", "side-tab", "bounce-easing", "low-contrast", "tiny-text", "pure-black-white"] {
            if out.contains(&format!("[{rule}]")) {
                seen.insert(rule);
            }
        }
    }
    let drift = cases.iter().find(|(n, _)| n.contains("repo-drift-off-palette")).expect("drift fixture");
    assert!(run_scenario(&drift.0, &drift.1).stdout.contains("[design-system-drift]"));
    assert_eq!(seen.len(), 6, "rules seen: {seen:?}");
}

// ── things a static scenario cannot express ─────────────────────────────────

const GRAD: &str = "export const H = () => <h1 className=\"bg-gradient-to-r from-a to-b bg-clip-text text-transparent\">x</h1>;\n";

fn event(root: &Path, session: &str) -> Value {
    json!({"session_id": session, "cwd": root.join("proj"), "tool_name": "Write", "tool_input": {"file_path": root.join("proj/a.tsx")}})
}

fn project_setup(sc: Value) -> (Setup, Setup) {
    (prepare(&sc), prepare(&sc))
}

fn scenario_with(file_body: &str) -> Value {
    json!({"mkdirs": ["proj/.git"], "files": {"proj/a.tsx": file_body}, "env": {"TONONE_DESIGN_LINT": "on"}, "cwd": "proj", "stdin": {}})
}

#[test]
fn dedupe_across_runs_in_one_session() {
    let (mut a, mut b) = project_setup(scenario_with(GRAD));
    let mut results = vec![];
    for (i, sid) in ["sess", "sess", "other"].iter().enumerate() {
        a.stdin = serde_json::to_vec(&event(&a.home.0, sid)).unwrap();
        b.stdin = serde_json::to_vec(&event(&b.home.0, sid)).unwrap();
        let j = exec("node", &[js().to_str().unwrap()], &a);
        let r = exec(BIN, &[HOOK], &b);
        compare(&format!("run {i}"), &a, &j, &b, &r);
        results.push(j.stdout.is_empty());
    }
    assert_eq!(results, vec![false, true, false], "first loud, repeat silent, new session loud");
}

#[test]
fn state_rewritten_after_new_findings() {
    // run 1 reports finding A; the file then gains finding B; run 2 reports only B and keeps A in state.
    let (mut a, mut b) = project_setup(scenario_with(".s { font-size: 8px; }\n"));
    for s in [&mut a, &mut b] {
        fs::write(s.home.0.join("proj/a.tsx"), ".s { font-size: 8px; }\n").unwrap();
        fs::rename(s.home.0.join("proj/a.tsx"), s.home.0.join("proj/a.css")).unwrap();
    }
    let ev = |root: &Path| serde_json::to_vec(&json!({"session_id":"x","cwd":root.join("proj"),"tool_name":"Edit","tool_input":{"file_path":root.join("proj/a.css")}})).unwrap();
    a.stdin = ev(&a.home.0);
    b.stdin = ev(&b.home.0);
    let (j1, r1) = (exec("node", &[js().to_str().unwrap()], &a), exec(BIN, &[HOOK], &b));
    compare("run 1", &a, &j1, &b, &r1);
    for s in [&a, &b] {
        fs::write(s.home.0.join("proj/a.css"), ".s { font-size: 8px; }\n.t { font-size: 7px; }\n").unwrap();
    }
    let (j2, r2) = (exec("node", &[js().to_str().unwrap()], &a), exec(BIN, &[HOOK], &b));
    compare("run 2", &a, &j2, &b, &r2);
    assert!(j2.stdout.contains("1 mechanical issue") && j2.stdout.contains("7px"), "{}", j2.stdout);
}

#[test]
fn invalid_utf8_in_edited_file() {
    let (mut a, mut b) = project_setup(scenario_with(""));
    let body: Vec<u8> = [b".a { content: '".as_slice(), &[0xff, 0xfe, 0xc3, 0x28, 0xe2, 0x82], b"'; font-size: 8px }\n"].concat();
    for s in [&mut a, &mut b] {
        fs::rename(s.home.0.join("proj/a.tsx"), s.home.0.join("proj/a.css")).unwrap();
        fs::write(s.home.0.join("proj/a.css"), &body).unwrap();
        let root = s.home.0.clone();
        s.stdin = serde_json::to_vec(&json!({"session_id":"u","cwd":root.join("proj"),"tool_name":"Write","tool_input":{"file_path":root.join("proj/a.css")}})).unwrap();
    }
    let (j, r) = (exec("node", &[js().to_str().unwrap()], &a), exec(BIN, &[HOOK], &b));
    compare("invalid utf8", &a, &j, &b, &r);
    assert!(j.stdout.contains("tiny-text"));
}

#[cfg(unix)]
#[test]
fn symlinked_dir_and_file() {
    use std::os::unix::fs::symlink;
    let (mut a, mut b) = project_setup(scenario_with(GRAD));
    for s in [&mut a, &mut b] {
        let root = s.home.0.clone();
        symlink(root.join("proj"), root.join("link")).unwrap();
        symlink(root.join("proj/a.tsx"), root.join("proj/b.tsx")).unwrap();
        s.stdin = serde_json::to_vec(&json!({"session_id":"l","cwd":root.join("link"),"tool_name":"Write","tool_input":{"file_path":root.join("link/b.tsx")}})).unwrap();
    }
    let (j, r) = (exec("node", &[js().to_str().unwrap()], &a), exec(BIN, &[HOOK], &b));
    compare("symlinks", &a, &j, &b, &r);
    assert!(j.stdout.contains("gradient-text"), "{}", j.stdout);
    // dangling symlink: statSync throws
    for s in [&mut a, &mut b] {
        let root = s.home.0.clone();
        symlink(root.join("nowhere"), root.join("proj/dangling.tsx")).unwrap();
        s.stdin = serde_json::to_vec(&json!({"session_id":"d","cwd":root.join("proj"),"tool_name":"Write","tool_input":{"file_path":root.join("proj/dangling.tsx")}})).unwrap();
    }
    let (j, r) = (exec("node", &[js().to_str().unwrap()], &a), exec(BIN, &[HOOK], &b));
    compare("dangling symlink", &a, &j, &b, &r);
    assert_eq!(j.stdout, "");
}

#[cfg(unix)]
#[test]
fn unreadable_file_fails_open() {
    use std::os::unix::fs::PermissionsExt;
    let (mut a, mut b) = project_setup(scenario_with(GRAD));
    for s in [&mut a, &mut b] {
        let root = s.home.0.clone();
        fs::set_permissions(root.join("proj/a.tsx"), fs::Permissions::from_mode(0o000)).unwrap();
        s.stdin = serde_json::to_vec(&event(&root, "perm")).unwrap();
    }
    let (j, r) = (exec("node", &[js().to_str().unwrap()], &a), exec(BIN, &[HOOK], &b));
    // snapshot() cannot read mode-000 files; restore before comparing trees
    for s in [&a, &b] {
        fs::set_permissions(s.home.0.join("proj/a.tsx"), fs::Permissions::from_mode(0o644)).unwrap();
    }
    compare("unreadable", &a, &j, &b, &r);
}

#[test]
fn stdin_four_mb_boundary() {
    // JS drops stdin over 4*1024*1024 UTF-16 units. The Rust port measures the re-serialised event.
    const MAX: usize = 4 * 1024 * 1024;
    let build = |root: &Path, total: usize| -> Vec<u8> {
        let mk = |pad: usize| serde_json::to_vec(&json!({"session_id":"big","cwd":root.join("proj"),"tool_name":"Write","tool_input":{"file_path":root.join("proj/a.tsx"),"content":"x".repeat(pad)}})).unwrap();
        let base = mk(0).len();
        let v = mk(total - base);
        assert_eq!(v.len(), total);
        v
    };
    for (total, loud) in [(MAX - 1, true), (MAX, true), (MAX + 1, false), (MAX + 50_000, false)] {
        let (mut a, mut b) = project_setup(scenario_with(GRAD));
        a.stdin = build(&a.home.0, total);
        b.stdin = build(&b.home.0, total);
        let (j, r) = (exec("node", &[js().to_str().unwrap()], &a), exec(BIN, &[HOOK], &b));
        compare(&format!("stdin {total}"), &a, &j, &b, &r);
        assert_eq!(!j.stdout.is_empty(), loud, "total={total}");
    }
}

#[test]
fn deep_json_and_garbage_stdin_fail_open() {
    let (mut a, mut b) = project_setup(scenario_with(GRAD));
    for payload in [vec![b'x'; 5 * 1024 * 1024], b"[".repeat(5000), b"{\"a\":".repeat(300)] {
        a.stdin = payload.clone();
        b.stdin = payload;
        let (j, r) = (exec("node", &[js().to_str().unwrap()], &a), exec(BIN, &[HOOK], &b));
        compare("garbage", &a, &j, &b, &r);
        assert_eq!((j.stdout.as_str(), j.code), ("", 0));
    }
}

#[test]
fn pathological_but_legal_markup_finishes() {
    // Unterminated tags / braces stress the tag tokenizer's backtracking; both must agree and finish.
    let bodies = [
        format!("<b {}", "a=\"x\" ".repeat(900)),
        format!("<div className={{{{{}", "{a:1,".repeat(300)),
        format!("<p style=\"font-size: 8px\" {}>x</p>\n", "data-x=\"1\" ".repeat(300)),
        "<".repeat(1000),
        "<a ".repeat(300),
    ];
    for (i, body) in bodies.iter().enumerate() {
        let (mut a, mut b) = project_setup(scenario_with(body));
        for s in [&mut a, &mut b] {
            let root = s.home.0.clone();
            s.stdin = serde_json::to_vec(&event(&root, &format!("p{i}"))).unwrap();
        }
        let (j, r) = (exec("node", &[js().to_str().unwrap()], &a), exec(BIN, &[HOOK], &b));
        compare(&format!("pathological {i}"), &a, &j, &b, &r);
    }
}

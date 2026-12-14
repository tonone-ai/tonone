//! Parity: `tonone-hook pr_attribution` vs hooks/tonone-pr-attribution.js.
//!
//! JS reads: stdin event; env TONONE_PR_ATTRIBUTION, TMPDIR/TMP/TEMP (os.tmpdir), PATH (gh);
//! cwd-relative `.claude/session-agents`. Side effects: the session-agents file (truncated),
//! the temp body file (created then unlinked), and `gh` invocations.
//!
//! The real `gh` never runs: PATH is `<home>/bin` holding only a `node` symlink and a fake `gh`
//! script that logs its argv and any --body-file content to `$HOME/gh.log`. The log and the
//! `.claude/session-agents` file are part of the snapshot compared between JS and Rust.
//!
//! Fixtures: tests/fixtures/pr_attribution/*.json =
//! { stdin | stdin_raw, agents: str|null, agents_is_dir, claude_dir (default true),
//!   env:{K:str|null}, mkdirs, cwd, gh:{url_out,url_rc,body_out,body_rc,edit_rc,sleep_view,absent} }.
mod common;
use common::*;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

const HOOK: &str = "pr_attribution";

fn js() -> PathBuf {
    plugin_root().join("hooks/tonone-pr-attribution.js")
}

const FAKE_GH: &str = r#"#!/bin/sh
LOG="$HOME/gh.log"
norm() { /usr/bin/sed -e "s#tonone-pr-body-[0-9]*#tonone-pr-body-PID#g" -e "s#$HOME#HOME#g"; }
[ "$1" = pr ] || { echo "UNEXPECTED: $*" >> "$LOG"; exit 9; }
case "$2" in
view)
  echo "ARGS: $*" | norm >> "$LOG"
  [ -n "$GH_SLEEP_VIEW" ] && exec /bin/sleep "$GH_SLEEP_VIEW"
  if [ "$3" = "--json" ]; then
    printf '%s' "$GH_URL_OUT"; exit "${GH_URL_RC:-0}"
  fi
  printf '%s' "$GH_BODY_OUT"; exit "${GH_BODY_RC:-0}"
  ;;
edit)
  echo "ARGS: $*" | norm >> "$LOG"
  if [ "$4" = "--body-file" ] && [ -f "$5" ]; then
    echo "BODY-BEGIN" >> "$LOG"; /bin/cat "$5" >> "$LOG"; echo >> "$LOG"; echo "BODY-END" >> "$LOG"
  else
    echo "NO-BODY-FILE" >> "$LOG"
  fi
  exit "${GH_EDIT_RC:-0}"
  ;;
*) echo "UNEXPECTED: $*" >> "$LOG"; exit 9 ;;
esac
"#;

fn find_node() -> PathBuf {
    std::env::var("PATH")
        .unwrap()
        .split(':')
        .map(|d| Path::new(d).join("node"))
        .find(|p| p.is_file())
        .expect("node on PATH")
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
    let cwd_rel = sc["cwd"].as_str().unwrap_or("proj");
    let cwd = home.0.join(cwd_rel);
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(home.0.join("tmp")).unwrap();
    for d in sc["mkdirs"].as_array().into_iter().flatten() {
        fs::create_dir_all(home.0.join(sub(d.as_str().unwrap()))).unwrap();
    }
    if sc["claude_dir"].as_bool().unwrap_or(true) {
        fs::create_dir_all(cwd.join(".claude")).unwrap();
        let f = cwd.join(".claude/session-agents");
        if sc["agents_is_dir"].as_bool().unwrap_or(false) {
            fs::create_dir_all(&f).unwrap();
        } else if let Some(a) = sc["agents"].as_str() {
            fs::write(&f, a).unwrap();
        }
    }
    // isolated PATH
    let bin = home.0.join("bin");
    fs::create_dir_all(&bin).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(find_node(), bin.join("node")).unwrap();
    let gh = &sc["gh"];
    if !gh["absent"].as_bool().unwrap_or(false) {
        let p = bin.join("gh");
        fs::write(&p, FAKE_GH).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let mut env: Vec<(String, Option<String>)> = vec![
        ("PATH".into(), Some(bin.to_string_lossy().into_owned())),
        ("TMPDIR".into(), Some(home.0.join("tmp").to_string_lossy().into_owned())),
        ("TMP".into(), None),
        ("TEMP".into(), None),
        ("TONONE_PR_ATTRIBUTION".into(), None),
        ("GH_URL_OUT".into(), Some(gh["url_out"].as_str().unwrap_or("").into())),
        ("GH_URL_RC".into(), Some(gh["url_rc"].as_i64().unwrap_or(0).to_string())),
        ("GH_BODY_OUT".into(), Some(gh["body_out"].as_str().unwrap_or("").into())),
        ("GH_BODY_RC".into(), Some(gh["body_rc"].as_i64().unwrap_or(0).to_string())),
        ("GH_EDIT_RC".into(), Some(gh["edit_rc"].as_i64().unwrap_or(0).to_string())),
        ("GH_SLEEP_VIEW".into(), gh["sleep_view"].as_i64().map(|n| n.to_string())),
    ];
    for (k, v) in sc["env"].as_object().into_iter().flatten() {
        env.push((k.clone(), v.as_str().map(sub)));
    }
    let stdin = match sc["stdin_raw"].as_str() {
        Some(r) => sub(r).into_bytes(),
        None => serde_json::to_string(&sc["stdin"]).unwrap().into_bytes(),
    };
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

fn compare(label: &str, a: &Setup, j: &Run, b: &Setup, r: &Run) {
    assert_eq!(mask(&j.stdout, &a.home.0), mask(&r.stdout, &b.home.0), "[{HOOK}/{label}] stdout differs");
    assert_eq!(j.code, r.code, "[{HOOK}/{label}] exit code differs");
    assert_eq!(snapshot(&a.home.0), snapshot(&b.home.0), "[{HOOK}/{label}] side-effect tree differs (gh.log / session-agents / tmp)");
}

/// Returns the JS-side gh.log (empty if no gh call happened).
fn run_scenario(label: &str, sc: &Value) -> String {
    let (a, b) = (prepare(sc), prepare(sc));
    let j = exec("node", &[js().to_str().unwrap()], &a);
    let r = exec(BIN, &[HOOK], &b);
    compare(label, &a, &j, &b, &r);
    assert!(!fs::read_to_string(a.home.0.join("gh.log")).unwrap_or_default().contains("UNEXPECTED"), "[{label}] unexpected gh call");
    fs::read_to_string(a.home.0.join("gh.log")).unwrap_or_default()
}

fn load_fixtures() -> Vec<(String, Value)> {
    let dir = crate_dir().join("tests/fixtures").join(HOOK);
    let mut files: Vec<PathBuf> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    files.iter().map(|f| (f.file_name().unwrap().to_string_lossy().into_owned(), serde_json::from_slice(&fs::read(f).unwrap()).unwrap())).collect()
}

#[test]
fn scenario_fixtures_parity() {
    let cases = load_fixtures();
    assert!(cases.len() >= 150, "fixture set shrank: {}", cases.len());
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
fn fixtures_exercise_edit_skip_and_noop() {
    // Not vacuous: some fixtures must reach `gh pr edit`, some must skip it.
    let cases = load_fixtures();
    let (mut edited, mut skipped) = (0, 0);
    for (label, sc) in &cases {
        let log = run_scenario(label, sc);
        if log.contains("ARGS: pr edit") {
            edited += 1;
        } else {
            skipped += 1;
        }
    }
    assert!(edited >= 25 && skipped >= 50, "edited={edited} skipped={skipped}");
}

#[test]
fn edit_body_and_agents_cleared() {
    let sc = json!({
        "agents": "warden\nspine\nspine\n",
        "stdin": {"tool_name":"Bash","tool_input":{"command":"gh pr create"},"tool_response":"https://github.com/o/r/pull/7"},
        "gh": {"body_out": "desc\n"}
    });
    let log = run_scenario("edit_body", &sc);
    assert!(log.contains("--body-file"), "{log}");
    assert!(log.contains("desc\n\n---\n*Spine · Warden — [tonone](https://second.tonone.ai)*"), "{log}");
    let (a, b) = (prepare(&sc), prepare(&sc));
    let (j, r) = (exec("node", &[js().to_str().unwrap()], &a), exec(BIN, &[HOOK], &b));
    compare("cleared", &a, &j, &b, &r);
    assert_eq!(fs::read_to_string(b.cwd.join(".claude/session-agents")).unwrap(), "");
    assert!(fs::read_dir(b.home.0.join("tmp")).unwrap().next().is_none(), "temp body file leaked");
}

#[test]
fn stdin_formats_and_large_command() {
    let big = format!("gh pr create --body '{}'", "x".repeat(1024 * 1024));
    let sc = json!({
        "agents": "spine\n",
        "stdin": {"tool_name":"Bash","tool_input":{"command":big},"tool_response":"https://github.com/o/r/pull/7"},
        "gh": {"body_out": "b"}
    });
    let log = run_scenario("one mb command", &sc);
    assert!(log.contains("ARGS: pr edit"));
    // 5MB of garbage, and deep JSON, both fail open
    for raw in ["x".repeat(5 * 1024 * 1024), "[".repeat(100_000), "{\"a\":".repeat(50_000)] {
        let sc = json!({"agents": "spine\n", "stdin_raw": raw});
        assert_eq!(run_scenario("garbage", &sc), "");
    }
}

#[test]
fn pid_independent_tmp_name() {
    // JS and Rust name the temp file with their own pid; the fake gh normalises it. Check the shape survives.
    let sc = json!({
        "agents": "spine\n",
        "stdin": {"tool_name":"Bash","tool_input":{"command":"gh pr create"},"tool_response":"https://github.com/o/r/pull/7"},
        "gh": {"body_out": "b"}
    });
    let log = run_scenario("pid", &sc);
    assert!(log.contains("--body-file HOME/tmp/tonone-pr-body-PID.md"), "{log}");
}

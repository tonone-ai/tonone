//! apex_guard parity: every tests/fixtures/apex_guard/*.json is one case run through
//! `node team/apex/hooks/apex-guard.js` (oracle) and `tonone-hook apex_guard`.
//!
//! Fixture schema (generated, but plain JSON):
//!   event | stdin   event = JSON value serialised to stdin; stdin = raw text
//!   env             extra env; CLAUDE_PROJECT_DIR / TONONE_* are removed first
//!   dirs, files, symlinks   created under the per-run temp root (HOME = root)
//!   proc_cwd        process cwd relative to root (default root)
//!   expect          "ask" | "deny" | "" : asserted on the JS output so a case can't pass vacuously
//! Placeholders in every string: {ROOT} {NOW} {NOW-25h} {NOW-23h} {NOW+48h}; and in the
//! raw fixture text {REP:n:unit} (unit repeated n times, for large inputs).
//! Compared: stdout, exit code, and the full file tree under root (timestamps masked).
//! The JS reads state from CLAUDE_PROJECT_DIR, else walks up from input cwd / process cwd;
//! it never reads HOME or CLAUDE_PLUGIN_ROOT. Both are exercised (HOME = cwd = root).
mod common;
use common::*;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const HOOK: &str = "apex_guard";

fn js_path() -> PathBuf {
    plugin_root().join("team/apex/hooks/apex-guard.js")
}

fn fixtures() -> Vec<PathBuf> {
    let dir = crate_dir().join("tests/fixtures").join(HOOK);
    let mut v: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    v.sort();
    v
}

/// `{REP:n:unit}` -> unit x n (unit has no `}`).
fn expand_rep(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("{REP:") {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 5..];
        let (n, after) = tail.split_once(':').expect("REP n");
        let (unit, after) = after.split_once('}').expect("REP unit");
        out.push_str(&unit.repeat(n.parse().expect("REP count")));
        rest = after;
    }
    out.push_str(rest);
    out
}

fn iso(offset_h: i64) -> String {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
        + offset_h * 3_600_000;
    // civil from days (Hinnant)
    let (days, rem) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", rem / 3_600_000, rem / 60_000 % 60, rem / 1000 % 60, rem % 1000)
}

fn subst(s: &str, root: &Path) -> String {
    s.replace("{ROOT}", root.to_str().unwrap())
        .replace("{NOW-25h}", &iso(-25))
        .replace("{NOW-23h}", &iso(-23))
        .replace("{NOW+48h}", &iso(48))
        .replace("{NOW}", &iso(0))
}

fn subst_value(v: &Value, root: &Path) -> Value {
    match v {
        Value::String(s) => Value::String(subst(s, root)),
        Value::Array(a) => Value::Array(a.iter().map(|x| subst_value(x, root)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), subst_value(x, root))).collect()),
        o => o.clone(),
    }
}

fn setup(root: &Path, fx: &Value) {
    for d in fx["dirs"].as_array().into_iter().flatten() {
        fs::create_dir_all(root.join(d.as_str().unwrap())).unwrap();
    }
    for (rel, content) in fx["files"].as_object().into_iter().flatten() {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, subst(content.as_str().unwrap(), root)).unwrap();
    }
    for (rel, target) in fx["symlinks"].as_object().into_iter().flatten() {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(subst(target.as_str().unwrap(), root), p).unwrap();
    }
}

struct Side {
    run: Run,
    tree: std::collections::BTreeMap<String, String>,
}

fn run_side(fx: &Value, program: &str, args: &[&str]) -> Side {
    let home = TempDir::new();
    let root = home.0.clone();
    setup(&root, fx);
    let stdin: Vec<u8> = match fx.get("stdin") {
        Some(s) => subst(s.as_str().unwrap(), &root).into_bytes(),
        None => subst_value(&fx["event"], &root).to_string().into_bytes(),
    };
    let mut cmd = hook_cmd(program, args, &home.0);
    for k in ["CLAUDE_PROJECT_DIR", "TONONE_GUARD", "TONONE_APEX_GUARD", "TONONE_METRICS"] {
        cmd.env_remove(k);
    }
    for (k, v) in fx["env"].as_object().into_iter().flatten() {
        cmd.env(k, subst(v.as_str().unwrap(), &root));
    }
    if let Some(sub) = fx.get("proc_cwd").and_then(|v| v.as_str()) {
        fs::create_dir_all(root.join(sub)).unwrap();
        cmd.current_dir(root.join(sub));
    }
    let r = run_cmd(cmd, &stdin);
    Side {
        run: Run { stdout: mask(&r.stdout, &root), code: r.code },
        tree: snapshot(&root),
    }
}

fn run_case(path: &Path) -> Result<String, String> {
    let text = expand_rep(&fs::read_to_string(path).unwrap());
    let fx: Value = serde_json::from_str(&text).map_err(|e| format!("bad fixture: {e}"))?;
    let js = js_path();
    let j = run_side(&fx, "node", &[js.to_str().unwrap()]);
    let r = run_side(&fx, BIN, &[HOOK]);
    if j.run != r.run {
        return Err(format!("JS {:?} != RS {:?}", trunc(&j.run), trunc(&r.run)));
    }
    if j.tree != r.tree {
        let keys: Vec<_> = j.tree.keys().chain(r.tree.keys()).collect();
        let diff: Vec<String> = keys
            .into_iter()
            .filter(|k| j.tree.get(*k) != r.tree.get(*k))
            .map(|k| format!("{k}\n  JS: {:?}\n  RS: {:?}", j.tree.get(k).map(|s| clip(s)), r.tree.get(k).map(|s| clip(s))))
            .collect();
        return Err(format!("side-effect tree differs: {}", diff.join("\n")));
    }
    if j.run.code != 0 {
        return Err(format!("unexpected exit {}", j.run.code));
    }
    let decision = if j.run.stdout.is_empty() {
        "".to_string()
    } else {
        let v: Value = serde_json::from_str(j.run.stdout.trim()).map_err(|e| format!("JS stdout not JSON: {e}"))?;
        v["hookSpecificOutput"]["permissionDecision"].as_str().unwrap_or("?").to_string()
    };
    if let Some(want) = fx.get("expect").and_then(|v| v.as_str())
        && want != decision
    {
        return Err(format!("expected {want:?}, JS gave {decision:?}: {}", clip(&j.run.stdout)));
    }
    Ok(decision)
}

fn clip(s: &str) -> String {
    s.chars().take(300).collect()
}
fn trunc(r: &Run) -> Run {
    Run { stdout: clip(&r.stdout), code: r.code }
}

#[test]
fn apex_guard_parity_all_fixtures() {
    let files = fixtures();
    assert!(files.len() >= 500, "fixture set shrank: {}", files.len());
    let queue = Mutex::new(files.clone());
    let failures: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let tally: Mutex<std::collections::BTreeMap<String, usize>> = Mutex::new(Default::default());
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                loop {
                    let Some(f) = queue.lock().unwrap().pop() else { break };
                    let name = f.file_name().unwrap().to_string_lossy().into_owned();
                    match std::panic::catch_unwind(|| run_case(&f)) {
                        Ok(Ok(d)) => *tally.lock().unwrap().entry(d).or_insert(0) += 1,
                        Ok(Err(e)) => failures.lock().unwrap().push(format!("[{name}] {e}")),
                        Err(_) => failures.lock().unwrap().push(format!("[{name}] panicked")),
                    }
                }
            });
        }
    });
    let mut failures = failures.into_inner().unwrap();
    failures.sort();
    assert!(failures.is_empty(), "{} of {} fixtures differ:\n{}", failures.len(), files.len(), failures.join("\n"));
    let t = tally.into_inner().unwrap();
    // the corpus must exercise every outcome, not just silence
    for k in ["", "ask", "deny"] {
        assert!(t.get(k).copied().unwrap_or(0) >= 20, "too few {k:?} outcomes: {t:?}");
    }
}

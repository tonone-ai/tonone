#![allow(dead_code)]
//! Parity harness: run the JS hook (oracle) and `tonone-hook <name>` on the same
//! stdin in fresh temp HOME/cwd; assert same stdout + exit code, and same
//! side-effect tree under HOME after masking timestamps / ids / temp paths.
//!
//! Fixtures: tests/fixtures/<hook>/*.json (raw stdin bytes, malformed allowed).
//! T2/T3: add `#[test] fn x() { assert_parity("x_name", js_path) }`.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub const BIN: &str = env!("CARGO_BIN_EXE_tonone-hook");
pub const TIMEOUT: Duration = Duration::from_secs(60);

pub fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}
/// tonone/ plugin root (rust/tonone-hook/../..).
pub fn plugin_root() -> PathBuf {
    crate_dir().join("../..").canonicalize().unwrap()
}

pub struct TempDir(pub PathBuf);
impl TempDir {
    pub fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "tonone-parity-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&p).unwrap();
        TempDir(p.canonicalize().unwrap())
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, PartialEq)]
pub struct Run {
    pub stdout: String,
    pub code: i32,
}

/// Spawn `cmd`, feed stdin from a thread (no pipe deadlock on big input), TIMEOUT.
/// git is pinned non-interactive for both the JS oracle and the Rust binary, so a
/// developer shell's GIT_EDITOR / credential helper cannot hide a hang that a CI
/// runner (no terminal) would hit.
pub fn run_cmd(mut cmd: Command, stdin: &[u8]) -> Run {
    cmd.env("GIT_TERMINAL_PROMPT", "0").env("GIT_EDITOR", "true").env("GIT_PAGER", "cat");
    cmd.env_remove("GIT_ASKPASS").env_remove("SSH_ASKPASS");
    let desc = format!(
        "{cmd:?} cwd={:?} stdin[..200]={:?}",
        cmd.get_current_dir(),
        String::from_utf8_lossy(&stdin[..stdin.len().min(200)])
    );
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn");
    let mut sin = child.stdin.take().unwrap();
    let data = stdin.to_vec();
    let w = std::thread::spawn(move || {
        let _ = sin.write_all(&data); // child may exit early; ignore EPIPE
    });
    let mut sout = child.stdout.take().unwrap();
    let r = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = sout.read_to_end(&mut b);
        b
    });
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if start.elapsed() > TIMEOUT {
            let _ = child.kill();
            panic!("hook timed out after {TIMEOUT:?}: {desc}");
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    let _ = w.join();
    let out = r.join().unwrap();
    Run { stdout: String::from_utf8_lossy(&out).into_owned(), code: status.code().unwrap_or(-1) }
}

pub fn hook_cmd(program: &str, args: &[&str], home: &Path) -> Command {
    let mut c = Command::new(program);
    c.args(args)
        .current_dir(home)
        .env("HOME", home)
        .env("CLAUDE_PLUGIN_ROOT", plugin_root())
        .env_remove("GROK_PLUGIN_ROOT")
        .env_remove("GROK_PLUGIN_DATA");
    c
}

pub fn is_digit(b: u8) -> bool {
    b.is_ascii_digit()
}
pub fn is_hex(b: u8) -> bool {
    b.is_ascii_hexdigit()
}

/// Length of a UUID (8-4-4-4-12 hex) at the start of `s`, if any.
pub fn uuid_len(s: &[u8]) -> Option<usize> {
    const G: [usize; 5] = [8, 4, 4, 4, 12];
    let mut i = 0;
    for (n, g) in G.iter().enumerate() {
        if n > 0 {
            if s.get(i) != Some(&b'-') {
                return None;
            }
            i += 1;
        }
        if s.len() < i + g || !s[i..i + g].iter().all(|&b| is_hex(b)) {
            return None;
        }
        i += g;
    }
    Some(i)
}

/// Length of an ISO-8601 timestamp (YYYY-MM-DDTHH:MM:SS[.fff][Z|+hh:mm]) at start of `s`.
pub fn iso_len(s: &[u8]) -> Option<usize> {
    const P: &[u8] = b"dddd-dd-ddTdd:dd:dd";
    if s.len() < P.len() {
        return None;
    }
    for (c, p) in s.iter().zip(P) {
        let ok = if *p == b'd' { is_digit(*c) } else { c == p };
        if !ok {
            return None;
        }
    }
    let mut i = P.len();
    if s.get(i) == Some(&b'.') {
        i += 1;
        while s.get(i).is_some_and(|&b| is_digit(b)) {
            i += 1;
        }
    }
    if s.get(i) == Some(&b'Z') {
        i += 1;
    }
    Some(i)
}

/// Mask nondeterminism: ISO timestamps, UUIDs, 10+ digit runs (epoch s/ms/ns),
/// and the per-run temp root. Session ids are covered by the UUID rule; hooks
/// with other id shapes should extend this when ported.
pub fn mask(text: &str, root: &Path) -> String {
    let text = text.replace(root.to_str().unwrap(), "<ROOT>");
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < b.len() {
        if let Some(n) = iso_len(&b[i..]) {
            out.push_str("<TS>");
            i += n;
        } else if let Some(n) = uuid_len(&b[i..]) {
            out.push_str("<UUID>");
            i += n;
        } else if is_digit(b[i]) && (i == 0 || !is_digit(b[i - 1])) {
            let mut j = i;
            while j < b.len() && is_digit(b[j]) {
                j += 1;
            }
            if j - i >= 10 {
                out.push_str("<NUM>");
            } else {
                out.push_str(&text[i..j]);
            }
            i = j;
        } else {
            // copy one full UTF-8 char
            let ch = text[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// relative path -> masked content for every file under `root`.
pub fn snapshot(root: &Path) -> BTreeMap<String, String> {
    fn walk(dir: &Path, root: &Path, acc: &mut BTreeMap<String, String>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, acc);
            } else {
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                let body = String::from_utf8_lossy(&fs::read(&p).unwrap_or_default()).into_owned();
                acc.insert(rel, mask(&body, root));
            }
        }
    }
    let mut acc = BTreeMap::new();
    walk(root, root, &mut acc);
    acc
}

/// Run one fixture through both implementations and assert parity.
pub fn assert_fixture_parity(hook: &str, js: &Path, stdin: &[u8], label: &str) {
    let (jh, rh) = (TempDir::new(), TempDir::new());
    let mut jc = hook_cmd("node", &[js.to_str().unwrap()], &jh.0);
    jc.env("TONONE_HOOK_NAME", hook);
    let j = run_cmd(jc, stdin);
    let r = run_cmd(hook_cmd(BIN, &[hook], &rh.0), stdin);
    let (js_out, rs_out) = (mask(&j.stdout, &jh.0), mask(&r.stdout, &rh.0));
    assert_eq!(js_out, rs_out, "[{hook}/{label}] stdout differs");
    assert_eq!(j.code, r.code, "[{hook}/{label}] exit code differs");
    assert_eq!(snapshot(&jh.0), snapshot(&rh.0), "[{hook}/{label}] side-effect tree differs");
}

/// Every tests/fixtures/<hook>/*.json is one case. Fails if there are none.
pub fn assert_parity(hook: &str, js: &Path) {
    let dir = crate_dir().join("tests/fixtures").join(hook);
    let mut n = 0;
    let mut files: Vec<_> = fs::read_dir(&dir)
        .unwrap_or_else(|_| panic!("no fixtures dir {}", dir.display()))
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    for f in files {
        let label = f.file_name().unwrap().to_string_lossy().into_owned();
        assert_fixture_parity(hook, js, &fs::read(&f).unwrap(), &label);
        n += 1;
    }
    assert!(n > 0, "no *.json fixtures for {hook}");
}


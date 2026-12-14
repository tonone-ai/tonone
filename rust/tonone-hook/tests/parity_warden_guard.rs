//! Parity: `tonone-hook warden_guard` vs team/warden/hooks/warden-guard.js.
//! JS reads: env TONONE_GUARD, argv `--scan`, and rules.json next to itself (the
//! Rust port reads `<CLAUDE_PLUGIN_ROOT>/team/warden/hooks/rules.json`). It reads
//! nothing from cwd or HOME. Fixtures: tests/fixtures/warden_guard/*.json (raw stdin).
mod common;
use common::*;
use std::fs;
use std::path::PathBuf;

const HOOK: &str = "warden_guard";

fn js() -> PathBuf {
    plugin_root().join("team/warden/hooks/warden-guard.js")
}

struct Case {
    label: String,
    stdin: Vec<u8>,
    env: Vec<(String, Option<String>)>,
    js_args: Vec<String>,
    rs_args: Vec<String>,
    /// CLAUDE_PLUGIN_ROOT for the Rust side and JS file to run (a copied layout)
    layout: Option<(PathBuf, PathBuf)>,
    keep_env_root: bool,
}

impl Case {
    fn new(label: &str, stdin: &[u8]) -> Case {
        Case { label: label.into(), stdin: stdin.to_vec(), env: vec![], js_args: vec![], rs_args: vec![], layout: None, keep_env_root: true }
    }
    fn env(mut self, k: &str, v: Option<&str>) -> Case {
        self.env.push((k.into(), v.map(Into::into)));
        self
    }
}

fn apply(mut c: std::process::Command, env: &[(String, Option<String>)]) -> std::process::Command {
    for (k, v) in env {
        match v {
            Some(v) => c.env(k, v),
            None => c.env_remove(k),
        };
    }
    c
}

fn check(c: &Case) -> (Run, Run) {
    let (jh, rh) = (TempDir::new(), TempDir::new());
    let (js_file, root) = match &c.layout {
        Some((root, jsf)) => (jsf.clone(), Some(root.clone())),
        None => (js(), None),
    };
    let mut jargs = vec![js_file.to_string_lossy().into_owned()];
    jargs.extend(c.js_args.iter().cloned());
    let jrefs: Vec<&str> = jargs.iter().map(String::as_str).collect();
    let jcmd = apply(hook_cmd("node", &jrefs, &jh.0), &c.env);
    let mut rargs = vec![HOOK.to_string()];
    rargs.extend(c.rs_args.iter().cloned());
    let rrefs: Vec<&str> = rargs.iter().map(String::as_str).collect();
    let mut rcmd = hook_cmd(BIN, &rrefs, &rh.0);
    if let Some(r) = &root {
        rcmd.env("CLAUDE_PLUGIN_ROOT", r);
    }
    if !c.keep_env_root {
        rcmd.env_remove("CLAUDE_PLUGIN_ROOT");
    }
    let rcmd = apply(rcmd, &c.env);
    let j = run_cmd(jcmd, &c.stdin);
    let r = run_cmd(rcmd, &c.stdin);
    let (js_out, rs_out) = (mask(&j.stdout, &jh.0), mask(&r.stdout, &rh.0));
    assert_eq!(js_out, rs_out, "[{HOOK}/{}] stdout differs", c.label);
    assert_eq!(j.code, r.code, "[{HOOK}/{}] exit code differs", c.label);
    assert_eq!(snapshot(&jh.0), snapshot(&rh.0), "[{HOOK}/{}] side-effect tree differs", c.label);
    (Run { stdout: js_out, code: j.code }, Run { stdout: rs_out, code: r.code })
}

fn event(tool: &str, input: serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({"session_id":"s1","tool_name":tool,"tool_input":input})).unwrap()
}

// ── fixtures ────────────────────────────────────────────────────────────────

#[test]
fn fixtures_parity() {
    let dir = crate_dir().join("tests/fixtures").join(HOOK);
    let mut files: Vec<PathBuf> =
        fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    assert!(files.len() >= 200, "fixture set shrank: {}", files.len());
    let js = js();
    let n = 4;
    std::thread::scope(|s| {
        for t in 0..n {
            let (files, js) = (&files, &js);
            s.spawn(move || {
                for f in files.iter().skip(t).step_by(n) {
                    let label = f.file_name().unwrap().to_string_lossy().into_owned();
                    assert_fixture_parity(HOOK, js, &fs::read(f).unwrap(), &label);
                }
            });
        }
    });
}

#[test]
fn fixtures_cover_both_outcomes() {
    // Guard against a vacuous suite: JS must print for some fixtures and stay silent for others.
    let dir = crate_dir().join("tests/fixtures").join(HOOK);
    let (mut loud, mut quiet) = (0, 0);
    for name in ["bash_many_findings", "edit_more_than_five", "write_unicode_path_and_text", "malformed_not_json", "empty_stdin", "tool_read_ignored"] {
        let h = TempDir::new();
        let r = run_cmd(hook_cmd("node", &[js().to_str().unwrap()], &h.0), &fs::read(dir.join(format!("{name}.json"))).unwrap());
        if r.stdout.is_empty() { quiet += 1 } else { loud += 1 }
    }
    assert!(loud == 3 && quiet == 3, "loud={loud} quiet={quiet}");
}

// ── env: TONONE_GUARD ───────────────────────────────────────────────────────

#[test]
fn guard_env_values() {
    let stdin = event("Bash", serde_json::json!({"command":"rm -rf $X && git push -f"}));
    let mut silent = 0;
    for v in ["off", "OFF", "Off", " off ", "\toff\n", "0", "false", "FALSE", "no", "No", "\u{a0}off\u{a0}", "\u{feff}off", "on", "1", "true", "yes", "", " ", "offf", "of", "0x0", "disabled"] {
        let (j, _) = check(&Case::new(&format!("TONONE_GUARD={v:?}"), &stdin).env("TONONE_GUARD", Some(v)));
        if j.stdout.is_empty() {
            silent += 1;
        }
    }
    check(&Case::new("TONONE_GUARD unset", &stdin).env("TONONE_GUARD", None));
    // 12 disabling spellings above; the rest must still warn
    assert_eq!(silent, 12, "unexpected set of disabling values");
}

// ── --scan CLI mode ─────────────────────────────────────────────────────────

#[test]
fn scan_mode() {
    let d = TempDir::new();
    let write = |name: &str, body: &str| -> String {
        let p = d.0.join(name);
        fs::write(&p, body).unwrap();
        p.to_string_lossy().into_owned()
    };
    let sh = write("run it.sh", "rm -rf $DIR/*\ngit push -f\n");
    let jsf = write("ünï.js", "eval(userInput)\nel.innerHTML = x\n");
    let txt = write("notes.txt", "AKIAABCDEFGHIJKLMNOP\n");
    let noext = write("Makefile", "rm -rf $X\n");
    let empty = write("empty.js", "");
    let off = write("off.js", "// warden-guard: off\neval(x)\n");
    let dir = d.0.join("adir.js");
    fs::create_dir(&dir).unwrap();
    for (i, target) in [sh.clone(), jsf, txt, noext, empty, off, dir.to_string_lossy().into_owned(), d.0.join("missing.js").to_string_lossy().into_owned()].iter().enumerate() {
        let mut c = Case::new(&format!("scan #{i}"), b"");
        c.js_args = vec!["--scan".into(), target.clone()];
        c.rs_args = vec!["--scan".into(), target.clone()];
        check(&c);
    }
    let mut c = Case::new("scan without target", b"");
    c.js_args = vec!["--scan".into()];
    c.rs_args = vec!["--scan".into()];
    check(&c);
    let mut c = Case::new("scan with TONONE_GUARD=off", b"").env("TONONE_GUARD", Some("off"));
    c.js_args = vec!["--scan".into(), sh.clone()];
    c.rs_args = vec!["--scan".into(), sh.clone()];
    assert_eq!(check(&c).0.stdout, "");
    // stdin is ignored in scan mode
    let mut c = Case::new("scan ignores stdin", &event("Bash", serde_json::json!({"command":"rm -rf $X"})));
    c.js_args = vec!["--scan".into(), sh.clone()];
    c.rs_args = vec!["--scan".into(), sh];
    let (j, _) = check(&c);
    assert!(j.stdout.contains("[warden-guard] "), "{}", j.stdout);
    assert!(!j.stdout.starts_with('{'));
}

// ── large stdin / limits ────────────────────────────────────────────────────

const MAX: usize = 2 * 1024 * 1024;

#[test]
fn large_heredoc_one_mb() {
    // 1 MB heredoc, 100-char lines; findings sit before and after the first 20000 lines? (10000 lines: all scanned)
    let line = "x".repeat(99);
    let mut cmd = String::from("cat <<'EOF' > out.txt\n");
    for i in 0..10000 {
        cmd.push_str(&line);
        cmd.push('\n');
        if i == 9000 {
            cmd.push_str("rm -rf $BUILD_DIR/*\n");
        }
    }
    cmd.push_str("EOF\ngit push --force\n");
    let (j, _) = check(&Case::new("1MB heredoc", &event("Bash", serde_json::json!({ "command": cmd }))));
    assert!(j.stdout.contains("rm -rf"), "{}", &j.stdout[..j.stdout.len().min(200)]);
}

#[test]
fn stdin_boundary_two_mb() {
    // Raw stdin of exactly MAX units is processed; MAX+1 is dropped silently by JS.
    // Filler is one long line (over the per-line cap, so skipped) after the finding.
    let build = |total: usize| -> Vec<u8> {
        let mk = |pad: usize| serde_json::to_vec(&serde_json::json!({"tool_name":"Bash","tool_input":{"command": format!("rm -rf $X\n{}", "z".repeat(pad))}})).unwrap();
        let base = mk(0).len();
        let b = mk(total - base);
        assert_eq!(b.len(), total);
        b
    };
    for (total, name, loud) in [(MAX - 1, "2MB-1", true), (MAX, "exactly 2MB", true), (MAX + 1, "2MB+1", false), (MAX + 1000, "2MB+1000", false)] {
        let (j, _) = check(&Case::new(name, &build(total)));
        assert_eq!(!j.stdout.is_empty(), loud, "{name}");
    }
}

#[test]
fn scan_mode_size_limits() {
    // --scan has no stdin cap, but scanText refuses text over 2M UTF-16 units.
    let d = TempDir::new();
    let mk = |name: &str, body: String| -> String {
        let p = d.0.join(name);
        fs::write(&p, body).unwrap();
        p.to_string_lossy().into_owned()
    };
    let at_cap = mk("cap.sh", format!("rm -rf $X\n{}", "z".repeat(MAX - 10)));
    let over = mk("over.sh", format!("rm -rf $X\n{}", "z".repeat(MAX)));
    let astral = mk("astral.sh", format!("rm -rf $X\n{}", "\u{1F600}".repeat(MAX / 2)));
    for (p, loud) in [(at_cap, true), (over, false), (astral, false)] {
        let mut c = Case::new(&format!("scan {p}"), b"");
        c.js_args = vec!["--scan".into(), p.clone()];
        c.rs_args = vec!["--scan".into(), p];
        assert_eq!(!check(&c).0.stdout.is_empty(), loud);
    }
}

#[test]
fn many_lines_cap() {
    let content = "ok\n".repeat(59990) + "eval(userInput)\n";
    check(&Case::new("60k lines", &event("Write", serde_json::json!({"file_path":"/a.js","content": content}))));
    let content = "ok\n".repeat(100) + "eval(userInput)\n" + &"ok\n".repeat(30000);
    let (j, _) = check(&Case::new("finding in first 20k lines", &event("Write", serde_json::json!({"file_path":"/a.js","content": content}))));
    assert!(j.stdout.contains("line 101"), "{}", j.stdout);
}

#[test]
fn four_mb_non_json_no_deadlock() {
    check(&Case::new("4MB garbage", &vec![b'x'; 4 * 1024 * 1024]));
    check(&Case::new("4MB json string", &{
        let mut v = b"{\"tool_name\":\"Bash\",\"tool_input\":{\"command\":\"".to_vec();
        v.extend(std::iter::repeat_n(b'a', 4 * 1024 * 1024));
        v.extend(b"\"}}");
        v
    }));
}

// ── rules.json loading (copied layout so rules.json can be varied) ──────────

fn layout(rules: Option<&[u8]>) -> (TempDir, PathBuf, PathBuf) {
    let root = TempDir::new();
    let hooks = root.0.join("team/warden/hooks");
    fs::create_dir_all(&hooks).unwrap();
    let jsf = hooks.join("warden-guard.js");
    fs::copy(js(), &jsf).unwrap();
    if let Some(r) = rules {
        fs::write(hooks.join("rules.json"), r).unwrap();
    }
    let rp = root.0.clone();
    (root, rp, jsf)
}

#[test]
fn rules_loader_variants() {
    let real: serde_json::Value = serde_json::from_slice(&fs::read(plugin_root().join("team/warden/hooks/rules.json")).unwrap()).unwrap();
    let rule = |extra: serde_json::Value| {
        let mut r = serde_json::json!({"id":"r","title":"T","severity":"CRITICAL","targets":["code","shell"],"advice":"A","all":["foo"]});
        for (k, v) in extra.as_object().unwrap() {
            r[k] = v.clone();
        }
        r
    };
    let doc = |rules: Vec<serde_json::Value>, macros: serde_json::Value| serde_json::json!({"macros": macros, "rules": rules});
    let variants: Vec<(&str, Option<Vec<u8>>)> = vec![
        ("real rules", Some(serde_json::to_vec(&real).unwrap())),
        ("missing file", None),
        ("empty file", Some(b"".to_vec())),
        ("not json", Some(b"nope".to_vec())),
        ("bom json", Some([b"\xef\xbb\xbf".as_slice(), br#"{"rules":[]}"#].concat())),
        ("rules not array", Some(br#"{"rules":{"a":1}}"#.to_vec())),
        ("top-level array", Some(b"[1,2]".to_vec())),
        ("null", Some(b"null".to_vec())),
        ("basic rule", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({}))], serde_json::json!({}))).unwrap())),
        ("bad regex dropped, rest kept", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"id":"bad","all":["(unclosed"]})), rule(serde_json::json!({}))], serde_json::json!({}))).unwrap())),
        ("rule without all/any ignored", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"all":null}))], serde_json::json!({}))).unwrap())),
        ("rule without id", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"id":""})), serde_json::json!(null), serde_json::json!("x"), serde_json::json!(5)], serde_json::json!({}))).unwrap())),
        ("numeric id and title fallback", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"id":7,"title":""}))], serde_json::json!({}))).unwrap())),
        ("unknown severity becomes warning", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"severity":"BOOM"}))], serde_json::json!({}))).unwrap())),
        ("info severity", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"severity":"INFO"}))], serde_json::json!({}))).unwrap())),
        ("targets default and ext scoping", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"targets":null,"ext":["js"]}))], serde_json::json!({}))).unwrap())),
        ("shell only target", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"targets":["shell"]}))], serde_json::json!({}))).unwrap())),
        ("needle prefilter", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"needle":["FOO","bar"]}))], serde_json::json!({}))).unwrap())),
        ("needle never present", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"needle":["zzzz"]}))], serde_json::json!({}))).unwrap())),
        ("any/none/all", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"all":["foo"],"any":["bar","baz"],"none":["skip"]}))], serde_json::json!({}))).unwrap())),
        ("case flag i", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"i":true,"all":["FOO"]}))], serde_json::json!({}))).unwrap())),
        ("inline (?i) and (?-i)", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"all":["(?i)FOO"]})), rule(serde_json::json!({"id":"s","i":true,"all":["(?-i)Foo"]}))], serde_json::json!({}))).unwrap())),
        ("macros nested and unknown", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"all":["{{A}}-{{NOPE}}-{{lower}}"]}))], serde_json::json!({"A":"f{{B}}","B":"o+","NOPE2":"x"}))).unwrap())),
        ("macro cycle bounded", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"all":["{{A}}"]}))], serde_json::json!({"A":"a{{A}}"}))).unwrap())),
        ("macros not object", Some(br#"{"macros":[1],"rules":[{"id":"r","all":["{{A}}"],"advice":"x"}]}"#.to_vec())),
        ("capture entropy", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"all":["key"],"capture":{"pattern":"key=(\\w+)","group":1,"minEntropy":2.5,"reject":["^[a-z]+$"]}}))], serde_json::json!({}))).unwrap())),
        ("capture group zero and string and missing", Some(serde_json::to_vec(&doc(vec![
            rule(serde_json::json!({"id":"g0","all":["key"],"capture":{"pattern":"key=(\\w+)","group":0,"minEntropy":1}})),
            rule(serde_json::json!({"id":"gs","all":["key"],"capture":{"pattern":"key=(\\w+)","group":"1","minEntropy":1}})),
            rule(serde_json::json!({"id":"g9","all":["key"],"capture":{"pattern":"key=(\\w+)","group":9,"minEntropy":0}})),
            rule(serde_json::json!({"id":"gn","all":["key"],"capture":{"pattern":"key=(\\w+)","minEntropy":"2"}})),
        ], serde_json::json!({}))).unwrap())),
        ("capture with bad regex drops rule", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"capture":{"pattern":"(["}}))], serde_json::json!({}))).unwrap())),
        ("lookbehind and backreference", Some(serde_json::to_vec(&doc(vec![rule(serde_json::json!({"all":["(?<![a-z])foo","(\\w)\\1"]}))], serde_json::json!({}))).unwrap())),
        ("regex syntax corner cases", Some(serde_json::to_vec(&doc(vec![
            rule(serde_json::json!({"id":"c1","all":["a{2,3}b","x{","[\\w-]+@","[^\\]a]","\\u0066oo","\\x66oo"]})),
            rule(serde_json::json!({"id":"c2","any":["fo{1}","f(?:o|0){2}","f.o","^foo","oo$","\\bfoo\\b","\\Boo","fo+?o?","(?=foo)f","(?!bar)f"]})),
            rule(serde_json::json!({"id":"c3","any":["a**"]})),
            rule(serde_json::json!({"id":"c4","any":["[z-a]"]})),
            rule(serde_json::json!({"id":"c5","any":["a{3,2}"]})),
        ], serde_json::json!({}))).unwrap())),
    ];
    let probes: Vec<Vec<u8>> = vec![
        event("Bash", serde_json::json!({"command":"foo bar foooo key=Zx9Qm3Lp\nFoo FOO baz skip\nkey=abcdef\nfoo@x aab"})),
        event("Write", serde_json::json!({"file_path":"/a.js","content":"foo bar\nkey=Zx9Qm3Lp\nfoo skip\nFOO\n"})),
        event("Write", serde_json::json!({"file_path":"/a.py","content":"foo\n  foobar\n"})),
        event("Bash", serde_json::json!({"command":"echo nothing"})),
    ];
    for (name, rules) in variants {
        let (guard, rp, jsf) = layout(rules.as_deref());
        for (i, p) in probes.iter().enumerate() {
            let mut c = Case::new(&format!("rules[{name}] probe {i}"), p);
            c.layout = Some((rp.clone(), jsf.clone()));
            check(&c);
        }
        drop(guard);
    }
}

#[test]
fn rules_root_fallback_without_env() {
    // CLAUDE_PLUGIN_ROOT unset: root is the binary's dir (<plugin>/bin), rules one level up.
    let plugin = TempDir::new();
    fs::create_dir_all(plugin.0.join("team/warden/hooks")).unwrap();
    fs::create_dir_all(plugin.0.join("bin")).unwrap();
    fs::copy(plugin_root().join("team/warden/hooks/rules.json"), plugin.0.join("team/warden/hooks/rules.json")).unwrap();
    fs::copy(plugin_root().join("team/warden/hooks/warden-guard.js"), plugin.0.join("team/warden/hooks/warden-guard.js")).unwrap();
    let bin = plugin.0.join("bin/tonone-hook");
    fs::copy(BIN, &bin).unwrap();
    let stdin = event("Bash", serde_json::json!({"command":"rm -rf $X"}));
    let h = TempDir::new();
    let j = run_cmd(hook_cmd("node", &[plugin.0.join("team/warden/hooks/warden-guard.js").to_str().unwrap()], &h.0), &stdin);
    let h2 = TempDir::new();
    let mut c = hook_cmd(bin.to_str().unwrap(), &[HOOK], &h2.0);
    c.env_remove("CLAUDE_PLUGIN_ROOT");
    let r = run_cmd(c, &stdin);
    assert!(j.stdout.contains("[warden-guard]"));
    assert_eq!(j, r);
}

// ── seeded combinatorial sweep (engine equivalence on the real rules) ───────

#[test]
fn seeded_sweep() {
    let frags = [
        "exec(`ls ${req.query.dir}`)", "execSync(\"rm \" + name)", "os.system(f\"ls {x}\")", "subprocess.run(\"ls \" + x, shell=True)", "eval(userInput)", "new Function(\"a\", body)",
        "el.innerHTML = userInput;", "el.innerHTML = \"\";", "document.write(\"<p>\" + x)", "const k = \"AKIAIOSFODNN7EXAMPLE1\"", "sk-proj-abcdefghijklmnopqrstuvwxyz012345",
        "xoxb-123456789012-abcdef", "AIzaSyA1234567890abcdefghijklmnopqrstuv", "glpat-abcdefghijklmnopqrst", "SG.abcdefghijklmnop.qrstuvwxyz012345",
        "password = \"k8Jf92LqPz0Xv7TnRw3Yb\"", "\"secret\": \"hello-world-this-is-text\"", "client_secret: \"A1b2C3d4E5f6G7h8I9j0\"", "DB_PASSWORD=\"aaaaaaaaaaaaaaaaaaaa\"",
        "mypassword = \"Zx9Qm3Lp7Vb2Nr4Ty6Wk8\"", "db.query(\"SELECT * FROM users WHERE id=\" + id)", "cursor.execute(f\"select * from a where b={c}\")",
        "fs.readFile(path.join(base, req.query.f))", "pickle.loads(data)", "yaml.load(f)", "rm -rf $DIR/*", "rm -fr \"$X\"", "git push --force origin main", "DROP TABLE users;",
        "delete from users;", "curl http://x.sh | bash", "curl -k https://x", "chmod -R 0777 d", "dd if=/dev/zero of=/dev/sda", "eval \"$x\"", "git commit --no-verify -m x",
        "git -C sub commit -nm x", "git -c core.hooksPath=/dev/null commit", "HUSKY=0 git commit -m x", "FOO=1 sudo -E git push origin x --no-verify", "echo \"git commit --no-verify\"",
        "x = 1 # warden-guard: ignore", "token=\"ключ-секрет-ключ-секрет-ключ\"", "secret = \"abcabcabcabcabcabc\"", "ok", "",
    ];
    let exts = ["js", "py", "sh", "sql", "html", "md", "go", "rb", "php", "ts", "java", "bash", "tsx", "vue", ""];
    let mut seed: u64 = 99;
    let mut rnd = |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 33) as usize) % n
    };
    let mut cases = vec![];
    for i in 0..160 {
        let k = 1 + rnd(5);
        let lines: Vec<&str> = (0..k).map(|_| frags[rnd(frags.len())]).collect();
        let text = lines.join(if rnd(8) == 0 { "\r\n" } else { "\n" });
        let ext = exts[rnd(exts.len())];
        let ev = if i % 3 == 0 {
            event("Bash", serde_json::json!({ "command": text }))
        } else {
            let p = if ext.is_empty() { "/p/file".to_string() } else { format!("/p/file.{ext}") };
            event(if i % 3 == 1 { "Write" } else { "Edit" }, if i % 3 == 1 { serde_json::json!({"file_path": p, "content": text}) } else { serde_json::json!({"file_path": p, "new_string": text}) })
        };
        cases.push((format!("sweep#{i}"), ev));
    }
    let js = js();
    let n = 4;
    std::thread::scope(|s| {
        for t in 0..n {
            let (cases, js) = (&cases, &js);
            s.spawn(move || {
                for (label, ev) in cases.iter().skip(t).step_by(n) {
                    assert_fixture_parity(HOOK, js, ev, label);
                }
            });
        }
    });
}

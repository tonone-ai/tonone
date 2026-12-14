//! Port of elephant/hooks/elephant-changelog-guard.js (PreToolUse, Bash).
//! Advisory only: on `gh pr create` with elephant active and CHANGELOG.md not staged,
//! prints a reminder to stderr. stdout empty, exit 0 always.
//! Quirk kept: JS reads only `data.input.command` (never `tool_input`).

use super::elephant_autorecord::{is_word, js_space, js_string, js_trim, js_truthy};
use serde_json::Value;
use std::io::Write;
use std::process::{Command, Stdio};

const MSG: &str = "elephant: CHANGELOG.md not staged. If this PR has a user-visible change, run /elephant changelog before pushing. Skip for trivial/internal-only changes.\n";

/// `/\bgh\s+pr\s+create\b/.test(command)`
fn is_pr_create(s: &str) -> bool {
    let c: Vec<char> = s.chars().collect();
    'outer: for p in 0..c.len() {
        if c[p] != 'g' || c.get(p + 1) != Some(&'h') || (p > 0 && is_word(c[p - 1])) {
            continue;
        }
        let mut i = p + 2;
        for word in ["pr", "create"] {
            let st = i;
            while i < c.len() && js_space(c[i]) {
                i += 1;
            }
            if i == st {
                continue 'outer;
            }
            for w in word.chars() {
                if c.get(i) != Some(&w) {
                    continue 'outer;
                }
                i += 1;
            }
        }
        if !c.get(i).is_some_and(|x| is_word(*x)) {
            return true;
        }
    }
    false
}

fn changelog_staged() -> bool {
    // execSync default stdio: git's stderr is inherited (shows through), stdout captured
    let Ok(o) = Command::new("git")
        .args(["diff", "--cached", "--name-only"])
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
    else {
        return false;
    };
    // execSync: nonzero exit or output over maxBuffer (1 MiB) throws -> false
    if !o.status.success() || o.stdout.len() > 1024 * 1024 {
        return false;
    }
    String::from_utf8_lossy(&o.stdout)
        .split('\n')
        .any(|f| js_trim(f).to_lowercase() == "changelog.md")
}

pub fn run(event: &Value) {
    // (data.input && data.input.command) || ""
    let command = event
        .get("input")
        .filter(|i| js_truthy(i))
        .and_then(|i| i.get("command"))
        .filter(|c| js_truthy(c));
    let Some(command) = command else { return };
    if !is_pr_create(&js_string(command)) {
        return;
    }
    let Ok(cwd) = std::env::current_dir() else { return };
    if !cwd.join("ELEPHANT.md").exists() && !cwd.join(".elephant").join("memory.md").exists() {
        return;
    }
    if changelog_staged() {
        return;
    }
    let _ = std::io::stderr().write_all(MSG.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pr_create_matching() {
        assert!(is_pr_create("gh pr create --fill"));
        assert!(is_pr_create("x && gh \t pr\ncreate"));
        assert!(is_pr_create("gh pr create-x"));
        assert!(!is_pr_create("xgh pr create"));
        assert!(!is_pr_create("gh pr created"));
        assert!(!is_pr_create("gh pr"));
    }
}

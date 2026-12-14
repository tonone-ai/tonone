//! Port of hooks/host.js: which agent CLI is running this hook?
//! Grok Build aliases CLAUDE_PLUGIN_ROOT, so its own variables are checked first.

use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Host {
    Grok,
    Claude,
    Other,
}

fn truthy(v: Option<String>) -> bool {
    v.is_some_and(|s| !s.is_empty())
}

/// Testable core; `get` looks up an env var.
pub fn host_with(get: impl Fn(&str) -> Option<String>) -> Host {
    if truthy(get("GROK_PLUGIN_ROOT")) || truthy(get("GROK_PLUGIN_DATA")) {
        Host::Grok
    } else if get("CLAUDECODE").as_deref() == Some("1") || truthy(get("CLAUDE_CODE_ENTRYPOINT")) {
        Host::Claude
    } else {
        Host::Other
    }
}

pub fn host() -> Host {
    host_with(|k| std::env::var(k).ok())
}

pub fn is_claude_host() -> bool {
    host() == Host::Claude
}

/// Exit 0 silently unless running inside Claude Code.
#[allow(dead_code)] // first caller lands in T3 (SessionStart hooks)
pub fn claude_only() {
    if !is_claude_host() {
        crate::event::emit("", 0);
    }
}

/// CLAUDE_PLUGIN_ROOT if set and non-empty, else the binary's parent dir.
#[allow(dead_code)] // first caller lands in T2
pub fn plugin_root() -> PathBuf {
    match std::env::var_os("CLAUDE_PLUGIN_ROOT") {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        // Installed layout is <plugin root>/bin/tonone-hook, so the root is two levels up.
        _ => std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().and_then(|bin| bin.parent()).map(PathBuf::from))
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(pairs: &'static [(&str, &str)]) -> Host {
        host_with(|k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string()))
    }

    #[test]
    fn detects() {
        assert_eq!(h(&[("CLAUDECODE", "1")]), Host::Claude);
        assert_eq!(h(&[("CLAUDE_CODE_ENTRYPOINT", "cli")]), Host::Claude);
        assert_eq!(h(&[("CLAUDECODE", "0")]), Host::Other);
        assert_eq!(h(&[("CLAUDE_CODE_ENTRYPOINT", "")]), Host::Other);
        assert_eq!(h(&[]), Host::Other);
    }

    #[test]
    fn grok_wins() {
        assert_eq!(h(&[("GROK_PLUGIN_ROOT", "/x"), ("CLAUDECODE", "1")]), Host::Grok);
        assert_eq!(h(&[("GROK_PLUGIN_DATA", "/x"), ("CLAUDECODE", "1")]), Host::Grok);
    }
}

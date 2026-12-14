//! Hook registry. To add a hook: `mod my_hook;` + one REGISTRY line.
//! A hook is `fn(&Value)`: it receives the parsed event (Null if unparseable),
//! and either returns (exit 0, no output) or calls `crate::event::emit(stdout, code)`.

use serde_json::Value;

mod noop;
mod apex_decisions;
mod elephant_recall;
mod elephant_engrave;
mod session_tracker;
mod agent_tracker;
mod statusline_setup;
mod star_ask;
mod onboard;
mod notify;
mod warden_guard;
mod apex_guard;
mod elephant_changelog_guard;
mod elephant_autorecord;
mod elephant_version_guard;
mod pr_attribution;
mod form_design_lint;

pub type HookFn = fn(&Value);

const REGISTRY: &[(&str, HookFn)] = &[
    ("noop", noop::run),
    ("apex_decisions", apex_decisions::run),
    ("elephant_recall", elephant_recall::run),
    ("elephant_engrave", elephant_engrave::run),
    ("session_tracker", session_tracker::run),
    ("agent_tracker", agent_tracker::run),
    ("statusline_setup", statusline_setup::run),
    ("star_ask", star_ask::run),
    ("onboard", onboard::run),
    ("notify", notify::run),
    ("warden_guard", warden_guard::run),
    ("apex_guard", apex_guard::run),
    ("elephant_changelog_guard", elephant_changelog_guard::run),
    ("elephant_autorecord", elephant_autorecord::run),
    ("elephant_version_guard", elephant_version_guard::run),
    ("pr_attribution", pr_attribution::run),
    ("form_design_lint", form_design_lint::run),
];

pub fn find(name: &str) -> Option<HookFn> {
    REGISTRY.iter().find(|(n, _)| *n == name).map(|(_, f)| *f)
}

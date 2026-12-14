//! Port of hooks/tonone-statusline-setup.js (SessionStart).
//! `tonone-hook statusline_setup [--yes|--never]`. Always exits 0.
//! Writes ~/.claude/settings.json: never replaces a foreign statusLine, leaves
//! unreadable settings untouched.

pub(super) mod jsjson;

use crate::{event::emit, host};
use jsjson::{J, stringify, truthy};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(PartialEq)]
enum Slot {
    Empty,
    Ours,
    Foreign,
    Unreadable,
}

#[derive(PartialEq)]
enum Install {
    Installed,
    Present,
    Foreign,
    Unreadable,
}

/// A JS exception: the whole hook ends silently with exit 0.
struct Thrown;

struct Ctx {
    state_dir: PathBuf,
    settings: PathBuf,
    command: String,
    setup_file: String,
}

fn env_nonempty(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

pub(super) fn plugin_root_dir() -> PathBuf {
    host::plugin_root()
}

/// `__dirname` of the JS hook: plugin root (symlinks resolved, as node does) + hooks.
fn hooks_dir() -> PathBuf {
    let root = plugin_root_dir();
    fs::canonicalize(&root).unwrap_or(root).join("hooks")
}

fn ctx() -> Ctx {
    let dir = hooks_dir();
    Ctx {
        state_dir: env_nonempty("TONONE_CONFIG_DIR").unwrap_or_else(|| home().join(".config").join("tonone")),
        settings: env_nonempty("CLAUDE_CONFIG_DIR")
            .unwrap_or_else(|| home().join(".claude"))
            .join("settings.json"),
        command: format!("node \"{}\"", dir.join("tonone-statusline.js").display()),
        setup_file: dir.join("tonone-statusline-setup.js").display().to_string(),
    }
}

/// JS `String.prototype.trim`: Rust's White_Space plus U+FEFF.
fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

fn read_state(c: &Ctx) -> String {
    match fs::read(c.state_dir.join("statusline")) {
        Ok(b) => js_trim(&String::from_utf8_lossy(&b)).to_string(),
        Err(_) => String::new(),
    }
}

fn write_state(c: &Ctx, value: &str) {
    if fs::create_dir_all(&c.state_dir).is_ok() {
        let _ = fs::write(c.state_dir.join("statusline"), format!("{value}\n"));
    }
}

/// Read + parse settings.json. Err(true) = ENOENT, Err(false) = any other failure.
fn read_settings(path: &Path) -> Result<J, bool> {
    match fs::read(path) {
        Ok(b) => jsjson::parse(&String::from_utf8_lossy(&b)).ok_or(false),
        Err(e) => Err(e.kind() == std::io::ErrorKind::NotFound),
    }
}

fn slot(c: &Ctx) -> Result<Slot, Thrown> {
    let settings = match read_settings(&c.settings) {
        Ok(s) => s,
        Err(enoent) => return Ok(if enoent { Slot::Empty } else { Slot::Unreadable }),
    };
    // `settings.statusLine` on null throws; on other primitives/arrays it is undefined.
    if settings == J::Null {
        return Err(Thrown);
    }
    let cmd = settings.get("statusLine").and_then(|s| s.get("command"));
    Ok(match cmd {
        Some(v) if truthy(v) => {
            if *v == J::Str(c.command.clone()) {
                Slot::Ours
            } else {
                Slot::Foreign
            }
        }
        _ => Slot::Empty,
    })
}

fn install(c: &Ctx) -> Result<Install, Thrown> {
    match slot(c)? {
        Slot::Ours => return Ok(Install::Present),
        Slot::Foreign => return Ok(Install::Foreign),
        Slot::Unreadable => return Ok(Install::Unreadable),
        Slot::Empty => {}
    }
    let mut settings = read_settings(&c.settings).unwrap_or_else(|_| J::Obj(Vec::new()));
    let status = J::Obj(vec![
        ("type".into(), J::Str("command".into())),
        ("command".into(), J::Str(c.command.clone())),
    ]);
    match &mut settings {
        J::Obj(m) => jsjson::set(m, "statusLine", status),
        // Property set on an array is dropped by JSON.stringify (JS quirk, replicated).
        J::Arr(_) => {}
        // Strict mode: assigning a property on a primitive throws.
        _ => return Err(Thrown),
    }
    let dir = c.settings.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir).map_err(|_| Thrown)?;
    fs::write(&c.settings, stringify(&settings, true) + "\n").map_err(|_| Thrown)?;
    Ok(Install::Installed)
}

fn env_truthy(k: &str) -> bool {
    std::env::var_os(k).is_some_and(|v| !v.is_empty())
}

fn main_inner(args: &[String], c: &Ctx) -> Result<String, Thrown> {
    if args.iter().any(|a| a == "--never") {
        write_state(c, "never");
        return Ok("tonone: status bar offer turned off\n".into());
    }
    if args.iter().any(|a| a == "--yes") {
        let r = install(c)?;
        if matches!(r, Install::Installed | Install::Present) {
            write_state(c, "on");
        }
        return Ok(match r {
            Install::Installed => "tonone: status bar installed (restart Claude Code to see it)\n",
            Install::Present => "tonone: status bar already installed\n",
            _ => "tonone: you already have a statusLine, left unchanged\n",
        }
        .into());
    }

    if env_truthy("CI") || std::env::var("TONONE_STATUSLINE").as_deref() == Ok("0") {
        return Ok(String::new());
    }
    if read_state(c) == "never" {
        return Ok(String::new());
    }

    // Default on. Only ever into an empty slot; never replace a foreign one.
    match install(c)? {
        Install::Foreign => {
            write_state(c, "never");
            Ok(String::new())
        }
        Install::Installed => {
            write_state(c, "on");
            let msg = format!(
                "tonone: status bar installed (git branch, active agents, context use); \
                 restart Claude Code to see it. To remove it and stop this:  ! node {} \
                 --never   (or set TONONE_STATUSLINE=0)",
                jsjson::quote(&c.setup_file)
            );
            Ok(format!("{{\"systemMessage\":{}}}", jsjson::quote(&msg)))
        }
        _ => Ok(String::new()),
    }
}

pub fn run(_event: &Value) {
    host::claude_only();
    let args: Vec<String> = std::env::args().skip(2).collect();
    let out = main_inner(&args, &ctx()).unwrap_or_default();
    emit(&out, 0);
}

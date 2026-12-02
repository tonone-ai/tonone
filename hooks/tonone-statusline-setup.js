#!/usr/bin/env node
"use strict";

// tonone-statusline-setup — SessionStart hook
// Installs the tonone status bar by default, unless the user opted out.
//
//   node tonone-statusline-setup.js --yes     install, remember "on"
//   node tonone-statusline-setup.js --never   remember "never" (opt out)
//
// State file ~/.config/tonone/statusline holds on | never.
// It never replaces a statusLine the user already has, and it leaves
// unreadable settings untouched. Never blocks the session on any error.
//
// TONONE_STATUSLINE=0 opts out. Skipped when CI is set.

const fs = require("fs");
const os = require("os");
const path = require("path");

const STATE_DIR =
  process.env.TONONE_CONFIG_DIR || path.join(os.homedir(), ".config", "tonone");
const STATE_FILE = path.join(STATE_DIR, "statusline");
const SCRIPT = path.join(__dirname, "tonone-statusline.js");
const COMMAND = `node "${SCRIPT}"`;

function settingsPath() {
  const dir =
    process.env.CLAUDE_CONFIG_DIR || path.join(os.homedir(), ".claude");
  return path.join(dir, "settings.json");
}

function readState() {
  try {
    return fs.readFileSync(STATE_FILE, "utf8").trim();
  } catch {
    return "";
  }
}

function writeState(value) {
  try {
    fs.mkdirSync(STATE_DIR, { recursive: true });
    fs.writeFileSync(STATE_FILE, value + "\n");
  } catch {}
}

// "empty" | "ours" | "foreign" | "unreadable"
function slot() {
  let settings;
  try {
    settings = JSON.parse(fs.readFileSync(settingsPath(), "utf8"));
  } catch (e) {
    return e.code === "ENOENT" ? "empty" : "unreadable";
  }
  const cmd = settings.statusLine && settings.statusLine.command;
  if (!cmd) return "empty";
  return cmd === COMMAND ? "ours" : "foreign";
}

// Returns "installed" | "present" | "foreign" | "unreadable".
function install() {
  const s = slot();
  if (s !== "empty") return s === "ours" ? "present" : s;
  const file = settingsPath();
  let settings = {};
  try {
    settings = JSON.parse(fs.readFileSync(file, "utf8"));
  } catch {}
  settings.statusLine = { type: "command", command: COMMAND };
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify(settings, null, 2) + "\n");
  return "installed";
}

const INSTALLED =
  "tonone: status bar installed (git branch, active agents, context use); " +
  "restart Claude Code to see it. To remove it and stop this:  ! node " +
  JSON.stringify(__filename) +
  " --never   (or set TONONE_STATUSLINE=0)";

function main(argv, env) {
  if (argv.includes("--never")) {
    writeState("never");
    console.log("tonone: status bar offer turned off");
    return;
  }
  if (argv.includes("--yes")) {
    const r = install();
    if (r === "installed" || r === "present") writeState("on");
    console.log(
      r === "installed"
        ? "tonone: status bar installed (restart Claude Code to see it)"
        : r === "present"
          ? "tonone: status bar already installed"
          : "tonone: you already have a statusLine, left unchanged",
    );
    return;
  }

  if (env.CI || env.TONONE_STATUSLINE === "0") return;

  const state = readState();
  if (state === "never") return;

  // Default on. Only ever into an empty slot; never replace a foreign one.
  const r = install();
  if (r === "foreign") {
    writeState("never");
    return;
  }
  if (r !== "installed") return;
  writeState("on");
  process.stdout.write(JSON.stringify({ systemMessage: INSTALLED }));
}

if (require.main === module) {
  require("./host").claudeOnly();
  try {
    main(process.argv.slice(2), process.env);
  } catch {}
  process.exit(0);
}

module.exports = { main, slot, INSTALLED };

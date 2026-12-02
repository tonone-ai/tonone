"use strict";

// host — which agent CLI is running this hook?
//
// The plugin's hooks.json is read by other hosts that accept Claude Code's
// plugin format (Grok Build, Copilot CLI). A few SessionStart hooks only make
// sense inside Claude Code: they write ~/.claude/settings.json or
// .claude/settings.local.json, or print Claude-specific advice. Those call
// claudeOnly() from their entry point and exit silently anywhere else.
//
// Claude Code exports CLAUDECODE=1 and CLAUDE_CODE_ENTRYPOINT to its children.
// Grok Build also aliases CLAUDE_PLUGIN_ROOT, so its own variables are checked
// first.

function isClaudeHost(env = process.env) {
  if (env.GROK_PLUGIN_ROOT || env.GROK_PLUGIN_DATA) return false;
  return env.CLAUDECODE === "1" || Boolean(env.CLAUDE_CODE_ENTRYPOINT);
}

function claudeOnly(env = process.env) {
  if (!isClaudeHost(env)) process.exit(0);
}

module.exports = { isClaudeHost, claudeOnly };

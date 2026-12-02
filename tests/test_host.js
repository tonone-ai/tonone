"use strict";
const test = require("node:test");
const assert = require("node:assert");
const { isClaudeHost } = require("../hooks/host.js");

test("Claude Code is recognised", () => {
  assert.ok(isClaudeHost({ CLAUDECODE: "1" }));
  assert.ok(isClaudeHost({ CLAUDE_CODE_ENTRYPOINT: "cli" }));
});

test("other hosts are not, even with Claude-compat aliases", () => {
  assert.ok(!isClaudeHost({}));
  assert.ok(!isClaudeHost({ CLAUDE_PLUGIN_ROOT: "/x" }));
  assert.ok(
    !isClaudeHost({ GROK_PLUGIN_ROOT: "/x", CLAUDE_PLUGIN_ROOT: "/x" }),
  );
  assert.ok(!isClaudeHost({ GROK_PLUGIN_DATA: "/x", CLAUDECODE: "1" }));
});

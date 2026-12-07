#!/usr/bin/env node
"use strict";

// apex-guard — PreToolUse hook (Bash, Edit, MultiEdit, Write, NotebookEdit)
//
// Opt-in, session-scoped guardrail against destructive accidents. Inert until
// armed by `/apex-guard`, which writes `.claude/tonone-guard.json`.
//
// HONESTY: this is ADVISORY STRING MATCHING. It is trivially bypassable —
// aliases, wrapper scripts, `eval`, base64, `sh -c` payloads, other tools,
// other editors, a different cwd. It is not a security boundary. It exists to
// catch the "oops, wrong command" accident, not an adversary. Freeze mode
// constrains the file-edit tools only; Bash is NOT constrained by it.
//
// Modes (from the state file):
//   careful  Bash commands that look destructive -> `ask` (user confirms), and
//            a small catastrophic tier (rm -rf /, fork bomb, dd to a disk) -> `deny`.
//   freeze   Edit/MultiEdit/Write/NotebookEdit outside the frozen dir -> `deny`.
//
// Two rules aimed at the model taking a shortcut rather than fixing the
// problem (both `ask`, never `deny`; the user's confirmation is the escape):
//   - careful, Bash: bypassing git hooks. `--no-verify` on commit/push/merge/
//     am/rebase/pull, `-n` on commit, `core.hooksPath` overrides (`-c` or
//     `git config`), `HUSKY=0` / `HUSKY_SKIP_HOOKS=` / `SKIP=` on a git command.
//     A flag inside a quoted string is not a flag: `git commit -m "fix
//     --no-verify docs"` passes. The scan is a regex over one shell segment,
//     NOT a shell parser: it does not follow variables, aliases, `sh -c`,
//     `eval`, or heredoc bodies, and is a guardrail, not proof. Anything it
//     cannot read cleanly (unbalanced quote) is allowed.
//   - careful, Edit/MultiEdit/Write: loosening a lint/type config to make a
//     failing check pass. Only the lines an edit ADDS (or, for tsconfig strict
//     flags, REMOVES) are inspected: rule set to off/0, new ignore lists,
//     `"strict": false`-style flags. Tightening, reformatting and unrelated
//     edits pass; a brand-new config file passes. Bare rule codes added to an
//     existing multi-line `ignore = [...]` array can be missed.
//
// Contract: print a PreToolUse decision JSON and exit 0, or print nothing and
// exit 0 (allow, leaving the user's normal permission prompts untouched). We
// never emit "allow". Every error path — bad JSON, unreadable state, timeout —
// fails open: no output, exit 0.
//
// State file `.claude/tonone-guard.json`:
//   {"version":1,"careful":true,"freeze":"/abs/dir"|null,
//    "session_id":null|"...","armed_at":"ISO-8601"}
// Located via CLAUDE_PROJECT_DIR, else by walking up from the input `cwd`
// (max 20 levels). Session scoping: `session_id: null` means armed-but-unbound;
// the first hook call that sees it binds it to that call's session_id (atomic
// rewrite, best-effort). A file bound to another session is stale and ignored
// (and best-effort deleted). Files older than 24h are ignored too.
//
// Disable: TONONE_GUARD=off or TONONE_APEX_GUARD=off (also 0, false, no).
//
// Manual use:
//   node apex-guard.js --check '{"tool_name":"Bash","tool_input":{"command":"git reset --hard"},"cwd":"."}'
//   echo '<hook json>' | node apex-guard.js
//   node apex-guard.js --status

const fs = require("fs");
const path = require("path");

const STATE_REL = path.join(".claude", "tonone-guard.json");
const STDIN_TIMEOUT_MS = 3000;
const MAX_WALK = 20;
const MAX_STATE_BYTES = 64 * 1024;
const MAX_CONFIG_BYTES = 1024 * 1024;
const MAX_AGE_MS = 24 * 60 * 60 * 1000;
const WRITE_TOOLS = new Set(["Edit", "MultiEdit", "Write", "NotebookEdit"]);

// ── Rules (data) ─────────────────────────────────────────────────────────────
// `re` runs on the whole command string. `unless` (optional) vetoes a match.
// rm is handled separately (see checkRm) because it needs per-target logic.

const SEG = "[^;&|\\n]"; // stay inside one shell segment

// Git-hook-bypass building blocks. QSEG walks one shell segment, treating a
// quoted string as a single unit, so a flag inside quotes is never seen.
// CMD_START anchors at a command position (start, or after an UNQUOTED ; & | (
// or newline, past env assignments and wrappers): everything before it must be
// balanced quoted/plain text, so `echo "x; git commit --no-verify"` passes and
// an unbalanced quote makes the rule fail open.
const QSEG = `(?:[^"'\\n;&|]|"(?:\\\\.|[^"\\\\])*"|'[^']*')*`;
const CMD_LEAD = `^(?:[^"'\\\\]|\\\\.|"(?:\\\\.|[^"\\\\])*"|'[^']*')*?(?:^|[;&|(\\n])\\s*`;
const CMD_START = `${CMD_LEAD}(?:(?:[A-Za-z_]\\w*=\\S*|env|sudo|command|nohup|time)\\s+)*`;
const GIT_OPTS = `(?:-[cC]\\s+(?:"[^"]*"|'[^']*'|\\S+)\\s+|--[\\w-]+(?:=\\S+)?\\s+|-[pP]\\s+)*`;
const SKIP_ENV = `(?:HUSKY=0(?![\\w.])|HUSKY_SKIP_HOOKS=\\S+|SKIP=\\S+)`;

const RULES = [
  // deny tier
  {
    id: "forkbomb",
    decision: "deny",
    re: /:\s*\(\s*\)\s*\{\s*:\s*\|\s*:\s*&\s*\}\s*;\s*:/,
    reason: "fork bomb",
  },
  {
    id: "mkfs-disk",
    decision: "deny",
    re: new RegExp(`\\bmkfs\\S*${SEG}*\\s/dev/(?:sd|hd|vd|nvme|r?disk)`),
    reason: "mkfs on a physical disk device",
  },
  {
    id: "dd-disk",
    decision: "deny",
    re: new RegExp(`\\bdd\\b${SEG}*\\bof=/dev/(?:sd|hd|vd|nvme|r?disk)`),
    reason: "dd writing to a physical disk device",
  },
  // ask tier
  // git hook bypass (ask). One shell segment, quotes skipped as units.
  {
    id: "git-no-verify",
    decision: "ask",
    re: new RegExp(
      `${CMD_START}git\\s+${GIT_OPTS}(?:commit|push|merge|am|rebase|pull)(?=\\s)${QSEG}\\s--no-verify(?![\\w=-])`,
    ),
    reason:
      "git --no-verify skips the repo's hooks. Fix what the hook reports; bypass only if the user asked for it",
  },
  {
    id: "git-commit-n",
    decision: "ask",
    re: new RegExp(
      `${CMD_START}git\\s+${GIT_OPTS}commit(?=\\s)${QSEG}\\s-[apqvseioz]*n(?=[a-zA-Z]*(?:\\s|$|[;&|)]))`,
    ),
    reason:
      "git commit -n is --no-verify and skips the pre-commit hooks. Fix what the hook reports; bypass only if the user asked for it",
  },
  {
    id: "git-hookspath",
    decision: "ask",
    re: new RegExp(`${CMD_START}git\\s+${QSEG}core\\.hookspath`, "i"),
    unless: /\s--(?:get|get-all|get-regexp|unset|unset-all|list)(?![\w-])/,
    reason:
      "overriding core.hooksPath redirects or disables git hooks. Confirm this is meant to enable hooks, not skip them",
  },
  {
    id: "git-hook-skip-env",
    decision: "ask",
    re: new RegExp(
      `${CMD_LEAD}(?:export\\s+${SKIP_ENV}|(?:[A-Za-z_]\\w*=\\S*\\s+)*${SKIP_ENV}\\s+(?:[A-Za-z_]\\w*=\\S*\\s+)*git\\s)`,
    ),
    reason:
      "HUSKY=0 / HUSKY_SKIP_HOOKS / SKIP= disables git hooks for this command. Fix what the hook reports; bypass only if the user asked for it",
  },
  {
    id: "git-force-push",
    decision: "ask",
    re: new RegExp(
      `\\bgit\\s+(?:-\\S+\\s+)*push\\b${SEG}*?\\s(?:--force(?![-\\w])|-[a-zA-Z]*f[a-zA-Z]*)(?=\\s|$)`,
    ),
    reason: "git push --force rewrites remote history (use --force-with-lease)",
  },
  {
    id: "git-reset-hard",
    decision: "ask",
    re: /\bgit\s+(?:-\S+\s+)*reset\b[^;&|\n]*\s--hard\b/,
    reason: "git reset --hard discards uncommitted work",
  },
  {
    id: "git-clean",
    decision: "ask",
    re: new RegExp(
      `\\bgit\\s+(?:-\\S+\\s+)*clean\\b${SEG}*\\s(?:-[a-zA-Z]*f|--force)`,
    ),
    unless: /\s(?:-[a-zA-Z]*n|--dry-run)\b/,
    reason: "git clean -f deletes untracked files permanently",
  },
  {
    id: "git-mass-discard",
    decision: "ask",
    re: /\bgit\s+(?:-\S+\s+)*(?:checkout\s+(?:--\s+)?|restore\s+(?:[^;&|\n]*\s)?)\.(?=\s|$|[;&|])/,
    unless: /\s--staged\b(?![^;&|\n]*(?:--worktree|\s-W\b))/,
    reason: "mass discard of working-tree changes",
  },
  {
    id: "git-branch-D",
    decision: "ask",
    re: new RegExp(`\\bgit\\s+(?:-\\S+\\s+)*branch\\b${SEG}*\\s-[a-zA-Z]*D`),
    reason: "git branch -D force-deletes an unmerged branch",
  },
  {
    id: "sql-drop",
    decision: "ask",
    re: /\bdrop\s+(?:table|database|schema)\b/i,
    reason: "SQL DROP",
  },
  {
    id: "sql-truncate",
    decision: "ask",
    re: /\btruncate\s+table\b/i,
    reason: "SQL TRUNCATE",
  },
  {
    id: "sql-truncate-bare",
    decision: "ask",
    re: /\bTRUNCATE\s+["'`\w]/,
    reason: "SQL TRUNCATE",
  },
  {
    id: "sql-delete-all",
    decision: "ask",
    re: /\bdelete\s+from\s+[\w."`[\]]+(?=\s*(?:;|["')]|$))/i,
    reason: "SQL DELETE FROM without WHERE",
  },
  {
    id: "kubectl-delete",
    decision: "ask",
    re: new RegExp(`\\bkubectl\\b${SEG}*\\sdelete\\b`),
    reason: "kubectl delete removes cluster resources",
  },
  {
    id: "terraform-destroy",
    decision: "ask",
    re: /\b(?:terraform|tofu)\s+(?:-\S+\s+)*destroy\b/,
    reason: "terraform destroy tears down infrastructure",
  },
  {
    id: "docker-prune",
    decision: "ask",
    re: /\bdocker\s+(?:system\s+prune|volume\s+(?:rm|prune))\b/,
    reason: "docker prune / volume rm deletes data",
  },
  {
    id: "chmod-777-recursive",
    decision: "ask",
    re: new RegExp(
      `\\bchmod\\b(?=${SEG}*\\s(?:-[a-zA-Z]*R|--recursive)(?:\\s|$))(?=${SEG}*\\b0?777\\b)`,
    ),
    reason: "recursive chmod 777",
  },
  {
    id: "dd-dev",
    decision: "ask",
    re: new RegExp(
      `\\bdd\\b${SEG}*\\bof=/dev/(?!null\\b|zero\\b|stdout\\b|stderr\\b|fd/)`,
    ),
    reason: "dd writing to a device",
  },
  {
    id: "mkfs",
    decision: "ask",
    re: /(?:^|[\s;&|])(?:\/\S*\/)?mkfs(?:\.\w+)?(?=\s|$)/,
    reason: "mkfs formats a filesystem",
  },
];

// rm: deny catastrophic targets, ask on recursive rm unless all targets are
// well-known build artifacts.
const ARTIFACT_DIRS = new Set([
  "node_modules",
  "dist",
  "build",
  ".next",
  "target",
  "__pycache__",
  ".cache",
  "coverage",
]);
const CATASTROPHIC_TARGETS = new Set([
  "/",
  "/*",
  "~",
  "~/",
  "~/*",
  "$HOME",
  "$HOME/",
  "$HOME/*",
  "${HOME}",
  "${HOME}/",
  "${HOME}/*",
]);
const WRAPPERS = new Set([
  "sudo",
  "command",
  "env",
  "time",
  "nohup",
  "builtin",
]);

function unquote(tok) {
  return tok.replace(/^["']+|["']+$/g, "");
}

function checkRm(command) {
  const findings = [];
  const segments = command.split(/&&|\|\||[;\n|&]/);
  for (const seg of segments) {
    const toks = seg.trim().split(/\s+/).filter(Boolean).map(unquote);
    let i = 0;
    while (
      i < toks.length &&
      (WRAPPERS.has(toks[i]) || /^[A-Za-z_][A-Za-z0-9_]*=/.test(toks[i]))
    )
      i++;
    if (i >= toks.length) continue;
    const bin = path.basename(toks[i].replace(/^\\/, ""));
    if (bin !== "rm") continue;
    let recursive = false;
    const targets = [];
    let endOfOpts = false;
    for (const t of toks.slice(i + 1)) {
      if (!endOfOpts && t === "--") endOfOpts = true;
      else if (!endOfOpts && /^-/.test(t)) {
        if (t === "--recursive" || /^-[a-zA-Z]*[rR]/.test(t)) recursive = true;
      } else targets.push(t);
    }
    if (!recursive) continue;
    if (targets.some((t) => CATASTROPHIC_TARGETS.has(t))) {
      findings.push({
        decision: "deny",
        id: "rm-catastrophic",
        reason: "recursive rm of / or home directory",
      });
      continue;
    }
    const allArtifacts =
      targets.length > 0 &&
      targets.every((t) => {
        if (/[*$`?[]/.test(t)) return false;
        const base = t.replace(/\/+$/, "").split("/").pop();
        return ARTIFACT_DIRS.has(base) && t.replace(/\/+$/, "") !== "/" + base;
      });
    if (!allArtifacts)
      findings.push({
        decision: "ask",
        id: "rm-recursive",
        reason: `recursive rm of ${targets.join(" ") || "(no target parsed)"}`,
      });
  }
  return findings;
}

function checkCommand(command) {
  const findings = [];
  for (const rule of RULES) {
    if (rule.re.test(command) && !(rule.unless && rule.unless.test(command)))
      findings.push({
        decision: rule.decision,
        reason: rule.reason,
        id: rule.id,
      });
  }
  findings.push(...checkRm(command));
  return findings;
}

// ── Config loosening ─────────────────────────────────────────────────────────
// Per config family: file-name test, and signals tested against each line the
// edit ADDS (`added`) or REMOVES (`removed`). Narrow on purpose: a signal must
// be a line that, by itself, weakens a check.

const TS_STRICT_KEYS =
  "strict|noImplicitAny|strictNullChecks|strictFunctionTypes|strictBindCallApply|strictPropertyInitialization|noImplicitThis|useUnknownInCatchVariables|alwaysStrict|noUncheckedIndexedAccess|noImplicitReturns|noUnusedLocals|noUnusedParameters|exactOptionalPropertyTypes|noFallthroughCasesInSwitch|noImplicitOverride";

const CONFIG_FAMILIES = [
  {
    id: "eslint",
    file: /^(?:\.eslintrc(?:\.\w+)?|eslint\.config(?:\.[\w-]+)*\.[cm]?[jt]s)$/i,
    added: [
      [/["'][@\w/-]+["']\s*:\s*(?:["']off["']|0)(?![\w.])/, "rule set to off"],
      [
        /["'][@\w/-]+["']\s*:\s*\[\s*(?:["']off["']|0)(?![\w.])/,
        "rule set to off",
      ],
      [/\b(?:ignores|ignorePatterns)["']?\s*:/, "new ignore list"],
      [
        /\breportUnusedDisableDirectives\s*:\s*(?:false|["']off["']|0)/,
        "disable-directive check off",
      ],
    ],
  },
  {
    id: "eslintignore",
    file: /^\.eslintignore$/i,
    added: [[/^[^#\s]/, "new ignored path"]],
  },
  {
    id: "tsconfig",
    file: /^tsconfig(?:\.[\w-]+)*\.json$/i,
    added: [
      [
        new RegExp(`["'](?:${TS_STRICT_KEYS})["']\\s*:\\s*false\\b`),
        "strictness flag set to false",
      ],
    ],
    removed: [
      [
        new RegExp(`["'](?:${TS_STRICT_KEYS})["']\\s*:\\s*true\\b`),
        "strictness flag removed",
      ],
    ],
  },
  {
    id: "biome",
    file: /^\.?biome\.jsonc?$/i,
    added: [
      [/:\s*["']off["']/, "rule set to off"],
      [/["']level["']\s*:\s*["']off["']/, "rule set to off"],
      [/["']ignore["']\s*:/, "new ignore list"],
      [/^\s*["']!/, "negated include pattern"],
    ],
  },
  {
    id: "ruff",
    file: /^(?:\.?ruff\.toml|pyproject\.toml)$/i,
    added: [
      [/^\s*(?:extend-)?(?:per-file-)?ignores?\s*=/, "new ignore list"],
      [/^\s*extend-per-file-ignores\s*=/, "new ignore list"],
      [
        /^\s*\[(?:tool\.ruff\.(?:lint\.)?)?per-file-ignores\]/,
        "new ignore list",
      ],
      [
        /^\s*(?:ignore_errors|ignore_missing_imports)\s*=\s*true\b/i,
        "type errors ignored",
      ],
      [
        /^\s*(?:strict|disallow_untyped_defs|check_untyped_defs)\s*=\s*false\b/i,
        "type strictness off",
      ],
    ],
  },
];

// Lines present in `next` beyond those in `prev` (multiset difference, trimmed,
// trailing comma ignored so reordering JSON keys is not a change).
const normLines = (text) =>
  String(text)
    .split("\n")
    .map((x) => x.trim().replace(/,$/, ""));

function changedLines(prev, next) {
  const counts = new Map();
  for (const l of normLines(prev)) counts.set(l, (counts.get(l) || 0) + 1);
  const out = [];
  for (const l of normLines(next)) {
    const n = counts.get(l) || 0;
    if (n > 0) counts.set(l, n - 1);
    else if (l) out.push(l);
  }
  return out;
}

function loosenSignals(family, prev, next) {
  const found = new Set();
  const added = changedLines(prev, next);
  for (const [re, label] of family.added || [])
    if (added.some((l) => re.test(l))) found.add(label);
  if (family.removed) {
    const removed = changedLines(next, prev);
    for (const [re, label] of family.removed)
      if (removed.some((l) => re.test(l))) found.add(label);
  }
  return [...found];
}

// Returns {decision, reason, rules} or null. Never throws; any doubt -> null.
function checkConfigLoosening(input) {
  try {
    const ti = input.tool_input || {};
    const raw = ti.file_path;
    if (typeof raw !== "string" || !raw) return null;
    const base = path.basename(raw);
    const family = CONFIG_FAMILIES.find((f) => f.file.test(base));
    if (!family) return null;

    // [previous, next] text pairs this call would produce.
    const pairs = [];
    if (input.tool_name === "Edit") {
      if (typeof ti.new_string === "string")
        pairs.push([ti.old_string || "", ti.new_string]);
    } else if (input.tool_name === "MultiEdit") {
      for (const e of Array.isArray(ti.edits) ? ti.edits : [])
        if (e && typeof e.new_string === "string")
          pairs.push([e.old_string || "", e.new_string]);
    } else if (input.tool_name === "Write") {
      if (typeof ti.content !== "string") return null;
      const cwd =
        typeof input.cwd === "string" && input.cwd ? input.cwd : process.cwd();
      const file = path.resolve(cwd, raw);
      const st = fs.statSync(file); // missing file throws -> first write allowed
      if (!st.isFile() || st.size > MAX_CONFIG_BYTES) return null;
      pairs.push([fs.readFileSync(file, "utf8"), ti.content]);
    }
    const labels = new Set();
    for (const [prev, next] of pairs)
      for (const l of loosenSignals(family, prev, next)) labels.add(l);
    if (!labels.size) return null;
    return {
      decision: "ask",
      reason: `${base}: ${[...labels].join(", ")}. A failing check means fix the code, not the config. Confirm only if the user asked to loosen it`,
      rules: [`config-loosen-${family.id}`],
    };
  } catch {
    return null;
  }
}

// ── Paths / freeze ───────────────────────────────────────────────────────────

// realpath of the deepest existing ancestor + the remaining tail.
function realpathBestEffort(p) {
  let cur = p;
  const tail = [];
  for (let i = 0; i < 64; i++) {
    try {
      const real = fs.realpathSync(cur);
      return tail.length ? path.join(real, ...tail.reverse()) : real;
    } catch {
      const parent = path.dirname(cur);
      if (parent === cur) break;
      tail.push(path.basename(cur));
      cur = parent;
    }
  }
  return p;
}

function insideDir(target, dir) {
  if (target === dir) return true;
  const prefix = dir.endsWith(path.sep) ? dir : dir + path.sep;
  return target.startsWith(prefix);
}

function checkFreeze(input, state) {
  const ti = input.tool_input || {};
  const raw = ti.file_path || ti.notebook_path || ti.path;
  if (typeof raw !== "string" || !raw) return null;
  const cwd =
    typeof input.cwd === "string" && input.cwd ? input.cwd : process.cwd();
  const target = realpathBestEffort(path.resolve(cwd, raw));
  const frozen = realpathBestEffort(path.resolve(state.freeze));
  if (insideDir(target, frozen)) return null;
  return {
    decision: "deny",
    reason: `edit blocked, ${target} is outside frozen dir ${frozen} (/apex-guard off to lift)`,
    rules: ["freeze"],
  };
}

// ── State ────────────────────────────────────────────────────────────────────

function findStateFile(input, env) {
  if (env.CLAUDE_PROJECT_DIR) {
    const f = path.join(env.CLAUDE_PROJECT_DIR, STATE_REL);
    return fs.existsSync(f) ? f : null;
  }
  let dir =
    typeof input.cwd === "string" && input.cwd ? input.cwd : process.cwd();
  dir = path.resolve(dir);
  for (let i = 0; i < MAX_WALK; i++) {
    const f = path.join(dir, STATE_REL);
    if (fs.existsSync(f)) return f;
    const parent = path.dirname(dir);
    if (parent === dir) break;
    dir = parent;
  }
  return null;
}

function readState(file) {
  const st = fs.statSync(file);
  if (!st.isFile() || st.size > MAX_STATE_BYTES) return null;
  const state = JSON.parse(fs.readFileSync(file, "utf8"));
  return state && typeof state === "object" ? state : null;
}

function bestEffortUnlink(file) {
  try {
    fs.unlinkSync(file);
  } catch {}
}

function bindSession(file, state, sessionId) {
  try {
    const tmp = `${file}.${process.pid}.tmp`;
    fs.writeFileSync(
      tmp,
      JSON.stringify({ ...state, session_id: sessionId }, null, 2) + "\n",
    );
    fs.renameSync(tmp, file);
  } catch {}
}

// Returns the live state, or null if absent/stale/expired/invalid.
function loadLiveState(input, env, now) {
  const file = findStateFile(input, env);
  if (!file) return null;
  const state = readState(file);
  if (!state) return null;
  const armed = Date.parse(state.armed_at);
  if (!Number.isFinite(armed) || now - armed > MAX_AGE_MS) {
    if (Number.isFinite(armed)) bestEffortUnlink(file);
    return null;
  }
  const sid = typeof input.session_id === "string" ? input.session_id : null;
  if (state.session_id == null) {
    if (sid) bindSession(file, state, sid);
  } else if (state.session_id !== sid) {
    bestEffortUnlink(file);
    return null;
  }
  return state;
}

// ── Decision ─────────────────────────────────────────────────────────────────

function guardDisabled(env) {
  return ["TONONE_GUARD", "TONONE_APEX_GUARD"].some((k) =>
    /^(off|0|false|no)$/i.test(String(env[k] || "")),
  );
}

// Returns {decision, reason} or null (allow silently).
function evaluate(input, env, now) {
  if (!input || typeof input !== "object") return null;
  if (guardDisabled(env)) return null;
  const state = loadLiveState(input, env, now || Date.now());
  if (!state) return null;

  const tool = input.tool_name;
  const ti = input.tool_input || {};

  if (tool === "Bash" && state.careful === true) {
    const cmd = ti.command;
    if (typeof cmd !== "string" || !cmd) return null;
    const findings = checkCommand(cmd);
    if (!findings.length) return null;
    const deny = findings.filter((f) => f.decision === "deny");
    const pick = deny.length ? deny : findings;
    return {
      decision: deny.length ? "deny" : "ask",
      reason: [...new Set(pick.map((f) => f.reason))].slice(0, 3).join("; "),
      rules: [...new Set(pick.map((f) => f.id))].slice(0, 3),
    };
  }

  if (WRITE_TOOLS.has(tool)) {
    if (typeof state.freeze === "string" && state.freeze) {
      const frozen = checkFreeze(input, state);
      if (frozen) return frozen;
    }
    if (state.careful === true) return checkConfigLoosening(input);
  }
  return null;
}

function render(result) {
  return JSON.stringify({
    hookSpecificOutput: {
      hookEventName: "PreToolUse",
      permissionDecision: result.decision,
      permissionDecisionReason: `apex-guard: ${result.reason}`,
    },
  });
}

// ── Main ─────────────────────────────────────────────────────────────────────

// Opt-in counter (TONONE_METRICS=on): ids only, never command text. Swallows errors.
function metric(input, result) {
  try {
    if (process.env.TONONE_METRICS !== "on") return;
    const root =
      process.env.CLAUDE_PROJECT_DIR ||
      (input && typeof input.cwd === "string" && input.cwd) ||
      process.cwd();
    const dir = path.join(root, ".tonone");
    fs.mkdirSync(dir, { recursive: true });
    const line = {
      ts: new Date().toISOString(),
      tool: "apex-guard",
      event: result.decision,
      rules: result.rules || [],
    };
    fs.appendFileSync(
      path.join(dir, "metrics.jsonl"),
      JSON.stringify(line) + "\n",
    );
  } catch {}
}

function emit(input) {
  try {
    const result = evaluate(input, process.env);
    if (result) {
      process.stdout.write(render(result) + "\n");
      metric(input, result);
    }
  } catch {}
}

function printStatus() {
  try {
    const input = { cwd: process.cwd() };
    const file = findStateFile(input, process.env);
    if (!file) return process.stdout.write("apex-guard: not armed\n");
    process.stdout.write(`${file}\n${fs.readFileSync(file, "utf8")}`);
  } catch {}
}

function main() {
  try {
    const argv = process.argv.slice(2);
    if (argv[0] === "--status") return printStatus();
    if (argv[0] === "--check") {
      let input = null;
      try {
        input = JSON.parse(argv[1] || "");
      } catch {}
      return emit(input);
    }
    if (process.stdin.isTTY) return;

    let buf = "";
    let done = false;
    const finish = (run) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      if (run) {
        let input = null;
        try {
          input = JSON.parse(buf);
        } catch {}
        emit(input);
      }
    };
    const timer = setTimeout(() => {
      finish(false);
      process.exit(0);
    }, STDIN_TIMEOUT_MS);
    process.stdin.setEncoding("utf8");
    process.stdin.on("data", (c) => {
      buf += c;
      if (buf.length > 4 * 1024 * 1024) finish(false);
    });
    process.stdin.on("end", () => finish(true));
    process.stdin.on("error", () => finish(false));
  } catch {}
}

module.exports = {
  evaluate,
  checkCommand,
  checkRm,
  checkFreeze,
  checkConfigLoosening,
  guardDisabled,
  render,
};

if (require.main === module) main();

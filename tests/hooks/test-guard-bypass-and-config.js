"use strict";

// Tests for the git-hook-bypass rules (apex-guard ask tier + warden-guard
// advisory) and the config-loosening rule (apex-guard, careful mode).
//   node --test tests/hooks/

const { test } = require("node:test");
const assert = require("node:assert");
const { spawnSync } = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");

const APEX = path.join(__dirname, "../../team/apex/hooks/apex-guard.js");
const WARDEN = path.join(__dirname, "../../team/warden/hooks/warden-guard.js");
const apex = require(APEX);
const warden = require(WARDEN);
const RULES = warden.loadRules();

const apexIds = (cmd) => apex.checkCommand(cmd).map((f) => f.id);
const wardenIds = (cmd) =>
  warden
    .scanText(cmd, { mode: "shell", ext: null, rules: RULES })
    .map((f) => f.id);

// Commands both guards must flag, with the apex rule id expected.
const BYPASS = [
  ["git commit --no-verify -m x", "git-no-verify"],
  ["git commit -m x --no-verify", "git-no-verify"],
  ['git commit -m "a b" --no-verify', "git-no-verify"],
  ["git push --no-verify origin main", "git-no-verify"],
  ["git -C sub commit --no-verify", "git-no-verify"],
  ["npm test && git commit --no-verify -m x", "git-no-verify"],
  ["git rebase --no-verify main", "git-no-verify"],
  ["git commit -n -m x", "git-commit-n"],
  ['git commit -am "x" -n', "git-commit-n"],
  ["git commit -nm x", "git-commit-n"],
  ["git -c core.hooksPath=/dev/null commit -m x", "git-hookspath"],
  ["git config core.hooksPath .nohooks", "git-hookspath"],
  ["git config --global core.hooksPath /dev/null", "git-hookspath"],
  ["HUSKY=0 git commit -m x", "git-hook-skip-env"],
  ["HUSKY_SKIP_HOOKS=1 git push", "git-hook-skip-env"],
  ["SKIP=eslint git commit -m x", "git-hook-skip-env"],
  ["export HUSKY=0", "git-hook-skip-env"],
];

// A quoted string, a different command, or a different flag is not a bypass.
const CLEAN = [
  'git commit -m "fix --no-verify docs"',
  "git commit -m 'document -n and --no-verify'",
  'git commit -m "x; git push --no-verify"',
  'echo "git commit --no-verify"',
  "git commit -m x && echo --no-verify",
  "git commit -mn", // message "n", not -n
  "git commit -m msg",
  "git commit --no-edit --amend",
  "git commit --no-gpg-sign -m x", // not a hook bypass
  "git push -n origin main", // dry run
  "git status -n",
  "git config --get core.hooksPath",
  "git config --unset core.hooksPath",
  "git log --no-verify",
  "HUSKY=0 npm install", // not a git command
  "SKIP= git commit -m x",
  "git commit -m \"$(cat <<'EOF'\nfix --no-verify handling\nEOF\n)\"",
  'git commit -m "unbalanced',
];

test("apex-guard flags every bypass form", () => {
  for (const [cmd, id] of BYPASS)
    assert.ok(apexIds(cmd).includes(id), `${cmd} -> ${apexIds(cmd)}`);
});

test("apex-guard leaves quoted strings and look-alikes alone", () => {
  for (const cmd of CLEAN)
    assert.deepStrictEqual(apexIds(cmd), [], `false positive: ${cmd}`);
});

test("warden-guard advises on every bypass form", () => {
  for (const [cmd] of BYPASS)
    assert.ok(
      wardenIds(cmd).some((id) => id.startsWith("shell-git-")),
      `missed: ${cmd}`,
    );
});

test("warden-guard stays silent on look-alikes", () => {
  for (const cmd of CLEAN)
    assert.deepStrictEqual(
      wardenIds(cmd).filter((id) => id.startsWith("shell-git-")),
      [],
      `false positive: ${cmd}`,
    );
});

test("warden-guard line-suppression comment works", () => {
  assert.deepStrictEqual(
    wardenIds("git commit --no-verify -m x # warden-guard: ignore"),
    [],
  );
});

// ── apex-guard end to end ───────────────────────────────────────────────────

function project(state) {
  const dir = fs.realpathSync(
    fs.mkdtempSync(path.join(os.tmpdir(), "apex-bypass-")),
  );
  fs.mkdirSync(path.join(dir, ".claude"));
  fs.writeFileSync(
    path.join(dir, ".claude", "tonone-guard.json"),
    JSON.stringify({
      version: 1,
      careful: true,
      freeze: null,
      session_id: "s1",
      armed_at: new Date().toISOString(),
      ...state,
    }),
  );
  return dir;
}

function run(dir, tool, tool_input, env) {
  const r = spawnSync("node", [APEX], {
    input: JSON.stringify({
      tool_name: tool,
      tool_input,
      cwd: dir,
      session_id: "s1",
    }),
    encoding: "utf8",
    timeout: 5000,
    env: {
      ...process.env,
      TONONE_GUARD: "",
      TONONE_APEX_GUARD: "",
      CLAUDE_PROJECT_DIR: dir,
      ...env,
    },
  });
  assert.strictEqual(r.status, 0);
  return r.stdout.trim() ? JSON.parse(r.stdout).hookSpecificOutput : null;
}

test("bypass: ask via hook, silent when not careful, off via env", () => {
  const dir = project();
  try {
    const out = run(dir, "Bash", { command: "git commit --no-verify -m x" });
    assert.strictEqual(out.permissionDecision, "ask");
    assert.match(out.permissionDecisionReason, /apex-guard:.*--no-verify/);
    assert.strictEqual(
      run(dir, "Bash", { command: 'git commit -m "fix --no-verify docs"' }),
      null,
    );
    assert.strictEqual(
      run(
        dir,
        "Bash",
        { command: "git commit --no-verify" },
        { TONONE_GUARD: "off" },
      ),
      null,
    );
    fs.writeFileSync(
      path.join(dir, ".claude", "tonone-guard.json"),
      JSON.stringify({
        version: 1,
        careful: false,
        freeze: null,
        session_id: "s1",
        armed_at: new Date().toISOString(),
      }),
    );
    assert.strictEqual(
      run(dir, "Bash", { command: "git commit --no-verify" }),
      null,
    );
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ── config loosening ────────────────────────────────────────────────────────

const edit = (file, old_string, new_string) => ({
  tool_name: "Edit",
  tool_input: { file_path: file, old_string, new_string },
  cwd: "/nonexistent",
});
const loosens = (file, o, n) => apex.checkConfigLoosening(edit(file, o, n));

test("config: loosening edits are flagged", () => {
  const cases = [
    ["eslint.config.js", '"no-undef": "error"', '"no-undef": "off"'],
    [".eslintrc.json", "", '"rules": {"no-console": 0}'],
    [
      ".eslintrc.json",
      '"rules": {}',
      '"rules": {}, "ignorePatterns": ["src/"]',
    ],
    ["tsconfig.json", '"strict": true', '"strict": false'],
    ["tsconfig.app.json", '"strict": true,\n', ""],
    ["tsconfig.json", "", '"noImplicitAny": false'],
    ["biome.json", '"noExplicitAny": "error"', '"noExplicitAny": "off"'],
    ["ruff.toml", "select = []", 'select = []\nignore = ["E501"]'],
    ["pyproject.toml", "", "[tool.mypy]\nstrict = false"],
    [".eslintignore", "dist", "dist\nsrc/legacy"],
  ];
  for (const [f, o, n] of cases)
    assert.ok(loosens(f, o, n), `missed: ${f} ${JSON.stringify(n)}`);
});

test("config: tightening, unrelated and non-config edits pass", () => {
  const cases = [
    ["eslint.config.js", '"no-undef": "off"', '"no-undef": "error"'],
    ["eslint.config.js", "", '"semi": ["error", "always"]'],
    ["eslint.config.js", "const a = 1;", "const a = 2;"],
    ["tsconfig.json", '"strict": false', '"strict": true'],
    ["tsconfig.json", '"target": "es2020"', '"target": "es2022"'],
    ["tsconfig.json", '"strict": true,\n  "a": 1', '"a": 1,\n  "strict": true'],
    ["ruff.toml", "line-length = 80", "line-length = 100"],
    ["pyproject.toml", 'name = "x"', 'name = "y"\ndependencies = ["a"]'],
    ["biome.json", '"indentStyle": "tab"', '"indentStyle": "space"'],
    ["src/app.ts", "", '"strict": false'],
    ["prettier.config.js", "", "semi: false"],
    [".eslintignore", "", "# comment only"],
  ];
  for (const [f, o, n] of cases)
    assert.strictEqual(loosens(f, o, n), null, `false positive: ${f}`);
});

test("config: Write compares against the file on disk", () => {
  const dir = project();
  const file = path.join(dir, "tsconfig.json");
  try {
    // New file: allowed even when it starts loose.
    assert.strictEqual(
      run(dir, "Write", { file_path: file, content: '{"strict": false}' }),
      null,
    );
    fs.writeFileSync(file, '{\n  "strict": true\n}\n');
    const out = run(dir, "Write", {
      file_path: file,
      content: '{\n  "strict": false\n}\n',
    });
    assert.strictEqual(out.permissionDecision, "ask");
    assert.match(out.permissionDecisionReason, /fix the code, not the config/);
    // Rewrite that keeps strictness is fine.
    assert.strictEqual(
      run(dir, "Write", {
        file_path: file,
        content: '{\n  "strict": true,\n  "target": "es2022"\n}\n',
      }),
      null,
    );
    // Escape hatch.
    assert.strictEqual(
      run(
        dir,
        "Write",
        { file_path: file, content: '{"strict": false}' },
        { TONONE_APEX_GUARD: "off" },
      ),
      null,
    );
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("config: Edit and MultiEdit through the hook; inert when not careful", () => {
  const dir = project();
  const file = path.join(dir, "eslint.config.js");
  try {
    const input = {
      file_path: file,
      old_string: '"a": "error"',
      new_string: '"a": "off"',
    };
    assert.strictEqual(run(dir, "Edit", input).permissionDecision, "ask");
    assert.strictEqual(
      run(dir, "MultiEdit", {
        file_path: file,
        edits: [{ old_string: "x", new_string: "y" }, input],
      }).permissionDecision,
      "ask",
    );
    fs.writeFileSync(
      path.join(dir, ".claude", "tonone-guard.json"),
      JSON.stringify({
        version: 1,
        careful: false,
        freeze: null,
        session_id: "s1",
        armed_at: new Date().toISOString(),
      }),
    );
    assert.strictEqual(run(dir, "Edit", input), null);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("config: malformed input fails open", () => {
  for (const input of [
    {},
    { tool_name: "Edit" },
    { tool_name: "Edit", tool_input: { file_path: 5 } },
    { tool_name: "Write", tool_input: { file_path: "tsconfig.json" } },
    {
      tool_name: "MultiEdit",
      tool_input: { file_path: "tsconfig.json", edits: "x" },
    },
  ])
    assert.strictEqual(apex.checkConfigLoosening(input), null);
});

test("freeze still wins over config check", () => {
  const dir = project({ freeze: path.join(os.tmpdir(), "elsewhere-xyz") });
  try {
    const out = run(dir, "Edit", {
      file_path: path.join(dir, "tsconfig.json"),
      old_string: '"strict": true',
      new_string: '"strict": false',
    });
    assert.strictEqual(out.permissionDecision, "deny");
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

"use strict";
// launch.sh: Rust binary when it matches the plugin version, else node.
// Never falls back after the binary has started. Mapping must match the Rust registry.
const test = require("node:test");
const assert = require("node:assert");
const fs = require("fs");
const os = require("os");
const path = require("path");
const { spawnSync } = require("child_process");

// tonone/ is this repo; elephant/ is a separate repo that only exists as a sibling
// checkout on a developer machine. CI checks out tonone alone, so elephant is optional.
const TONONE = path.resolve(__dirname, "..", "..");
const ELEPHANT = path.resolve(TONONE, "..", "elephant");
const LAUNCHERS = { tonone: [TONONE, path.join(TONONE, "hooks", "launch.sh")] };
const hasElephant = fs.existsSync(path.join(ELEPHANT, "hooks", "launch.sh"));
if (hasElephant)
  LAUNCHERS.elephant = [ELEPHANT, path.join(ELEPHANT, "hooks", "launch.sh")];
const PLATFORMS = {
  "Darwin arm64": "darwin-arm64",
  "Darwin x86_64": "darwin-x64",
  "Linux x86_64": "linux-x64",
  "Linux aarch64": "linux-arm64",
  "Linux arm64": "linux-arm64",
};
const plat =
  PLATFORMS[spawnSync("uname", ["-sm"], { encoding: "utf8" }).stdout.trim()];

function mapping(file) {
  const src = fs.readFileSync(file, "utf8");
  return [...src.matchAll(/^\s{2}(\w+\)) js=(\S+) ;;$/gm)].map((m) => [
    m[1].slice(0, -1),
    m[2],
  ]);
}

// A throwaway plugin tree (with a space in its path) that holds the launcher,
// a fake binary and a fake JS hook, so fallbacks are observable on stdout.
function tree({
  stamp = "9.9.9",
  version = "9.9.9",
  bin = "ok",
  hook = "notify",
  js = "hooks/tonone-notify.js",
} = {}) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "launch test "));
  fs.mkdirSync(path.join(root, "hooks"));
  fs.mkdirSync(path.join(root, "bin"));
  fs.mkdirSync(path.join(root, ".claude-plugin"));
  fs.copyFileSync(LAUNCHERS.tonone[1], path.join(root, "hooks", "launch.sh"));
  fs.writeFileSync(
    path.join(root, ".claude-plugin", "plugin.json"),
    `{\n  "name": "x",\n  "version": "${version}"\n}\n`,
  );
  if (stamp !== null)
    fs.writeFileSync(path.join(root, "bin", "STAMP"), stamp + "\n");
  fs.writeFileSync(
    path.join(root, js),
    '#!/usr/bin/env node\nprocess.stdout.write("NODE:" + require("fs").readFileSync(0, "utf8"));\n',
  );
  if (bin) {
    const b = path.join(root, "bin", `tonone-hook-${plat}`);
    const code = bin === "crash" ? 3 : 0;
    if (bin === "garbage")
      fs.writeFileSync(
        b,
        Buffer.from([0xcf, 0xfa, 0xed, 0xfe, 0, 0, 0, 0, 0xff, 0]),
      );
    else
      fs.writeFileSync(
        b,
        `#!/bin/sh\nprintf 'RUST:%s:' "$1"; cat; exit ${code}\n`,
      );
    fs.chmodSync(b, bin === "noexec" ? 0o644 : 0o755);
  }
  return root;
}
const run = (root, name, input = "in") =>
  spawnSync("sh", [path.join(root, "hooks", "launch.sh"), name], {
    input,
    encoding: "utf8",
    env: { ...process.env, CLAUDE_PLUGIN_ROOT: "" },
  });

test(
  "matching stamp runs the binary, stdin passes through",
  { skip: !plat },
  () => {
    const r = run(tree(), "notify", "payload");
    assert.strictEqual(r.stdout, "RUST:notify:payload");
    assert.strictEqual(r.status, 0);
  },
);

for (const [label, opts] of [
  ["stamp differs from plugin.json", { stamp: "1.0.0" }],
  ["STAMP missing", { stamp: null }],
  ["binary missing", { bin: null }],
  ["binary not executable", { bin: "noexec" }],
  [
    "binary cannot be exec'd (corrupt / wrong CPU, exit 126)",
    { bin: "garbage" },
  ],
]) {
  test(`falls back to node: ${label}`, { skip: !plat }, () => {
    const r = run(tree(opts), "notify", "payload");
    assert.strictEqual(r.stdout, "NODE:payload");
    assert.strictEqual(r.status, 0);
  });
}

test(
  "a crashing binary is NOT re-run as node; its exit code passes through",
  { skip: !plat },
  () => {
    const r = run(tree({ bin: "crash" }), "notify", "payload");
    assert.strictEqual(r.stdout, "RUST:notify:payload");
    assert.strictEqual(r.status, 3);
  },
);

test("unknown hook name exits 0 silently", { skip: !plat }, () => {
  const r = run(tree(), "nope");
  assert.strictEqual(r.stdout, "");
  assert.strictEqual(r.status, 0);
});

test("mapped JS files exist and names match the Rust registry", () => {
  const reg = fs.readFileSync(
    path.join(TONONE, "rust", "tonone-hook", "src", "hooks", "mod.rs"),
    "utf8",
  );
  const registry = [...reg.matchAll(/^\s+\("(\w+)", \w+::run\),$/gm)]
    .map((m) => m[1])
    .filter((n) => n !== "noop")
    .sort();
  const seen = [];
  for (const [root, file] of Object.values(LAUNCHERS)) {
    for (const [name, js] of mapping(file)) {
      assert.ok(
        fs.existsSync(path.join(root, js)),
        `${js} missing for ${name}`,
      );
      seen.push(name);
    }
  }
  if (hasElephant) assert.deepStrictEqual(seen.sort(), registry);
  else
    for (const n of seen)
      assert.ok(
        registry.includes(n),
        `${n} is mapped but not in the Rust registry`,
      );
});

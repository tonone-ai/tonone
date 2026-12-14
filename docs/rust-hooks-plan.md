# Rust hooks plan (tier L)

Goal: replace per-event `node` spawns (~75ms cold each) with one Rust binary `tonone-hook`. Hot path: every Bash tool call fires 6 hooks (~450ms). Node/Python stay where startup does not matter.

Non-goals: `platform/`, `film/`, `scripts/gen-*.py`, `bump-version.py`, `tonone-doctor.py`.

## Layout

- `tonone/rust/Cargo.toml` workspace, one crate `tonone-hook`, deps: `serde_json` only (add `ureq` only if update-check ports).
- Subcommand per hook: `tonone-hook <name>`, reads event JSON on stdin, writes the same stdout/exit code as the JS hook.
- `tonone/hooks/launch.sh <name>`: `exec` prebuilt binary for `uname -sm` from `tonone/bin/`; if missing or not executable, `exec node hooks/<name>.js`. JS files stay as fallback and as the parity oracle.
- `hooks.json` commands change from `node ".../x.js"` to `sh ".../launch.sh" x`. Timeouts unchanged.

## Tasks (in order)

**T0 Baseline** `tonone/scripts/bench-hooks.sh`: run each hook 20x with a fixture event, print median ms. Verify: prints a table; JS total for the Bash path is about 450ms.

**T1 Core** `src/main.rs`, `src/event.rs`, `src/host.rs` (port of `hooks/host.js`, 24 lines).

- `fn read_event() -> serde_json::Value`; `fn host() -> Host`; `fn emit(stdout: &str, code: i32) -> !`.
- Unparseable stdin: exit 0 silent, never block the user (match JS behaviour; confirm per hook).
- Verify: `cargo test`; `echo '{}' | tonone-hook noop` exits 0.

**T2 Per-call guards** (PreToolUse/PostToolUse, the hot path). One module each:
`warden_guard`, `apex_guard` (753 JS lines), `elephant_changelog_guard`, `elephant_autorecord`, `elephant_version_guard`, `pr_attribution`, `form_design_lint`.

- Parity test `tests/parity.rs`: for each fixture in `tests/fixtures/<hook>/*.json` run JS and Rust, assert identical stdout and exit code. Fixtures cover allow, block, malformed input.
- Verify: `cargo test --test parity` green; bench shows Bash path under 40ms.

**T3 Session hooks**: `statusline_setup`, `update_check` (network, 8s timeout), `star_ask`, `onboard`, `apex_decisions`, `elephant_recall`, `elephant_engrave`, `notify`, `session_tracker`, `agent_tracker`.

- `tonone-skill-gate.js` (1727 lines) is NOT ported in this tier. It runs once per session. Revisit if bench says it dominates SessionStart.
- Verify: parity tests as T2.

**T4 Heavy libs, gated**: port `lib/compact/transcript-select.js` as `tonone-hook compact` and `lib/signals/project-shape.js` as `tonone-hook shape` ONLY if bench on a real 50MB transcript / the monorepo shows JS over 500ms. Otherwise skip and record the numbers.

**T5 Release** `.github/workflows/rust-hooks.yml`: matrix darwin-arm64, darwin-x64, linux-x64, linux-arm64; strip, write `bin/SHA256SUMS`; `launch.sh` verifies checksum before exec, falls back to node on mismatch.

- Verify: tag build produces 4 binaries; corrupt one, confirm fallback runs JS.

## Repo constraints found in recon

- Hook sources live in three places: `hooks/`, `team/<agent>/hooks/` (apex, warden, form), `elephant/hooks/` (separate plugin, its own `hooks.json`). `bundle/*/hooks/hooks.json` (5 bundles) repeat the same commands. T2/T3 must rewrite all of them; `scripts/sync-bundles.py` regenerates bundles, so edit its source, then run it, never hand-edit bundle files.
- `tonone-core` bundle must not ship hooks/lib (sync-bundles.py check), so it gets no binary.
- Existing JS tests `tests/hooks/test-*.js` (apex-guard, pr-attribution, form-design-lint, ...) are the first parity fixtures: reuse their inputs, do not rewrite them. Health check `node --test tests/hooks/` must stay green.
- `elephant` installs as its own plugin, so it needs its own `bin/` + `launch.sh` copy (no shared path to tonone/).
- Not a git repo: snapshot (`git init` or tarball) before T2 rewrites any `hooks.json`.

## Review Focus (tests the brief implies, nobody asked for)

1. Binary missing for the platform: launch.sh falls back to node, hook still runs, no error shown.
2. Guard hooks must fail the same way as JS: a panic or bad JSON must never turn into a block (exit 2). Wrap `main` in `catch_unwind`, exit 0.
3. Large stdin (Bash command with 1MB heredoc, MultiEdit with big diffs): no truncation, no deadlock on a full pipe.
4. Paths with spaces, unicode, and `${CLAUDE_PLUGIN_ROOT}` unset: launch.sh quotes everything, resolves its own dir.
5. Stale binary vs newer JS after a plugin update: version stamp in `bin/`; launch.sh falls back to node if stamp differs from `plugin.json` version.

## Builder-check answers (settled, my calls)

- **Parity harness**: run `node <hook>.js` with the fixture on stdin, `CLAUDE_PLUGIN_ROOT` set, `HOME` and cwd = fresh temp dir, 60s timeout. Compare stdout + exit code only; stderr and timing excluded. Hooks that write files (autorecord, engrave, session_tracker, agent_tracker): diff the temp HOME tree after both runs, with timestamps and session ids masked by regex.
- **Quirks**: replicate JS behaviour exactly, bugs included. Bugs found go to `TODOS.md`, not fixed in the port. Exit 2 appears only where the JS hook already returns it (guards).
- **Unparseable stdin**: whatever the JS hook does today; the malformed-input fixture per hook is the spec. Review Focus 2 narrows to: a Rust panic or I/O error exits 0, because a JS crash is exit 1 (non-blocking), never 2.
- **Fixtures**: start from inputs in `tests/hooks/test-*.js`; for the rest, written by reading each JS hook (allow, block, malformed). No live capture.
- **Hot path list** comes from `hooks.json` matchers: Bash = 3 elephant guards + warden_guard + apex_guard (Pre) + pr_attribution (Post); Edit/Write = warden_guard, apex_guard, form_design_lint. T2 order follows that.
- **Shape**: `main() -> ExitCode` (not `!`), wrapped in `catch_unwind`; `Host` is an enum mirroring `host.js`; env via `std::env`; plugin root = `CLAUDE_PLUGIN_ROOT`, else the binary's parent dir.
- **Perf criteria**: measured on the dev Mac, `launch.sh` included. Pass = per-hook median under 10ms. Miss = stop and investigate before T3.
- **update_check stays JS** (network, rare). No `ureq`, no TLS question.
- **Fallback**: `launch.sh` falls back to node only when the binary is missing or its version stamp differs from `plugin.json`. NOT on crash or nonzero exit (avoids double side effects). No hashing per call. `SHA256SUMS` is a release artifact checked in CI.
- **Build**: native GitHub runners, `x86_64/aarch64-apple-darwin`, `*-unknown-linux-musl` (static). CI fails if tag differs from `plugin.json` version, then writes the stamp. `bump-version.py` untouched.
- **Windows**: no binary; hooks run via Git Bash `sh` and fall back to node. Untested, flagged as a risk.

## Decisions I made (mine, change if you disagree)

- One binary with subcommands, not one per hook (one build artifact, one checksum).
- JS stays in the repo as fallback and parity oracle for at least one release.
- No async runtime, no clap; hand-rolled arg match.
- `ureq` allowed only for update_check.

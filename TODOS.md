# Roadmap

Last updated: 2026-03-29

## v0.3.0 — Open Source Ready

### CONTRIBUTING.md

- **What:** Contributor guide covering setup, PR conventions, agent creation workflow, and skill authoring.
- **Why:** Essential for external contributors to understand how to add agents or improve existing skills.
- **Effort:** S
- **Status:** Done

### SECURITY.md

- **What:** Replace GitHub template with real vulnerability reporting process.
- **Why:** Current file has placeholder version numbers and no actual policy.
- **Effort:** S
- **Status:** Done

### CHANGELOG

- **What:** Retroactive changelog from git history, then maintain going forward.
- **Why:** Contributors and users need to understand what changed between versions.
- **Effort:** S
- **Status:** Done

### GitHub templates

- **What:** Issue templates (bug report, feature request, new agent proposal), PR template, and funding config.
- **Why:** Standardizes contributions and makes it easy for new contributors to participate.
- **Effort:** S
- **Status:** Done

### CI pipeline

- **What:** GitHub Actions workflow — lint (Trunk), validate plugin structure, test.
- **Why:** PRs need automated quality gates before merge. Currently all checks are manual.
- **Effort:** M
- **Status:** Todo

### Prerequisite checker

- **What:** Skill or hook that verifies dependencies (Python version, uv/pip) on install.
- **Why:** Prevents wasted time when users hit missing tool errors on first run.
- **Effort:** S
- **Status:** Todo

### Post-install smoke test

- **What:** After install, optionally verify agent loading and print a summary.
- **Why:** Turns "hope it works" into "confirmed working" on first install.
- **Effort:** S
- **Depends on:** Prerequisite checker

## v0.4.0 — Agent Quality

### Skill test harness

- **What:** Framework for testing skills with sample inputs and expected behavior patterns.
- **Why:** As skill count grows (64+), manual testing doesn't scale. Need automated regression.
- **Effort:** M

### Agent integration tests

- **What:** Tests that verify each agent loads, responds to basic prompts, and uses correct tools.
- **Why:** Ensures refactors don't silently break agent behavior.
- **Effort:** M

### Skill quality scoring

- **What:** Lint-like tool that scores skill definitions for completeness (frontmatter, workflow steps, anti-patterns, output format).
- **Why:** Maintains consistent quality as community contributes new skills.
- **Effort:** M

### Agent showcase / demos

- **What:** Recorded examples (asciicast or markdown) showing each agent handling a real task.
- **Why:** Contributors need to see what "good" looks like. Users need to see what's possible.
- **Effort:** L

## v0.5.0 — Ecosystem

### Plugin marketplace metadata

- **What:** Rich metadata (screenshots, categories) for marketplace listing. Compatibility tags shipped in v1.10.2 (`scripts/gen-skill-metadata.py`, all 613 skills) — screenshots and categories remain.
- **Why:** Better discovery when Claude Code plugin ecosystem grows.
- **Effort:** S
- **Status:** Partial (compatibility tags done, screenshots/categories todo)

### Cross-agent memory

- **What:** Shared context mechanism so agents can pass findings to each other without Apex relaying everything.
- **Why:** System takeover and multi-agent workflows lose context in handoffs today.
- **Effort:** L

### Community agent template

- **What:** Interactive scaffolding (like `create-react-app` but for agents) that walks through naming, domain, skills.
- **Why:** Lowers the barrier for community contributions beyond the current manual template copy.
- **Effort:** M

### Agent composition API

- **What:** Declarative way to define multi-agent workflows (e.g., "run Warden audit, then Relay hardening, then Vigil instrumentation").
- **Why:** Currently only Apex can orchestrate. Users should be able to define custom pipelines.
- **Effort:** L

## Backlog — Ideas

- Documentation site (Astro/Starlight) with per-agent pages
- Agent performance benchmarks (token usage, task completion rates)
- Specialized sub-agents within teams (e.g., Forge could have Terraform vs Pulumi specialists)
- Localization of agent prompts for non-English teams
- VS Code extension for agent selection UI

## Done

### ~~v0.1.0~~ (2026-03-16)

- Initial release with 13 agents and 64 skills
- Plugin-based architecture
- Marketplace registration

### ~~v0.2.0~~ (2026-03-28)

- Removed legacy pip CLI
- Bundled all agents in root plugin for single install
- Flattened skills to root for discoverability
- Removed legacy Cloud Run agent from Forge
- Refined tagline and added "Why This Exists" section

## Rust hooks port: JS bugs found, copied on purpose (2026-12-13)

Found while porting hooks to `rust/tonone-hook`; the port replicates them so parity tests stay exact. Fix in JS and Rust together, separately from the port.

- [!!] `elephant-changelog-guard.js` reads `data.input.command`, never `tool_input`: it never fires on real PreToolUse payloads. Fixing it starts blocking PRs without a changelog entry: product decision.
- [!!] `pr-attribution`: if `gh pr view` fails it still runs `gh pr edit` with an empty body, overwriting the real PR description.
- `apex-guard`: `git -c a=b reset --hard`, `git -C /x push --force` and `chmod -Rv 777` are not flagged; `rm/ -rf x` is treated as rm.
- `elephant-autorecord`: `-m "it's"` truncates to `it`; `-am`, `-a -m`, `--amend -m`, `--no-verify -m` record nothing.
- `elephant-version-guard`: `isGitPush` misses `FOO=1 git push`, push after a newline, `/usr/bin/git push`; `git -C push` counts as a push; `safePath` is lexical so an in-repo symlink can escape; registry `null` or `sources:[null]` crashes with exit 1.
- `form-design-lint`: `parseColor` throws on `constructor`/`__proto__`; files named `..foo.css` are skipped.
- `warden-guard`: `SEVERITY_LABEL` truthy check accepts `constructor`; `excerpt` computed, never used.
- `tonone-notify.js`: ~2.5s per Stop/Notification (measured by bench-hooks.sh).

### T3 findings (session hooks, 2026-12-13)

- [!!] `tonone-agent-tracker.js` reads `data.tool_output`; Claude Code's PostToolUse payload field is probably `tool_response` (unverified). If so the start branch never runs and agents are never tracked. Also: read-modify-write races lose updates; completion matches by description so same-description agents all finish; non-array `agents` corrupts the state file.
- [!!] `elephant-recall.js`: migrating from the plugin cache copies the newest memory from ANY project into every repo lacking ELEPHANT.md: cross-repo memory leak.
- [!!] `elephant-engrave.js`: runs `git commit` with no pathspec (commits anything already staged), pushes to origin every second Stop with no timeout. `"type":"assistant"` count also matches inside user/tool text; `stop_hook_active:"false"` string counts as true.
- `elephant-recall.js`: entries without a colon after the timestamp print a double space; non-important entries older than 7 days never surface; legacy-migrated file with no valid entries still says "no memory yet".
- `tonone-session-tracker.js`: `.claude/session-agents` is relative to cwd, not project dir; duplicate lines are kept when the agent is already tracked.
- `tonone-statusline-setup.js`: top-level array settings.json is "installed" but `statusLine` is dropped by JSON.stringify and state is set to "on"; non-object settings exit silently.
- `tonone-star-ask.js`: array `session_id` is spread into the sessions list by `concat`.
- `tonone-notify.js`: literal `null` stdin, non-string `cwd`, or NUL in message/folder/soundFile crash with exit 1. Blocks ~2.5s per turn end in JS; Rust port detaches the sound (behaviour change, stdout/exit unchanged).
- `tonone-onboard.js`: a never-resolving `project-shape` promise silently kills the hook (unref'd timer); `process.exit` in the shape module exits the hook; plugin.json `version` is stored with its raw JSON type.
- `apex-decisions.js`: record with id `""` never supersedes; a redacted record's `supersedes` still hides the older one; `reversible:"false"`/`0` counts as reversible; truncation can split a surrogate pair; deleted cwd silences the hook even with CLAUDE_PROJECT_DIR set; zone-less `ts` read as local time.

## Rust hooks: known limits from independent review (2026-12-14)

Fixed: apex_guard regex budget (2.5s, fails closed with `ask`); launcher falls back on exec failure 126/127; install script refuses non-executables and self-tests. Open, all LOW and not reachable through Claude Code's normal tool schema:

- Event nested >= ~1M levels aborts the Rust binary (stack overflow, exit 134, no output). JS answers. 0.5M levels is fine.
- A number literal like `1e999` anywhere in the event makes serde reject the whole event (silent). JS reads Infinity. Claude Code's JSON.stringify never emits it.
- `warden_guard` loads rules.json from CLAUDE_PLUGIN_ROOT; JS uses `__dirname`. If the env var points elsewhere, Rust warns nothing (advisory hook only).
- `elephant_version_guard`: regex with `(?:.|\n)*` over a ~1MB source file hits the jsre thread-stack cap and is silent where JS denies (`[\s\S]*` is fine).
- `notify.rs` detached osascript/afplay have no kill timeout: a hung notifier would leave an orphan process (unconfirmed).
- A crash AFTER the binary started (SIGKILL on a truncated file = 137, SIGSEGV = 139) is fail-open by design: no node fallback, to avoid re-running side effects.
- Rust matcher is ~8x slower than V8 on pathological commands; budget makes it safe, memoising the backtracker would make it fast.

- **elephant-engrave.js: numeric `transcript_path` is read as a file descriptor.** `fs.readFileSync(5, "utf8")` reads fd 5; on Linux that can be an open pipe and the read blocks until the hook timeout (macOS: fd closed, fails fast). Claude Code always sends a string, so low risk, but the JS should reject non-string paths. The Rust port ignores non-strings. The parity fixture `transcript_path_number_five` was removed because its JS outcome is OS-dependent.

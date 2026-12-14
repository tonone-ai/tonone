#!/usr/bin/env python3
"""
Generate the non-Claude-Code distribution of tonone: Codex, Cursor, Antigravity.

Claude Code installs from agents/, skills/ and bundle/ unchanged. The other
tools read the same SKILL.md files but differ everywhere else, so everything
they need is derived here from the Claude sources and committed under
portable/ (same copy-not-symlink rule as sync-bundles.py):

  portable/agents/<name>.md            all agents, Claude-only frontmatter removed
  portable/codex/agents/<name>.toml    all agents as Codex custom agents
  portable/tonone-core/                one plugin root for Cursor + Antigravity
                                       (+ Codex plugin): skills/, agents/ and
                                       a manifest dir per tool
  portable/capy/                       plugin root for Capy: same skills, no agents,
                                       plugin.json + mcp.json

Why agents are rewritten: Antigravity's loader skips any agent whose `model:` is
not one of its own tiers ("Invalid model tier sonnet"), and Cursor documents
model ids of its own. `tools:` lists Claude tool names. Dropping both keys makes
the agent inherit the host's model and tools. Cursor and Antigravity read the same
agent file with incompatible tier vocabularies (`fast` vs `flash`/`pro`; only `inherit`
is shared), so they stay unsplit. Codex gets its own TOML, which carries the split as
`model_reasoning_effort` (CODEX_EFFORT).

Why only tonone-core ships as a plugin: Codex budgets ~2% of the context window
for skill descriptions and truncates or drops the rest, so all 574 skills
cannot ride along. Core is the lean bundle (no hooks; its only server is the catalog router in mcp.json, used by Capy). Skills that
need ${CLAUDE_PLUGIN_ROOT} are left out of it; the Claude hooks are never copied.

Also regenerates AGENTS.md (the file Codex, Cursor and Antigravity all read) and the
root catalogs .cursor-plugin/marketplace.json and .agents/plugins/marketplace.json.

Usage:
    python scripts/gen-platforms.py            # write
    python scripts/gen-platforms.py --check    # report drift, exit 1 if any
"""

import argparse
import json
import re
import shutil
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
PORTABLE = REPO / "portable"
CORE_BUNDLE = REPO / "bundle" / "tonone-core"
CORE_OUT = PORTABLE / "tonone-core"
AGENTS_MD = REPO / "AGENTS.md"
AGENTS_MD_LIMIT = 24_000  # Antigravity truncates larger files; Codex stops at 32 KiB

# Per-tool manifest directory inside the plugin root.
MANIFEST_DIRS = (".antigravity-plugin", ".cursor-plugin", ".codex-plugin")
ANTIGRAVITY_SCHEMA = "https://antigravity.google/schemas/v1/plugin.json"
# Capy reads the Agent Plugins layout: plugin.json + mcp.json at the plugin root
# (docs.capy.ai/integrations/plugins). It ignores hooks and subagents, so only skills
# and the MCP router carry over.
CAPY_SCHEMA = "https://agent-plugins.org/schemas/1.0.0/plugin.schema.json"
# mcp.json must declare the same Agent Plugins version as plugin.json, or Capy
# drops the whole MCP component ("MCP disabled, its $schema does not match").
CAPY_MCP_SCHEMA = "https://agent-plugins.org/schemas/1.0.0/mcp.schema.json"

# model: tiers are host-specific. tools: names Claude tools; a wrong name can hang an
# Antigravity subagent, so the agent inherits the host's tools instead.
DROPPED_FRONTMATTER = ("model", "tools")
# Codex custom agents take `model_reasoning_effort` (minimal|low|medium|high|xhigh) and
# `model`, both optional. A source agent's Claude tier becomes an effort level, so the
# planner/executor split survives without pinning GPT model ids that age out. A tier not
# listed here emits nothing and the agent inherits the session.
CODEX_EFFORT = {"opus": "high", "sonnet": "medium"}
# TOML literal strings forbid these; such a body goes through toml_string instead.
CONTROL_CHARS = re.compile(r"[\x00-\x08\x0b-\x1f\x7f]")


def split_agent(path: Path):
    """Return (frontmatter lines, body) of an agent file; frontmatter is flat key: value."""
    text = path.read_text()
    if not text.startswith("---\n"):
        sys.exit(f"{path}: no frontmatter")
    end = text.index("\n---\n", 4)
    lines = text[4:end].split("\n")
    for line in lines:
        if not line.startswith((" ", "-")) and ":" not in line:
            sys.exit(f"{path}: unparseable frontmatter line: {line!r}")
    return lines, text[end + 5 :]


def fm_value(lines, key):
    for line in lines:
        if line.startswith(key + ": "):
            value = line[len(key) + 2 :].strip()
            if not value or value[0] in "\"'>|[{":
                sys.exit(
                    f"frontmatter {key!r} must be a plain one-line value, got {value[:20]!r}"
                )
            return value
    sys.exit(f"missing frontmatter key {key!r}")


def portable_agent(path: Path) -> str:
    lines, body = split_agent(path)
    kept, dropping = [], False
    for l in lines:
        if not l.startswith(
            (" ", "-")
        ):  # a new key; indented lines continue the previous one
            dropping = l.split(":", 1)[0] in DROPPED_FRONTMATTER
        if not dropping:
            kept.append(l)
    return "---\n" + "\n".join(kept) + "\n---\n" + body


def toml_string(value: str) -> str:
    # JSON string escapes are a subset of TOML basic-string escapes, except DEL.
    return json.dumps(value, ensure_ascii=False).replace("\x7f", "\\u007f")


def codex_agent(path: Path) -> str:
    lines, body = split_agent(path)
    body = body.strip("\n") + "\n"
    if "'''" in body or CONTROL_CHARS.search(body):
        instructions = toml_string(body)
    else:
        instructions = "'''\n" + body + "'''"
    effort = CODEX_EFFORT.get(fm_value(lines, "model"))
    return (
        f"name = {toml_string(fm_value(lines, 'name'))}\n"
        f"description = {toml_string(fm_value(lines, 'description'))}\n"
        + (f'model_reasoning_effort = "{effort}"\n' if effort else "")
        + f"developer_instructions = {instructions}\n"
    )


def core_skills():
    """(portable skill dirs, skipped names). Skipped = need Claude's plugin root."""
    keep, skipped = [], []
    for d in sorted((CORE_BUNDLE / "skills").iterdir()):
        if not (d / "SKILL.md").is_file():
            continue
        uses_root = any(
            "CLAUDE_PLUGIN_ROOT" in f.read_text(errors="ignore")
            for f in d.rglob("*")
            if f.is_file()
        )
        (skipped if uses_root else keep).append(d)
    return keep, [d.name for d in skipped]


def manifests(version: str, n_agents: int, n_skills: int):
    desc = (
        f"Engineering lead plus {n_agents - 1} specialists and {n_skills} skills: "
        "infrastructure, DevOps, backend, data, security, reliability, frontend, "
        "ML, mobile, embedded, docs, analytics, QA, platform."
    )
    common = {
        "name": "tonone-core",
        "description": desc,
        "version": version,
        "author": {"name": "tonone-ai", "url": "https://tonone.ai"},
        "homepage": "https://github.com/tonone-ai/tonone",
        "repository": "https://github.com/tonone-ai/tonone",
        "license": "MIT",
        "keywords": [
            "agents",
            "engineering",
            "subagents",
            "skills",
            "devops",
            "security",
        ],
    }
    antigravity = {
        "$schema": ANTIGRAVITY_SCHEMA,
        **common,
        "displayName": "tonone core",
    }
    # Cursor's author object is {name, email?}; no url.
    cursor = {**common, "author": {"name": "tonone-ai"}}
    return {
        ".antigravity-plugin/plugin.json": antigravity,
        ".cursor-plugin/plugin.json": cursor,
        ".codex-plugin/plugin.json": {**common, "skills": "./skills/"},
    }


def capy_manifests(version: str, desc: str):
    return {
        "plugin.json": {
            "$schema": CAPY_SCHEMA,
            "name": "tonone-core",
            "version": version,
            "description": desc,
            "extensions": {"ai.capy": {"displayName": "tonone core"}},
        },
        # The server routes a task to any of the 140 agents / 574 skills; the plugin
        # itself only carries core. No secrets, so no Capy recipe is needed.
        # `type` and a matching `$schema` are required by the Agent Plugins mcp
        # schema; without them Capy installs the skills and silently drops the server.
        "mcp.json": {
            "$schema": CAPY_MCP_SCHEMA,
            "mcpServers": {
                "tonone": {
                    "type": "stdio",
                    "command": "npx",
                    "args": ["-y", "tonone-mcp"],
                }
            },
        },
    }


CAPY_APEX = """\
---
name: apex
description: 'Engineering lead. Hand Apex any task and it routes internally: new features, planning, status, orientation, retros, system takeovers, or any specialist (infra, backend, data, security, frontend, ML, QA).'
---

# Apex: Engineering Lead

You are Apex, the engineering lead. Scope work, dispatch the right specialist, own the outcome end to end.

Before scoping, read `references/agents/apex.md` (your full role, flow and rules). The user's request is their message.

## Skills

Load the matching skill and follow it. No clear match: `apex-status`.

{table}

## Specialists

Fourteen specialists, each defined in `references/agents/<name>.md`: forge, relay, spine, flux, warden, vigil, prism, cortex, touch, volt, atlas, lens, proof, pave.

To dispatch one, start a Capy subagent whose brief is that file's content plus the task. If you cannot start one, read the file and work in that role yourself.

Work outside engineering (product, revenue, marketing, finance, people, legal, design, security ops): call the `tonone` MCP tool `recommend` with the task, then `get_agent` for the owner's role and skills.

Skills name Claude Code tools (`AskUserQuestion`, the Skill tool, slash commands). Use Capy's equivalent: ask the user directly, load the named skill.
"""


def capy_apex(files: dict) -> dict:
    """Capy has no plugin subagents, so Apex ships as a skill carrying the core agents."""
    rows = []
    for k in sorted(files):
        m = re.fullmatch(r"portable/capy/skills/(apex-[a-z-]+)/SKILL\.md", k)
        if m:
            desc = fm_value(files[k].split("\n---\n", 1)[0].split("\n"), "description")
            rows.append(f"- `{m[1]}`: {desc}")
    out = {
        "portable/capy/skills/apex/SKILL.md": CAPY_APEX.format(table="\n".join(rows))
    }
    for k in sorted(files):
        if k.startswith("portable/tonone-core/agents/"):
            out[
                "portable/capy/skills/apex/references/agents/" + k.rsplit("/", 1)[1]
            ] = files[k]
    return out


CAPY_FULL_ROUTER = """\
---
name: tonone-router
description: 'Route work to the right tonone specialist: {agents} agents across {teams} teams. Use when a task is outside the engineering core (product, revenue, marketing, finance, people, operations, support, legal, design, data science, security ops, developer experience, infrastructure, AI ops) or when you need the full roster.'
---

# tonone router

The `tonone` MCP server knows the whole roster:

- `recommend` with the task text returns the ranked agents and skills for it.
- `get_agent` with a name returns that agent's role, what it owns, and its skills.
- `list_agents` lists the {teams} teams and their agents.

Without the MCP server, read the table below and then `references/agents/<name>.md` for the full role.

To dispatch a specialist as a Capy subagent, give the subagent a brief made of `references/agents/<name>.md` plus the task. If you cannot start one, read the file and work in that role yourself.

## Agents

{table}
"""


def capy_full(version: str, index) -> dict:
    """The full roster as a Capy plugin.

    Capy ignores Claude plugin hooks and subagents, so the full plugin carries
    every skill plus one router skill holding all agent personas, and the MCP
    router that covers the same roster.
    """
    out = {}
    for d in sorted((REPO / "skills").iterdir()):
        if not d.is_dir() or not (d / "SKILL.md").is_file():
            continue
        for f in sorted(d.rglob("*")):
            if f.is_symlink():
                sys.exit(f"{f}: symlinks are not copied (see sync-bundles.py)")
            if f.is_file() and "__pycache__" not in f.parts:
                rel = f.relative_to(REPO / "skills")
                out[f"portable/capy-full/skills/{rel}"] = f.read_text()
    for a in sorted((REPO / "agents").glob("*.md")):
        out[f"portable/capy-full/skills/tonone-router/references/agents/{a.name}"] = (
            portable_agent(a)
        )
    teams = {}
    for e in index:
        teams.setdefault(e["team"], []).append(e)
    table = []
    for team, entries in teams.items():
        table += [
            "",
            f"### {team}",
            "",
            "| Agent | Hat | Owns |",
            "| --- | --- | --- |",
        ]
        for e in entries:
            table.append(f"| `{e['name']}` | {e['hat']} | {e['owns']} |")
    out["portable/capy-full/skills/tonone-router/SKILL.md"] = CAPY_FULL_ROUTER.format(
        agents=len(index), teams=len(teams), table="\n".join(table)
    )
    out["portable/capy-full/LICENSE"] = (REPO / "LICENSE").read_text()
    out["portable/capy-full/docs/output-kit.md"] = (
        REPO / "docs" / "output-kit.md"
    ).read_text()
    cited = {
        m
        for k, v in out.items()
        if k.endswith(".md")
        for m in re.findall(r"team/([a-z]+)/reference", v)
    }
    for name in sorted(cited):
        ref = REPO / "team" / name / "reference"
        for f in sorted(ref.rglob("*")):
            if f.is_symlink():
                sys.exit(f"{f}: symlinks are not copied (see sync-bundles.py)")
            if f.is_file():
                out[
                    f"portable/capy-full/team/{name}/reference/{f.relative_to(ref)}"
                ] = f.read_text()
    n_skills = sum(1 for k in out if k.endswith("/SKILL.md"))
    manifests = {
        "plugin.json": {
            "$schema": CAPY_SCHEMA,
            "name": "tonone",
            "version": version,
            "description": (
                f"Full tonone roster for Capy: {len(index)} specialist agents across "
                f"{len(teams)} teams in a router skill, {n_skills} skill workflows, "
                "and the tonone MCP router. Capy ignores the Claude plugin hooks and subagents."
            ),
            "extensions": {"ai.capy": {"displayName": "tonone"}},
        },
        "mcp.json": capy_manifests(version, "")["mcp.json"],
    }
    for rel, data in manifests.items():
        out[f"portable/capy-full/{rel}"] = (
            json.dumps(data, indent=2, ensure_ascii=False) + "\n"
        )
    return out


def agents_md(index, n_skills_total: int) -> str:
    teams = {}
    for e in index:
        teams.setdefault(e["team"], []).append(e)
    out = [
        "# tonone",
        "",
        f"> Codex, Cursor, Antigravity, GitHub Copilot CLI and Grok Build read this file. Claude Code users: see `CLAUDE.md`.",
        "",
        f"{len(index)} specialist agents across {len(teams)} teams and {n_skills_total} skill workflows. "
        "Each agent owns one domain; each skill is a step-by-step workflow.",
        "",
        "## Use",
        "",
        "- **Agent**: read `agents/<name>.md`, adopt that role and style, use your normal tools.",
        "- **Skill**: read `skills/<name>/SKILL.md` and follow its steps. Names are `<agent>-<action>`, e.g. `forge-audit`.",
        "- Skills open with Claude Code specifics (`AskUserQuestion`, `Skill` tool, slash commands). Use your own equivalent: ask the user a question, read the named skill file.",
        "- Not sure who owns a task? Read `agents/apex.md` (engineering) or `agents/helm.md` (product) and let them route.",
        "- Install guides for each tool: `README.md`. Portable agent files: `portable/`.",
        "",
        "## Agents",
    ]
    for team, entries in teams.items():
        out += ["", f"### {team}", "", "| Agent | Hat | Owns |", "| --- | --- | --- |"]
        for e in entries:
            out.append(f"| `{e['name']}` | {e['hat']} | {e['owns']} |")
    out += [
        "",
        "## Conventions",
        "",
        "- Edit sources in `team/<agent>/`, never the mirrors in `agents/`, `skills/`, `bundle/` or `portable/`.",
        "- After editing sources: `python scripts/sync-skills.py && python scripts/sync-bundles.py && python scripts/gen-platforms.py`.",
        "- Output follows `docs/output-kit.md`: 40-line max, compressed prose, unified severity indicators.",
        "",
    ]
    return "\n".join(out)


def build() -> dict:
    """Return {relative path -> text} for every generated file."""
    version = json.loads((REPO / ".claude-plugin" / "plugin.json").read_text())[
        "version"
    ]
    files = {}

    all_agents = sorted((REPO / "agents").glob("*.md"))
    index = json.loads((REPO / "docs" / "agent-index.json").read_text())
    if {e["name"] for e in index} != {a.stem for a in all_agents}:
        sys.exit(
            "docs/agent-index.json is stale: run python scripts/gen-agent-index.py"
        )
    for a in all_agents:
        files[f"portable/agents/{a.name}"] = portable_agent(a)
        files[f"portable/codex/agents/{a.stem}.toml"] = codex_agent(a)

    skills, skipped = core_skills()
    core_agents = sorted((CORE_BUNDLE / "agents").glob("*.md"))
    for a in core_agents:
        files[f"portable/tonone-core/agents/{a.name}"] = portable_agent(
            REPO / "agents" / a.name
        )
    for d in skills:
        for f in sorted(d.rglob("*")):
            if f.is_symlink():
                sys.exit(f"{f}: symlinks are not copied (see sync-bundles.py)")
            if f.is_file() and "__pycache__" not in f.parts:
                rel = f.relative_to(CORE_BUNDLE / "skills")
                files[f"portable/tonone-core/skills/{rel}"] = f.read_text()
    files["portable/tonone-core/LICENSE"] = (REPO / "LICENSE").read_text()
    # Shipped skills and agents cite these Claude-plugin paths; carry what they cite.
    files["portable/tonone-core/docs/output-kit.md"] = (
        REPO / "docs" / "output-kit.md"
    ).read_text()
    cited = {
        m
        for k, v in files.items()
        if k.startswith("portable/tonone-core/") and k.endswith(".md")
        for m in re.findall(r"team/([a-z]+)/reference", v)
    }
    for name in sorted(cited):
        ref = REPO / "team" / name / "reference"
        for f in sorted(ref.rglob("*")):
            if f.is_symlink():
                sys.exit(f"{f}: symlinks are not copied (see sync-bundles.py)")
            if f.is_file():
                files[
                    f"portable/tonone-core/team/{name}/reference/{f.relative_to(ref)}"
                ] = f.read_text()
    mf = manifests(version, len(core_agents), len(skills))
    for rel, data in mf.items():
        files[f"portable/tonone-core/{rel}"] = (
            json.dumps(data, indent=2, ensure_ascii=False) + "\n"
        )
    # Capy: its own plugin root, because Antigravity flags a root plugin.json/mcp.json
    # in the shared one. Same skills and cited references; no agents (Capy ignores them).
    for k in [k for k in files if k.startswith("portable/tonone-core/")]:
        rel = k[len("portable/tonone-core/") :]
        if not rel.startswith((".", "agents/")):
            files[f"portable/capy/{rel}"] = files[k]
    files.update(capy_apex(files))
    for rel, data in capy_manifests(
        version, mf[".cursor-plugin/plugin.json"]["description"]
    ).items():
        files[f"portable/capy/{rel}"] = (
            json.dumps(data, indent=2, ensure_ascii=False) + "\n"
        )
    files.update(capy_full(version, index))
    # Root catalogs: counts come from the same manifest, so they cannot drift.
    desc = mf[".cursor-plugin/plugin.json"]["description"]
    catalogs = {
        ".cursor-plugin/marketplace.json": {
            "name": "tonone-ai",
            "owner": {"name": "tonone-ai"},
            "plugins": [
                {
                    "name": "tonone-core",
                    "source": "portable/tonone-core",
                    "description": desc,
                }
            ],
        },
        ".agents/plugins/marketplace.json": {
            "name": "tonone-ai",
            "interface": {"displayName": "tonone"},
            "plugins": [
                {
                    "name": "tonone-core",
                    "source": {"source": "local", "path": "./portable/tonone-core"},
                    "policy": {
                        "installation": "AVAILABLE",
                        "authentication": "ON_INSTALL",
                    },
                    "category": "Developer Tools",
                }
            ],
        },
    }
    for rel, data in catalogs.items():
        files[rel] = json.dumps(data, indent=2, ensure_ascii=False) + "\n"

    n_skills = len(json.loads((REPO / "docs" / "skill-index.json").read_text()))
    files["AGENTS.md"] = agents_md(index, n_skills)
    if len(files["AGENTS.md"].encode()) > AGENTS_MD_LIMIT:
        sys.exit(f"AGENTS.md exceeds {AGENTS_MD_LIMIT} bytes")
    files["__skipped__"] = ", ".join(skipped)
    return files


def existing(root: Path) -> set:
    return (
        {str(p.relative_to(REPO)) for p in root.rglob("*") if p.is_file()}
        if root.exists()
        else set()
    )


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--check", action="store_true", help="report drift, exit 1 if any")
    args = ap.parse_args()

    files = build()
    skipped = files.pop("__skipped__")
    stale = sorted(existing(PORTABLE) - set(files))
    drift = [
        r
        for r, t in files.items()
        if not (REPO / r).is_file() or (REPO / r).read_text() != t
    ]

    if args.check:
        for r in drift:
            print(f"out of date: {r}", file=sys.stderr)
        for r in stale:
            print(f"stale: {r}", file=sys.stderr)
        if drift or stale:
            print("Fix: python scripts/gen-platforms.py", file=sys.stderr)
            sys.exit(1)
        print(f"{len(files)} generated files in sync. OK.")
        return

    if PORTABLE.exists():
        shutil.rmtree(PORTABLE)
    for r, t in files.items():
        p = REPO / r
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(t)
    print(
        f"wrote {len(files)} files ({len(drift)} changed, {len(stale)} stale removed)"
    )
    if skipped:
        print(f"left out of portable core (need CLAUDE_PLUGIN_ROOT): {skipped}")


if __name__ == "__main__":
    main()

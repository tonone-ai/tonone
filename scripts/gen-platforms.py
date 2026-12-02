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

Why agents are rewritten: Antigravity's loader skips any agent whose `model:` is
not one of its own tiers ("Invalid model tier sonnet"), and Cursor documents
model ids of its own. `tools:` lists Claude tool names. Dropping both keys makes
the agent inherit the host's model and tools.

Why only tonone-core ships as a plugin: Codex budgets ~2% of the context window
for skill descriptions and truncates or drops the rest, so all 574 skills
cannot ride along. Core is the lean bundle (no hooks, no server). Skills that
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

# model: tiers are host-specific. tools: names Claude tools; a wrong name can hang an
# Antigravity subagent, so the agent inherits the host's tools instead.
DROPPED_FRONTMATTER = ("model", "tools")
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
    return (
        f"name = {toml_string(fm_value(lines, 'name'))}\n"
        f"description = {toml_string(fm_value(lines, 'description'))}\n"
        f"developer_instructions = {instructions}\n"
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

    index = json.loads((REPO / "docs" / "agent-index.json").read_text())
    if {e["name"] for e in index} != {a.stem for a in all_agents}:
        sys.exit(
            "docs/agent-index.json is stale: run python scripts/gen-agent-index.py"
        )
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

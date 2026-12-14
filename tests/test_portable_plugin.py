"""
Portable plugin tests.

The generated plugins under portable/ are what Cursor, Codex, Antigravity and
Capy actually load, so a generator bug here only shows up as a silently
dropped skill or MCP server in someone else's tool. Capy, for instance, skips
a SKILL.md whose frontmatter is not valid YAML and disables mcp.json when its
$schema does not match plugin.json, both without failing the install.

These tests parse what the generator produced the way those hosts do.
"""

import json
import re
from pathlib import Path

import yaml

REPO = Path(__file__).parent.parent
PORTABLE = REPO / "portable"
SKILL_NAME = re.compile(r"^[a-z0-9][a-z0-9-]{0,63}$")
DESCRIPTION_LIMIT = 1024


def frontmatter(path: Path) -> dict:
    text = path.read_text()
    if not text.startswith("---\n"):
        return {}
    end = text.find("\n---\n", 4)
    loaded = yaml.safe_load(text[4:end])
    return loaded if isinstance(loaded, dict) else {}


def skill_files():
    return sorted(PORTABLE.glob("*/skills/*/SKILL.md"))


def test_portable_skills_have_yaml_frontmatter():
    assert skill_files(), "no generated skills found"
    broken = []
    for path in skill_files():
        try:
            fm = frontmatter(path)
        except yaml.YAMLError as e:
            broken.append(f"{path.relative_to(REPO)}: {e}")
            continue
        description = fm.get("description")
        if not description:
            broken.append(f"{path.relative_to(REPO)}: no description")
        elif len(description) > DESCRIPTION_LIMIT:
            broken.append(
                f"{path.relative_to(REPO)}: description {len(description)} chars"
            )
    assert not broken, "\n".join(broken)


def test_portable_skill_folders_are_slugs():
    bad = [
        p.parent.name for p in skill_files() if not SKILL_NAME.fullmatch(p.parent.name)
    ]
    assert not bad, f"invalid skill folder names: {sorted(set(bad))}"


CAPY_ROOTS = ("capy", "capy-full")


def test_capy_manifests_target_the_same_agent_plugins_version():
    for name in CAPY_ROOTS:
        root = PORTABLE / name
        plugin = json.loads((root / "plugin.json").read_text())
        mcp = json.loads((root / "mcp.json").read_text())
        plugin_version = plugin["$schema"].rsplit("/", 2)[-2]
        mcp_version = mcp["$schema"].rsplit("/", 2)[-2]
        assert plugin_version == mcp_version, (
            f"{name}: mcp.json targets {mcp_version} but plugin.json targets "
            f"{plugin_version}; Capy disables the MCP component when they differ"
        )


def test_capy_mcp_servers_are_declared_for_stdio():
    for name in CAPY_ROOTS:
        mcp = json.loads((PORTABLE / name / "mcp.json").read_text())
        servers = mcp["mcpServers"]
        assert servers, f"{name}: Capy plugin declares no MCP server"
        for server_name, server in servers.items():
            assert (
                server.get("type") == "stdio"
            ), f"{name}/{server_name}: missing type stdio"
            assert server.get("command"), f"{name}/{server_name}: missing command"


def test_capy_full_carries_the_whole_roster():
    root = PORTABLE / "capy-full"
    router = root / "skills" / "tonone-router"
    agents = sorted((router / "references" / "agents").glob("*.md"))
    assert len(agents) == 140, f"{len(agents)} agent personas, expected 140"
    assert frontmatter(router / "SKILL.md").get("description")
    skills = sorted((root / "skills").glob("*/SKILL.md"))
    source = sorted((REPO / "skills").glob("*/SKILL.md"))
    assert len(skills) >= len(source) - 2, (
        f"capy-full has {len(skills)} skills, source has {len(source)}: more than the "
        "two skills that need a Claude plugin root are missing"
    )

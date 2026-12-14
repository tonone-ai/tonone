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


def test_capy_manifests_target_the_same_agent_plugins_version():
    root = PORTABLE / "capy"
    plugin = json.loads((root / "plugin.json").read_text())
    mcp = json.loads((root / "mcp.json").read_text())
    plugin_version = plugin["$schema"].rsplit("/", 2)[-2]
    mcp_version = mcp["$schema"].rsplit("/", 2)[-2]
    assert plugin_version == mcp_version, (
        f"mcp.json targets {mcp_version} but plugin.json targets {plugin_version}; "
        "Capy disables the MCP component when they differ"
    )


def test_capy_mcp_servers_are_declared_for_stdio():
    mcp = json.loads((PORTABLE / "capy" / "mcp.json").read_text())
    servers = mcp["mcpServers"]
    assert servers, "Capy plugin declares no MCP server"
    for name, server in servers.items():
        assert server.get("type") == "stdio", f"{name}: missing type stdio"
        assert server.get("command"), f"{name}: missing command"

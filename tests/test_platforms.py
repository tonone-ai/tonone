"""Portable (Codex / Cursor / Antigravity) output of scripts/gen-platforms.py."""

import json
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

REPO = Path(__file__).parent.parent
CORE = REPO / "portable" / "tonone-core"


def test_generated_files_in_sync():
    r = subprocess.run(
        [sys.executable, str(REPO / "scripts" / "gen-platforms.py"), "--check"],
        capture_output=True,
        text=True,
    )
    assert r.returncode == 0, r.stderr


def test_portable_agents_have_no_host_specific_frontmatter():
    for f in (REPO / "portable" / "agents").glob("*.md"):
        fm = f.read_text().split("\n---\n", 1)[0]
        assert not any(
            l.startswith(("model:", "tools:")) for l in fm.split("\n")
        ), f.name


def _split(path):
    head, body = path.read_text().split("\n---\n", 1)
    keys = {}
    for line in head.split("\n")[1:]:
        if not line.startswith((" ", "-")):
            k, _, v = line.partition(":")
            keys[k] = v.strip()
    return keys, body


def test_portable_agents_equal_source_minus_dropped_keys():
    for src in (REPO / "agents").glob("*.md"):
        want_keys, want_body = _split(src)
        got_keys, got_body = _split(REPO / "portable" / "agents" / src.name)
        assert got_keys == {
            k: v for k, v in want_keys.items() if k not in ("model", "tools")
        }, src.name
        assert got_body == want_body, src.name


def test_codex_agents_are_valid_toml_and_match_source():
    tomllib = pytest.importorskip("tomllib")
    files = list((REPO / "portable" / "codex" / "agents").glob("*.toml"))
    assert len(files) == len(list((REPO / "agents").glob("*.md")))
    for f in files:
        d = tomllib.loads(f.read_text())
        keys, body = _split(REPO / "agents" / f"{f.stem}.md")
        want_effort = {"opus": "high", "sonnet": "medium"}[
            _split(REPO / "agents" / f"{f.stem}.md")[0]["model"]
        ]
        assert set(d) == {
            "name",
            "description",
            "model_reasoning_effort",
            "developer_instructions",
        }, f.name
        assert d["model_reasoning_effort"] == want_effort, f.name
        assert d["name"] == f.stem and d["description"] == keys["description"], f.name
        assert d["developer_instructions"].strip() == body.strip(), f.name


def test_marketplaces_point_at_the_plugin():
    cursor = json.loads((REPO / ".cursor-plugin" / "marketplace.json").read_text())
    codex = json.loads((REPO / ".agents" / "plugins" / "marketplace.json").read_text())
    for entry, path in (
        (cursor["plugins"][0], cursor["plugins"][0]["source"]),
        (codex["plugins"][0], codex["plugins"][0]["source"]["path"]),
    ):
        assert entry["name"] == "tonone-core"
        assert (REPO / path).is_dir()
    manifest = json.loads((CORE / ".cursor-plugin" / "plugin.json").read_text())
    assert cursor["plugins"][0]["description"] == manifest["description"]


def test_cited_plugin_paths_are_shipped():
    import re

    for f in CORE.rglob("*.md"):
        for path in re.findall(
            r"(?:docs/output-kit\.md|team/[a-z]+/reference)", f.read_text()
        ):
            assert (CORE / path).exists(), f"{f.relative_to(CORE)} cites {path}"


def test_manifests_match_root_version():
    root = json.loads((REPO / ".claude-plugin" / "plugin.json").read_text())["version"]
    for d in (".antigravity-plugin", ".cursor-plugin", ".codex-plugin"):
        m = json.loads((CORE / d / "plugin.json").read_text())
        assert m["name"] == "tonone-core" and m["version"] == root, d


def test_core_ships_no_claude_hooks_or_plugin_root_refs():
    assert not (CORE / "hooks").exists()
    for f in CORE.rglob("SKILL.md"):
        assert "CLAUDE_PLUGIN_ROOT" not in f.read_text(), f


def test_capy_plugin_layout():
    CAPY = REPO / "portable" / "capy"
    assert not (CORE / "plugin.json").exists() and not (CORE / "mcp.json").exists()
    assert not (CAPY / "agents").exists() and not (CAPY / "hooks").exists()
    m = json.loads((CAPY / "plugin.json").read_text())
    root = json.loads((REPO / ".claude-plugin" / "plugin.json").read_text())["version"]
    assert m["name"] == "tonone-core" and m["version"] == root
    assert m["extensions"]["ai.capy"]["displayName"]
    mcp = json.loads((CAPY / "mcp.json").read_text())
    # Capy disables mcp.json when its $schema disagrees with plugin.json, and
    # drops a stdio server that omits `type`; it skips servers carrying
    # credentials, so this one must stay secret-free.
    assert mcp["$schema"] == m["$schema"].replace("plugin.schema", "mcp.schema")
    assert mcp["mcpServers"] == {
        "tonone": {"type": "stdio", "command": "npx", "args": ["-y", "tonone-mcp"]}
    }
    skills = list((CAPY / "skills").glob("*/SKILL.md"))
    assert (
        len(skills) == len(list((CORE / "skills").glob("*/SKILL.md"))) + 1
        and len(skills) < 2000
    )
    apex = CAPY / "skills" / "apex"  # the router; Capy has no plugin subagents
    assert len(list((apex / "references" / "agents").glob("*.md"))) == len(
        list((CORE / "agents").glob("*.md"))
    )
    for f in skills:
        desc = [
            l
            for l in f.read_text().split("\n---\n", 1)[0].split("\n")
            if l.startswith("description:")
        ]
        assert (
            desc and len(desc[0][12:].strip()) <= 1024
        ), f  # Capy rejects the plugin above 1,024


def test_agents_md_fits_antigravity_limit():
    assert len((REPO / "AGENTS.md").read_bytes()) <= 24_000


@pytest.mark.skipif(shutil.which("agy") is None, reason="agy not installed")
def test_antigravity_validates_strict():
    r = subprocess.run(
        ["agy", "plugin", "validate", str(CORE), "--strict"],
        capture_output=True,
        text=True,
    )
    # a missing logo is a note, not a failure
    assert r.returncode == 0, r.stdout + r.stderr

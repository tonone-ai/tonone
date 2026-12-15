"""
Capy Drive install tests.

Capy loads plugin skills only in cloud-machine threads, so a thread on a paired
device relies on Drive skills. scripts/install-capy-skills.py is the only path
those users have, which makes its copy policy worth pinning: it must not
clobber a locally edited skill unless asked, and --update must replace it.
"""

import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).parent.parent
SCRIPT = REPO / "scripts" / "install-capy-skills.py"


def make_plugin(root: Path, skills: dict) -> Path:
    for name, body in skills.items():
        d = root / "skills" / name
        d.mkdir(parents=True)
        (d / "SKILL.md").write_text(
            f"---\nname: {name}\ndescription: {body}\n---\n\n{body}\n"
        )
    docs = root / "docs"
    docs.mkdir()
    (docs / "output-kit.md").write_text("# output kit\n")
    return root


def run(*args):
    return subprocess.run(
        [sys.executable, str(SCRIPT), *args], capture_output=True, text=True
    )


def test_installs_skills_and_cited_docs(tmp_path):
    source = make_plugin(
        tmp_path / "plugin", {"alpha": "Alpha skill.", "beta": "Beta skill."}
    )
    drive = tmp_path / "drive"
    drive.mkdir()

    result = run("--source", str(source), "--drive", str(drive))
    assert result.returncode == 0, result.stderr
    assert (drive / "skills" / "alpha" / "SKILL.md").read_text().startswith("---")
    assert (drive / "skills" / "beta" / "SKILL.md").is_file()
    assert (drive / "docs" / "output-kit.md").is_file()
    assert "2 skills" in result.stdout


def test_keeps_a_local_edit_until_update(tmp_path):
    source = make_plugin(tmp_path / "plugin", {"alpha": "Alpha skill."})
    drive = tmp_path / "drive"
    drive.mkdir()
    run("--source", str(source), "--drive", str(drive))

    local = drive / "skills" / "alpha" / "SKILL.md"
    local.write_text("---\nname: alpha\ndescription: edited here\n---\n\nedited here\n")
    (source / "skills" / "alpha" / "SKILL.md").write_text(
        "---\nname: alpha\ndescription: changed upstream\n---\n\nchanged upstream\n"
    )

    second = run("--source", str(source), "--drive", str(drive))
    assert second.returncode == 0, second.stderr
    assert "edited here" in local.read_text()

    third = run("--source", str(source), "--drive", str(drive), "--update")
    assert third.returncode == 0, third.stderr
    assert "changed upstream" in local.read_text()


def test_dry_run_writes_nothing(tmp_path):
    source = make_plugin(tmp_path / "plugin", {"alpha": "Alpha skill."})
    drive = tmp_path / "drive"
    drive.mkdir()

    result = run("--source", str(source), "--drive", str(drive), "--dry-run")
    assert result.returncode == 0, result.stderr
    assert "would write" in result.stdout
    assert not (drive / "skills").exists()


def test_rejects_a_drive_path_that_does_not_exist(tmp_path):
    source = make_plugin(tmp_path / "plugin", {"alpha": "Alpha skill."})
    result = run("--source", str(source), "--drive", str(tmp_path / "nope"))
    assert result.returncode != 0
    assert "not a directory" in result.stderr

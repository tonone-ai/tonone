#!/usr/bin/env python3
"""Install the tonone skills into a Capy Drive scope.

Capy loads plugin skills, and runs a plugin's STDIO MCP server, only in threads
that run on a cloud machine. A thread on your own computer through the Capy
desktop app gets neither, so the plugin installs and then looks empty: `/apex`
and `$apex` find nothing. Drive skills do work there, and in every project.

This copies the generated portable/capy-full/skills tree into a Drive scope:

    python scripts/install-capy-skills.py --dry-run
    python scripts/install-capy-skills.py                  # personal scope
    python scripts/install-capy-skills.py --drive ~/.capy/drive/project-tn
    python scripts/install-capy-skills.py --update         # overwrite changed skills

Existing skills are left alone unless --update is passed, so a local edit
survives a re-run.
"""

import argparse
import shutil
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
SOURCE = REPO / "portable" / "capy-full"
DRIVE = Path.home() / ".capy" / "drive"
CITED = ("docs/output-kit.md",)


def resolve_drive(path: str | None) -> Path:
    """The Drive scope to install into: an explicit path, or the personal one."""
    if path:
        scope = Path(path).expanduser().resolve()
        if not scope.is_dir():
            sys.exit(f"{scope} is not a directory; pass the scope folder from {DRIVE}")
        return scope
    if not DRIVE.is_dir():
        sys.exit(
            f"{DRIVE} does not exist. Open Capy once, then pass --drive <scope> "
            "pointing at a folder under it."
        )
    personal = sorted(
        p for p in DRIVE.iterdir() if p.is_dir() and p.name.startswith("user-")
    )
    if len(personal) == 1:
        return personal[0]
    listed = ", ".join(p.name for p in sorted(DRIVE.iterdir()) if p.is_dir())
    sys.exit(
        f"no single personal Drive scope in {DRIVE} (found: {listed}). "
        "Pass --drive <scope> to pick one."
    )


def skills(source: Path) -> list[Path]:
    if not (source / "skills").is_dir():
        sys.exit(f"{source}/skills is missing. Run: python scripts/gen-platforms.py")
    return sorted(
        d
        for d in (source / "skills").iterdir()
        if d.is_dir() and (d / "SKILL.md").is_file()
    )


def install(source: Path, target: Path, update: bool, dry_run: bool):
    written = skipped = identical = 0
    for skill in skills(source):
        for f in sorted(skill.rglob("*")):
            if not f.is_file():
                continue
            dest = target / "skills" / skill.name / f.relative_to(skill)
            if dest.exists() and dest.read_bytes() == f.read_bytes():
                identical += 1
                continue
            if dest.exists() and not update:
                skipped += 1
                continue
            written += 1
            if not dry_run:
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(f, dest)
    for rel in CITED:
        src = source / rel
        dest = target / rel
        if not src.is_file():
            continue
        if dest.exists() and (not update or dest.read_bytes() == src.read_bytes()):
            continue
        written += 1
        if not dry_run:
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(src, dest)
    return written, skipped, identical


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--source", default=str(SOURCE), help="plugin root to read from")
    ap.add_argument(
        "--drive", help="Drive scope folder, such as ~/.capy/drive/project-tn"
    )
    ap.add_argument(
        "--update", action="store_true", help="overwrite skills that changed"
    )
    ap.add_argument("--dry-run", action="store_true", help="report, write nothing")
    args = ap.parse_args()

    source = Path(args.source).expanduser().resolve()
    target = resolve_drive(args.drive)
    found = skills(source)
    written, skipped, identical = install(source, target, args.update, args.dry_run)

    verb = "would write" if args.dry_run else "wrote"
    print(
        f"{len(found)} skills -> {target}/skills: {verb} {written} files, {identical} identical"
    )
    if skipped:
        print(
            f"{skipped} files already exist with different content; pass --update to replace"
        )
    print("Open a new thread, then type $ to list the skills.")


if __name__ == "__main__":
    main()

"""Create two offline, fictional Git projects for the project voice check."""
from pathlib import Path
import os
import sys
import json
import subprocess


def seed(parent):
    path = Path(__file__).with_name("ferries.json")
    data = json.loads(path.read_text(encoding="utf-8"))
    if set(data) != {"red", "blue"}:
        raise ValueError("Unexpected sample")
    for key, spec in data.items():
        mission = f".atelier/missions/{key}-ab12"
        if set(spec["files"]) != {
            ".atelier/config.toml",
            f"{mission}/mission.md",
            f"{mission}/decisions.md",
            "docs/checks.md",
        }:
            raise ValueError("Unexpected sample files")
        root = parent / key
        root.mkdir()
        clean = {k: os.environ[k] for k in ("PATH", "SystemRoot") if k in os.environ}
        clean.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
                     GIT_AUTHOR_NAME="Fixture", GIT_COMMITTER_NAME="Fixture",
                     GIT_AUTHOR_EMAIL="fixture@example.invalid", GIT_COMMITTER_EMAIL="fixture@example.invalid",
                     GIT_AUTHOR_DATE="2026-01-02T12:00:00Z", GIT_COMMITTER_DATE="2026-01-02T12:00:00Z")

        def git(*args):
            return subprocess.check_output(
                ["git", "-c", "core.autocrlf=false", *args],
                cwd=root,
                env=clean,
                text=True,
            ).strip()

        git("init", "--template=", "--object-format=sha1", "-q", "-b", "main")
        for name, body in spec["files"].items():
            target = root / name
            if not target.resolve().is_relative_to(root):
                raise ValueError("Unexpected sample file")
            target.parent.mkdir(exist_ok=True, parents=True)
            target.write_bytes(body.encode("utf-8"))
            git("add", "--", name)
        git("commit", "-qm", "Check " + spec["name"])
        commit = git("rev-parse", "HEAD")
        print(key, commit)
        if commit != spec["commit"]:
            raise ValueError("The sample must match the revision in the speech test.")


if __name__ == "__main__":
    seed(Path(sys.argv[1]).resolve(strict=True))

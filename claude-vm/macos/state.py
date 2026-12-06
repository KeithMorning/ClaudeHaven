"""Prepare persistent user data before mounting the current system overlay."""

import json
import os
from pathlib import Path
import re
import shutil
import sys


STATE = Path("/var/lib/haven-data")
RIME = Path("root/.local/share/fcitx5/rime")
CHROME = Path("root/.config/google-chrome")
IMAGE_ID = re.compile(r"[0-9a-f]{64}")
FORMAT = "1\n"


def directory(path):
    return not path.is_symlink() and path.is_dir()


def source_path(base, relative):
    if not directory(base):
        return None
    path = base
    for part in relative.parts[:-1]:
        path /= part
        if not directory(path):
            return None
    return path / relative.name


def copy_data(source, target, suffix=None):
    if source is None or source.is_symlink():
        return
    if source.is_file() and (suffix is None or source.suffix == suffix):
        target.parent.mkdir(parents=True, exist_ok=True)
        # Copy bytes without carrying OverlayFS xattrs or special files.
        shutil.copyfile(source, target)
    elif directory(source):
        for child in source.iterdir():
            copy_data(child, target / child.name, suffix)


def populate(legacy, target):
    for relative in (Path("root/Documents"), Path("root/.claude"), CHROME, RIME):
        (target / relative).mkdir(parents=True)
    for name, suffix in (
        ("root/Documents", None),
        ("root/.claude/history.jsonl", ".jsonl"),
        ("root/.claude/projects", ".jsonl"),
    ):
        relative = Path(name)
        copy_data(source_path(legacy, relative), target / relative, suffix)

    chrome = source_path(legacy, CHROME)
    profiles = {}
    if chrome is not None and directory(chrome):
        for profile in chrome.iterdir():
            match = re.fullmatch(r"Profile ([1-9][0-9]*)", profile.name)
            if not directory(profile) or (profile.name != "Default" and not match):
                continue
            bookmarks = target / CHROME / profile.name / "Bookmarks"
            copy_data(profile / "Bookmarks", bookmarks)
            if match and bookmarks.is_file():
                profiles[profile.name] = {"name": profile.name, "is_using_default_name": True}
    if profiles:
        (target / CHROME / "Local State").write_text(json.dumps({
            "profile": {
                "info_cache": profiles,
                "profiles_created": max(int(name.split()[1]) for name in profiles),
            }
        }), encoding="utf-8")

    for folder in (RIME, Path("root/.config/ibus/rime")):
        source = source_path(legacy, folder)
        if source is not None and directory(source):
            for entry in source.iterdir():
                dest = target / RIME / entry.name
                if not dest.exists() and (
                    entry.name.endswith((".userdb", ".userdb.txt"))
                    or entry.name == "custom_phrase.txt"
                ):
                    copy_data(entry, dest)
    for name in ("wanxiang_pure.userdb", "luna_pinyin.userdb"):
        (target / RIME / name).mkdir(exist_ok=True)
    phrases = target / RIME / "custom_phrase.txt"
    if not phrases.exists():
        seed = Path("/") / RIME / phrases.name
        copy_data(seed, phrases)
        phrases.touch(exist_ok=True)


def prepare(state, image_id):
    if not IMAGE_ID.fullmatch(image_id):
        raise ValueError("Invalid system image ID")
    data = state / "user-data"
    if data.exists() or data.is_symlink():
        if not directory(data) or (data / "format").read_text() != FORMAT:
            raise ValueError("Unsupported macOS user data format")
    else:
        staging = state / "user-data.pending"
        if staging.exists() or staging.is_symlink():
            shutil.rmtree(staging)
        staging.mkdir(mode=0o700)
        populate(state / "upper", staging)
        (staging / "format").write_text(FORMAT)
        os.sync()
        staging.rename(data)
        os.sync()


def cleanup(state, image_id):
    if not IMAGE_ID.fullmatch(image_id) or not directory(state / "system" / image_id):
        raise ValueError("Invalid active system image")
    if (state / "user-data" / "format").read_text() != FORMAT:
        raise ValueError("Unsupported macOS user data format")
    legacy = state / "upper"
    if directory(legacy):
        # Keep pre-upgrade home files accessible even if they were outside the
        # migration allowlist. Moving within ext4 does not duplicate their data.
        archive = state / "legacy-home"
        archive.mkdir(mode=0o700, exist_ok=True)
        if not directory(archive):
            raise ValueError("Invalid legacy home archive")
        for name in ("root", "home"):
            source = legacy / name
            if directory(source):
                destination = archive / name
                if destination.exists() or destination.is_symlink():
                    raise ValueError(f"Legacy home archive already contains {name}")
                source.rename(destination)
        shutil.rmtree(legacy)
    work = state / "work"
    if directory(work):
        shutil.rmtree(work)
    for layer in (state / "system").iterdir():
        if layer.name != image_id and IMAGE_ID.fullmatch(layer.name) and directory(layer):
            shutil.rmtree(layer)
    os.sync()


if __name__ == "__main__":
    try:
        if sys.argv[1] == "prepare":
            prepare(STATE, sys.argv[2])
        elif sys.argv[1] == "cleanup":
            cleanup(STATE, sys.argv[2])
        else:
            raise ValueError("Invalid state operation")
    except (OSError, ValueError) as error:
        sys.exit(f"Haven macOS state {sys.argv[1]} failed: {error}")

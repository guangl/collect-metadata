"""Prepare incoming title folders for the NAS watcher."""

import os
import re

from .catalog import TAG_RULES, VIDEO_EXT, normalize
from .filesystem import rename_folder, rename_path, target_conflicts
from .rename import plan_sidecar_moves
from .sources import FC2_NUMBER, _same_code, fc2_number


TAG_ATTRIBUTE = "user.javlibrarian.catalog-tags"
KNOWN_TAGS = {tag for _, tags in TAG_RULES for tag in tags}
FC2_PART = re.compile(r"[ ._-]*(?:(?:part|cd)[ ._-]*([1-9])|([A-D]))", re.I)


def fc2_part(stem):
    catalog = FC2_NUMBER.search(stem)
    return FC2_PART.fullmatch(stem, catalog.end() if catalog else 0)


def _part_number(part):
    return int(part[1]) if part[1] else ord(part[2].upper()) - ord("A") + 1


def intake_tags(video):
    """Read filename tags retained on the video through renames and retries."""
    try:
        value = os.getxattr(video, TAG_ATTRIBUTE).decode("utf-8")
    except (AttributeError, OSError, UnicodeError):
        return []
    return [tag for tag in value.splitlines() if tag in KNOWN_TAGS]


def prepare(source, files=()):
    """Use the catalog number and Emby part suffixes for an incoming title."""
    loose = source.is_file()
    directory = source.parent
    name = source.stem if loose else source.name
    code, tags = normalize(name)
    if not code:
        raise ValueError("Catalog number missing")
    videos = [source] if loose else [source / name for name in files]
    is_fc2 = bool(fc2_number(code))
    multipart = is_fc2 and len(videos) > 1
    if not multipart and len(videos) != 1:
        raise ValueError("Multiple videos would share the same name")

    numbered = []
    parts = []
    for video in videos:
        if not video.is_file() or video.is_symlink():
            raise ValueError("Incoming video is missing or is a symlink")
        video_code, video_tags = normalize(video.stem)
        if video_code and not _same_code(video_code, code):
            raise ValueError(f"Video catalog number {video_code} differs from {code}")
        part = fc2_part(video.stem) if is_fc2 else None
        if multipart:
            if not part:
                raise ValueError("Every FC2 video in the folder must have a part suffix")
            number = _part_number(part)
            parts.append(number)
            _, video_tags = normalize(video.stem[:part.start()])
            stem = f"{code}-part{number}"
        else:
            # A single -C may indicate Chinese subtitles. All other explicit
            # part suffixes wait for the remaining videos in the same folder.
            folder_part = fc2_part(name) if is_fc2 and not loose else None
            if any(suffix and suffix[0].lower() != "-c" for suffix in (part, folder_part)):
                raise ValueError("Place all FC2 parts together in one title folder")
            stem = code
        numbered.append((video, f"{stem}{video.suffix.lower()}", [*tags, *video_tags]))
    if multipart and sorted(parts) != list(range(1, len(parts) + 1)):
        raise ValueError("FC2 parts must start at A/1 and be consecutive and unique")

    target = directory / code
    if target_conflicts(source, target):
        raise FileExistsError(f"Catalog folder already exists: {code}")
    for sibling in directory.iterdir():
        if sibling == source or sibling.name.startswith("."):
            continue
        if sibling.is_dir():
            other, _ = normalize(sibling.name)
        elif sibling.suffix.lower() in VIDEO_EXT:
            other, _ = normalize(sibling.stem)
        else:
            continue
        if _same_code(other, code):
            raise FileExistsError(f"Another input uses catalog number {code}: {sibling.name}")

    if loose:
        video, new_name, video_tags = numbered[0]
        if plan_sidecar_moves(video, new_name):
            raise ValueError("Move the video and its sidecars into a title folder first")
        _remember_tags(video, video_tags)
        target.mkdir(mode=0o700)
        try:
            video.rename(target / new_name)
        except OSError:
            target.rmdir()
            raise
        return target

    moves = []
    for video, new_name, _ in numbered:
        moves.append((video, source / new_name))
        moves.extend(plan_sidecar_moves(video, new_name))
    destinations = set()
    for origin, destination in moves:
        key = destination.name.casefold()
        if key in destinations or origin.is_symlink() or target_conflicts(origin, destination):
            raise FileExistsError(f"Cannot safely rename to {destination.name}")
        destinations.add(key)
    for video, _, video_tags in numbered:
        _remember_tags(video, video_tags)
    renamed = []
    try:
        for origin, destination in moves:
            if origin.name != destination.name:
                rename_path(origin, destination.name)
                renamed.append((origin, destination))
        ok, message = rename_folder(source, code)
        if not ok:
            raise OSError(message)
    except OSError:
        for origin, destination in reversed(renamed):
            rename_path(destination, origin.name)
        raise
    return target


def _remember_tags(video, tags):
    if tags:
        stored = dict.fromkeys([*intake_tags(video), *tags])
        os.setxattr(video, TAG_ATTRIBUTE, "\n".join(stored).encode("utf-8"))

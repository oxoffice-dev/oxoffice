#!/usr/bin/env python3
"""Source file dates for the compile cache of the workspace crates (specs/2026-12-12-workspace-compile-cache.md).

Cargo decides that a crate is fresh by comparing the date of each of its source files with the date of its artifact.
A checkout dates every file now, so every crate looks stale and the cache of the workspace crates is useless. This
script gives cargo's comparison an answer that is true:

  save <manifest>      after a successful build: the content hash of every file git tracks, written next to the
                       artifacts. Fails when a source file of a workspace crate, as the dependency files of the build
                       list them, is not tracked: an input the hashes do not cover.
  restore <manifest>   after a checkout and a cache restore: a tracked file whose content is the one the cached
                       artifacts were built from is dated 2001-01-01, older than any artifact; a file that differs, is
                       new or was removed since keeps the date of the checkout, and so does its directory (cargo
                       reruns a build script that watches a directory when its date moves). Cargo then rebuilds
                       exactly what depends on a changed file.

Without a manifest nothing is touched: every crate is rebuilt, which is slow and never wrong.
"""
import hashlib
import json
import os
import subprocess
import sys

OLD = 978307200  # 2001-01-01, older than every artifact a cache can hold


def tracked():
    out = subprocess.run(["git", "ls-files", "-z"], capture_output=True, check=True).stdout
    return [p for p in out.decode().split("\0") if p and os.path.isfile(p) and not os.path.islink(p)]


def digest(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def parents(path):
    d = os.path.dirname(path)
    while d:
        yield d
        d = os.path.dirname(d)


def dep_info_inputs(target):
    """Every file the dependency files (`*.d`) under `target` list that lies inside the checkout, outside `target`."""
    root = os.getcwd()
    target = os.path.abspath(target)
    found = set()
    for base, _dirs, files in os.walk(target):
        for name in files:
            if not name.endswith(".d"):
                continue
            with open(os.path.join(base, name), errors="replace") as f:
                text = f.read()
            # Makefile syntax: `target: dep dep ...` (a space in a path is escaped by a backslash), then rustc's
            # `dep:` lines and `# env-dep` comments, which carry nothing more.
            text = text.replace("\\\n", " ").replace("\\ ", "\0")
            for line in text.splitlines():
                if line.startswith("#") or line.endswith(":") or ": " not in line:
                    continue
                for dep in line.split(": ", 1)[1].split():
                    path = os.path.abspath(dep.replace("\0", " "))
                    if path.startswith(root + os.sep) and not path.startswith(target + os.sep):
                        found.add(os.path.relpath(path, root).replace(os.sep, "/"))
    return found


def save(manifest, target):
    files = {p: digest(p) for p in tracked()}
    untracked = sorted(p for p in dep_info_inputs(target) if os.path.exists(p) and p not in files)
    if untracked:
        sys.exit(f"::error::the build reads files that git does not track, so the cache cannot vouch for them: {untracked[:10]}")
    os.makedirs(os.path.dirname(manifest) or ".", exist_ok=True)
    with open(manifest, "w") as f:
        json.dump(files, f)
    print(f"manifest: {len(files)} files")


def restore(manifest):
    if not os.path.exists(manifest):
        print("no manifest: nothing is dated, every crate is rebuilt")
        return
    with open(manifest) as f:
        old = json.load(f)
    now = tracked()
    dirty = set()
    for p in set(old) - set(now):  # removed since the cached build
        dirty.update(parents(p))
    same, changed = 0, []
    for p in now:
        if old.get(p) == digest(p):
            os.utime(p, (OLD, OLD))
            same += 1
        else:
            changed.append(p)
            os.utime(p, None)
            dirty.update(parents(p))
    dirs = {d for p in set(old) | set(now) for d in parents(p)}
    for d in dirs:
        if os.path.isdir(d):
            os.utime(d, None if d in dirty else (OLD, OLD))
    print(f"{same} files are what the cached build saw, {len(changed)} changed or new: {changed[:10]}")


def main():
    if len(sys.argv) < 3 or sys.argv[1] not in ("save", "restore"):
        sys.exit(__doc__)
    if sys.argv[1] == "save":
        save(sys.argv[2], sys.argv[3] if len(sys.argv) > 3 else "target")
    else:
        restore(sys.argv[2])


if __name__ == "__main__":
    main()

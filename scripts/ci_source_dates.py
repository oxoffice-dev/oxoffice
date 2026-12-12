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
import shutil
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


def dep_info(path, root, target):
    """The files of the checkout (outside `target`) that one dependency file (`*.d`) lists."""
    found = set()
    with open(path, errors="replace") as f:
        text = f.read()
    # Makefile syntax: `target: dep dep ...` (a space in a path is escaped by a backslash), then rustc's
    # `dep:` lines and `# env-dep` comments, which carry nothing more.
    text = text.replace("\\\n", " ").replace("\\ ", "\0")
    for line in text.splitlines():
        if line.startswith("#") or line.endswith(":") or ": " not in line:
            continue
        for dep in line.split(": ", 1)[1].split():
            full = os.path.abspath(dep.replace("\0", " "))
            if full.startswith(root + os.sep) and not full.startswith(target + os.sep):
                found.add(os.path.relpath(full, root).replace(os.sep, "/"))
    return found


def units(target):
    """(dependency file, fingerprint folders of its unit) for every unit of every profile folder under `target`."""
    for base, dirs, files in os.walk(target):
        if os.path.basename(base) != "deps":
            continue
        fingerprints = os.path.join(os.path.dirname(base), ".fingerprint")
        if not os.path.isdir(fingerprints):
            continue
        folders = os.listdir(fingerprints)
        for name in files:
            if name.endswith(".d"):
                suffix = "-" + name[: -len(".d")].rsplit("-", 1)[-1]
                yield os.path.join(base, name), [os.path.join(fingerprints, d) for d in folders if d.endswith(suffix)]


def dep_info_inputs(target):
    """Every file the dependency files (`*.d`) under `target` list that lies inside the checkout, outside `target`."""
    root, target = os.getcwd(), os.path.abspath(target)
    found = set()
    for base, _dirs, files in os.walk(target):
        for name in files:
            if name.endswith(".d"):
                found |= dep_info(os.path.join(base, name), root, target)
    return found


def sweep_stale_units(target):
    """Forget the units this run did not build or check: a source file of theirs is newer than their artifact.

    A restore dates a changed file now. Cargo, asked to build a unit, rebuilds it and so settles the question. A
    unit that no command of the run asked for (a leg that stopped building it) keeps its artifact from older sources;
    the manifest written below says the files are now what they are, so a later run would call that artifact fresh.
    Its fingerprint folder is removed here: cargo then builds the unit again, from whatever its sources are then.
    """
    root, target = os.getcwd(), os.path.abspath(target)
    removed = 0
    for dep_file, folders in units(target):
        inputs = dep_info(dep_file, root, target)
        for folder in folders:
            stamp = os.path.join(folder, "invoked.timestamp")
            if not os.path.exists(stamp):
                continue
            built = os.stat(stamp).st_mtime
            if any(os.path.exists(p) and os.stat(p).st_mtime > built for p in inputs):
                shutil.rmtree(folder)
                removed += 1
    return removed


def covered(path, files):
    """A tracked file, or a directory (a build script that watches one) whose every file is tracked."""
    if os.path.isdir(path):
        return all(
            os.path.join(base, name).replace(os.sep, "/") in files
            for base, _dirs, names in os.walk(path)
            for name in names
        )
    return path in files


def save(manifest, target):
    files = {p: digest(p) for p in tracked()}
    untracked = sorted(p for p in dep_info_inputs(target) if os.path.exists(p) and not covered(p, files))
    if untracked:
        sys.exit(f"::error::the build reads files that git does not track, so the cache cannot vouch for them: {untracked[:10]}")
    removed = sweep_stale_units(target)
    os.makedirs(os.path.dirname(manifest) or ".", exist_ok=True)
    with open(manifest, "w") as f:
        json.dump(files, f)
    print(f"manifest: {len(files)} files; {removed} units that this run did not build are forgotten")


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

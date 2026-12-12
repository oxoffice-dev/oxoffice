#!/usr/bin/env python3
"""Tests of scripts/ci_source_dates.py, on a throwaway git repository."""
import os
import subprocess
import sys
import tempfile
import time
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ci_source_dates as dates  # noqa: E402


def git(*args):
    subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", *args], check=True, capture_output=True)


class SourceDates(unittest.TestCase):
    def setUp(self):
        self.old_cwd = os.getcwd()
        self.tmp = tempfile.TemporaryDirectory()
        os.chdir(self.tmp.name)
        git("init", "-q")
        os.makedirs("crates/a/src")
        os.makedirs("crates/b/src")
        for name in ("crates/a/src/lib.rs", "crates/a/src/m.rs", "crates/b/src/lib.rs"):
            with open(name, "w") as f:
                f.write(f"// {name}\n")
        with open(".gitignore", "w") as f:
            f.write("target/\n")
        git("add", "-A")
        git("commit", "-qm", "init")
        os.makedirs("target/scaling")
        self.manifest = "target/scaling/h.json"

    def tearDown(self):
        os.chdir(self.old_cwd)
        self.tmp.cleanup()

    def mtime(self, path):
        return int(os.stat(path).st_mtime)

    def save(self):
        dates.save(self.manifest, "target")

    def test_unchanged_files_are_dated_old_and_changed_or_new_ones_now(self):
        self.save()
        with open("crates/a/src/m.rs", "a") as f:
            f.write("// changed\n")
        with open("crates/b/src/new.rs", "w") as f:
            f.write("// new\n")
        git("add", "-A")
        os.utime("crates/a/src/m.rs", (dates.OLD, dates.OLD))  # even a changed file with an old date is dated now
        dates.restore(self.manifest)
        now = time.time()
        self.assertEqual(self.mtime("crates/a/src/lib.rs"), dates.OLD)
        self.assertEqual(self.mtime("crates/b/src/lib.rs"), dates.OLD)
        self.assertGreater(self.mtime("crates/a/src/m.rs"), now - 60)
        self.assertGreater(self.mtime("crates/b/src/new.rs"), now - 60)
        # the directory of a changed file keeps the date of the checkout, the other one is old
        self.assertGreater(self.mtime("crates/a/src"), now - 60)
        self.assertGreater(self.mtime("crates/b/src"), now - 60)

    def test_a_removed_file_dirties_its_directory(self):
        self.save()
        git("rm", "-q", "crates/a/src/m.rs")
        os.utime("crates/a/src", (dates.OLD, dates.OLD))
        dates.restore(self.manifest)
        self.assertGreater(self.mtime("crates/a/src"), time.time() - 60)
        self.assertEqual(self.mtime("crates/b/src"), dates.OLD)

    def test_without_a_manifest_nothing_is_dated(self):
        before = self.mtime("crates/a/src/lib.rs")
        dates.restore(self.manifest)
        self.assertEqual(self.mtime("crates/a/src/lib.rs"), before)
        self.assertNotEqual(before, dates.OLD)

    def test_a_build_input_git_does_not_track_refuses_the_manifest(self):
        with open("generated.rs", "w") as f:
            f.write("// not tracked\n")
        with open("target/scaling/x.d", "w") as f:
            f.write("target/scaling/x: crates/a/src/lib.rs generated.rs\n\ngenerated.rs:\n")
        with self.assertRaises(SystemExit):
            self.save()
        os.remove("generated.rs")  # a path that does not exist is not an input
        self.save()

    def test_a_path_with_a_space_is_one_path(self):
        with open("target/scaling/y.d", "w") as f:
            f.write("target/scaling/y: crates/a/src/lib.rs untracked\\ name.rs\n")
        with open("untracked name.rs", "w") as f:
            f.write("// not tracked\n")
        with self.assertRaises(SystemExit):
            self.save()


if __name__ == "__main__":
    unittest.main()

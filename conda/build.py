"""Install the release wheel staged in conda/dist into the conda prefix, as it is, without its launcher.

The recipe's entry_points make the installer write the `oxoffice` launcher on the user's machine. The one pip writes
here names the build machine's Python, which nothing rewrites inside a Windows .exe. The wheel's RECORD still lists it,
which nothing reads in a conda package (no pip uninstall, no pip check).
"""

import subprocess
import sys
import sysconfig
from pathlib import Path

wheels = sorted(str(p) for p in Path.cwd().glob("*.whl"))
if len(wheels) != 1:
    sys.exit(f"expected one oxoffice wheel, found {wheels}")
subprocess.run(
    [sys.executable, "-m", "pip", "install", "--no-deps", "--no-index", "--no-build-isolation",
     "--no-compile", "--disable-pip-version-check", wheels[0]],
    check=True,
)
scripts = Path(sysconfig.get_path("scripts"))
launchers = [p for p in scripts.glob("oxoffice*") if p.stem == "oxoffice"]
if not launchers:
    sys.exit(f"pip wrote no oxoffice launcher in {scripts}")
for launcher in launchers:
    print(f"removing {launcher}: the installer writes it from the recipe's entry_points")
    launcher.unlink()

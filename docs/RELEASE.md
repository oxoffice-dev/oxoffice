# Release

One manual workflow, no manual tags, no hand-edited changelog.

## Cutting a release

1. Make sure `main` is green. The release runs the full checks beside the
   builds, on the dispatched commit (about 25 minutes), and publishes nothing
   unless they are green; PR CI skips the full corpus walks, so this is where
   snapshot drift shows. A failed check is fixed on `main` and the release
   dispatched again; when the failure is a flake, the failed jobs of the run
   are re-run. To know earlier, run them on `main` first:
   `gh workflow run full-checks.yml --ref main`.
2. Check that the skills still work with the release: they name the
   commands and the `oxoffice <format> guide` pages, and the guide (whose
   Python names and examples this repository's CI checks) carries the
   rest. Build the command line of that commit (`cargo build -p
   oxoffice-cli`), then, in a checkout of
   [oxoffice-skills](https://github.com/oxoffice-dev/oxoffice-skills), run
   `OX=/abs/path/to/target/debug/oxoffice python tests/check_skills.py
   plugin/skills --commands` (an absolute path: it runs from the skills
   checkout): every command a skill names runs, or answers `--help` with
   each flag it cites. The `oxoffice python` lines fail and the run exits 1
   on them alone, as the standalone binary carries no Python; any other
   failure is a gap. A command removed or renamed is adapted in the skills
   in a pull request there, published per its `RELEASE.md` once this
   release is on PyPI, with their `oxoffice>=` floor raised when they cite
   something new.
3. Check the vendored third-party crates: `vendor/zune-jpeg` is the
   0.5.16-rc3 source of zune-jpeg (see the comment above `[patch.crates-io]`
   in `Cargo.toml`). Look on crates.io whether zune-jpeg 0.5.16 is published
   (`cargo info zune-jpeg@0.5.16`, or the crate's versions page); if it is,
   drop `vendor/` and the patch, pin the published version in
   `[workspace.dependencies]` and run `cargo update --workspace`. If another
   third-party crate is ever vendored, list it here too.
4. Write the highlights: three to six Markdown bullets on the big changes of
   the release, for a reader in a hurry (what a user can now do, what got
   faster, what breaks), each with its pull request. Then Actions,
   **Release**, **Run workflow** from `main`, with the version and the
   highlights (`\n` for a new line in the form), or
   `gh workflow run release.yml -f version=X.Y.Z -f highlights="$(cat highlights.md)"`.
   The release refuses empty highlights. Once it has started,
   merging into `main` is fine. Every build job checks out the commit the run was
   dispatched on and sets the version in its own workspace
   (`scripts/set_version.py`, then `cargo update --workspace`): the binaries,
   the wheels and the sdist all come from that one commit. Each wheel is
   installed on its platform and opens, edits, saves, reopens and renders
   four corpus files on the main thread (`scripts/wheel_smoke.py --files`,
   about a minute), and each conda package is built and tested into a local
   channel. The JavaScript package is built too (`scripts/build_js_package.py`,
   with `wasm-bindgen` of the version in `Cargo.lock` and binaryen 132's
   `wasm-opt`, both pinned in `.github/actions/js-tools`), its tarball is
   installed into an empty project and used from Node.js, its PDFs are
   compared byte for byte with the ones the Linux CLI of the same run makes
   (`scripts/js_package_smoke.py --reference-cli`), and the demo page with the
   package inside is used in a browser (`scripts/js_demo_check.py`). The stack
   a script needs is measured by the full checks (the job "Full checks"
   of the run), not here.
5. Only once all of that is green, the last job sets the version again on
   the dispatched commit, prepends the release's section to `CHANGELOG.md`
   with git-cliff, commits
   `chore(release): vX.Y.Z` on top of that commit and tags it: the tag holds
   exactly the tree every job built, plus the version and the changelog. It
   builds the remaining assets and the release notes, then pushes `main` and
   the tag in one atomic push (both land or neither does), and publishes the
   GitHub release, then the demo page on GitHub Pages, PyPI and prefix.dev.

If `main` did not move during the run, it is fast-forwarded to the version
commit. If pull requests merged meanwhile, they are not in the release:
`main` gets a merge commit, `chore(release): merge vX.Y.Z into main`, whose
parents are the current `main` and the version commit, so the tag stays on
`main`'s history and git-cliff puts those pull requests in the next release.
A conflict in that merge is resolved by the workflow: `CHANGELOG.md` takes
the release's, `Cargo.toml` and `Cargo.lock` take `main`'s, and the version is
set again on them (a crate added during the run gets it too).

The full checks of the run build a release-profile Linux wheel, open, edit,
save and render the whole corpus with it on the main thread, then measure the
smallest thread stack the same work needs and fail above its budget, 1 MiB
(`STACK_BUDGET_KIB`): the main thread of most Windows programs that embed
Python. The job's summary shows the measure.

### When a run fails

Nothing reaches `main` or the tags before every build, wheel check and asset
is done: the push is the last step but the GitHub release.

- **A build, a check or an asset fails**: nothing was pushed. A transient
  failure is retried with **Re-run failed jobs**. Otherwise fix the cause on
  `main` and run the same version again.
- **The push is refused five times**: nothing was pushed. If `main` kept
  moving, **Re-run failed jobs**; if a rule or the token's permissions
  refused it (the job log says), fix that first.
- **The GitHub release fails** after the push: **Re-run failed jobs**. The
  last job finds the tag on the version commit it made and goes on; it stops
  if the tag is on any other commit. A new run of the same version stops at
  once, since the tag exists. If it keeps failing, delete the tag and any
  half-made release (`gh release delete vX.Y.Z --cleanup-tag --yes`, or
  `git push --delete origin vX.Y.Z` when no release was made), fix the cause
  on `main` and run the same version again; the version commit already
  merged into `main` stays.
- **The Pages deployment fails** after the GitHub release: **Re-run failed
  jobs**, or run **Pages** (`pages.yml`) from Actions: it redeploys the demo
  from the tarball and the Linux wheel of an existing release (`tag`, the
  latest by default; anything but the tag of a release is refused) without a
  new release, with the page files of the ref it runs on. The wheel makes the
  sample files of the page; the build job is read-only and the deploy job only
  deploys. A fix of the page ships
  that way, once it is on `main`. The site has no state: each deployment
  replaces all of it.
- **PyPI fails** after the GitHub release: **Re-run failed jobs**: it skips
  files already uploaded.
- **prefix.dev fails** after the GitHub release: **Re-run failed jobs**
  (the built packages are kept as artifacts for 90 days), or
  run **Conda** (`conda.yml`) from Actions with the release's tag: it builds
  each package again from the wheels the release published (checked against
  its `SHA256SUMS`) and the recipe of the ref it runs on, tests it on its
  platform, and uploads from Linux, skipping packages already on the channel.
  A fix of the packaging reaches a release already out that way, with a new
  build number in `conda/recipe.yaml`; `dry_run` builds and tests on every
  platform without uploading, to check such a fix on its branch. Publish
  from `main` only: the recipe and licences of the ref the run is on are
  the ones packaged, whatever the tag. A fix of the
  workflow ships that way, once it is on `main` (a re-run keeps the workflow
  of the release's commit).

## Versions

SemVer, one version for every crate and the wheel. While we are in 0.x, a
breaking change bumps the minor version and anything else the patch version.
No prereleases yet: the workflow only takes `X.Y.Z`. A prerelease would need
its PEP 440 and conda spellings (`0.2.0rc1`, no `-`) and a GitHub release
that is not marked latest, which the installers would otherwise pick.
`scripts/set_version.py` is the only thing that writes the version.

## What a release carries

| Asset | Contents |
| --- | --- |
| `oxoffice-X.Y.Z-<target>.tar.gz` / `.zip` | the `oxoffice` binary for Linux (x86_64, aarch64, glibc 2.28+), macOS (arm64, x86_64), Windows (x86_64) |
| `oxoffice-X.Y.Z-cp310-abi3-*.whl` | the Python package with the `oxoffice` command, Python 3.10+ |
| `oxoffice-X.Y.Z.tar.gz` | the source distribution |
| `oxoffice-X.Y.Z.tgz` | the JavaScript package (`npm install <asset URL>`): a WebAssembly module per format, the shared fonts, types |
| `install.sh`, `install.ps1` | the one-line installers of the CLI |
| `oxoffice-X.Y.Z-limitations.md` | the known limitations of this release, as `oxoffice limitations` lists them |
| `oxoffice-X.Y.Z.spdx.json` | the SBOM |
| `SHA256SUMS` | checksums of every asset |
| `oxoffice-X.Y.Z.provenance.sigstore.json` | the signed build provenance of every asset |

Check a downloaded file with `sha256sum -c SHA256SUMS --ignore-missing` and
`gh attestation verify <file> --repo oxoffice-dev/oxoffice`.

The same wheels and the sdist go to PyPI, and the wheels are repackaged for
conda and uploaded to the `hadim/oxoffice` channel on prefix.dev, both through
trusted publishers (environments `pypi` and `conda`) with attestations. Each
conda package is built and tested on its own platform, and all of them are
uploaded from Linux (`conda.yml`): on macOS, rattler-build reaches Sigstore
through the system TLS stack, which has no TLS 1.3, and Sigstore's TUF
repository accepts nothing older. The channel's trusted publishers name both
`release.yml` and `conda.yml`, environment `conda`.
The JavaScript package is published nowhere else: the release asset is the
distribution (npm publish, and with it jsDelivr and unpkg, only if people ask).
GitHub Pages (<https://oxoffice-dev.github.io/oxoffice/>, source "GitHub
Actions") hosts the demo page only, with the release's package inside it at an
internal path; it is not an address to import from.
crates.io and conda-forge are not published yet. How users install each
channel is in [INSTALL.md](INSTALL.md).

## Changelog

`CHANGELOG.md` is generated from the conventional commits of `main` by
git-cliff (`cliff.toml`): each release prepends its own section
(`--unreleased --prepend`), so earlier sections are never rewritten, and
`scripts/release_highlights.py` puts the workflow's `highlights` input first in
that section and in the GitHub release notes. Commit titles are the changelog, and pull requests
are squash merged under their title, which is why pull request titles are
checked. Preview it locally with
`uvx git-cliff --unreleased`.

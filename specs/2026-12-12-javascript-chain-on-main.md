---
date: 2026-12-12
status: accepted
scope: ci
---

# The JavaScript chain runs on main, a wasm guard runs on pull requests

## Context

After the workspace compile cache (#1009, #1012, #1013) a warm pull request run takes 5:32 to 5:48 (#1000).
The longest path is the JavaScript chain: the package build (fat LTO, 240-260 s, no workspace cache) and then the
browser checks (about 50 s). The package is little used but deployed at every release.

Until now the `scope` job ran the chain on a pull request when it touched any workspace crate the bindings depend on,
directly or not: that is every docx, pptx or xlsx change (38 of the last 40 merged pull requests touch `oxoffice-docx`).

## Decision

- On a pull request the chain (package build, reference CLI, samples, smoke test, demo page) runs only when the change
  touches what the package and the page are made of **directly**: the three `*-wasm` crates, `oxoffice-wasm-support`,
  the font files and list the package script reads (`crates/oxoffice-layout/fonts`, `bundled_fonts.rs`), `Cargo.toml`,
  `Cargo.lock`, `rust-toolchain.toml`, `scripts/*js*`, `site/`, the `js-tools` and `pinned-rust` actions, `ci.yml`,
  `pages.yml`, `release.yml`, and the root `LICENSE` and `NOTICE` the package script copies (and checks the wording of). `scripts/js_package_inputs.py` lists the crate paths.
- Every other pull request runs the guard that already exists in the `checks` job: `cargo check --target
  wasm32-unknown-unknown` of the three bindings and the workbook facade. A change that breaks the wasm build still
  fails the pull request; what it no longer shows is a change of behaviour of the module, which the smoke test and the
  page would catch.
- Every push to main, every dispatch and the release (which gates on the same chain) run it as before: a behaviour
  regression of a shared crate is found on main, after the merge.

- What a pull request no longer checks, and main does: the size budgets of the modules, the smoke test against the
  reference CLI and the demo page. The guard is a dev-profile `cargo check`: it catches a compile error for wasm32,
  not a failure of the `wasm` profile, wasm-bindgen or wasm-opt.

## Measured

See the pull request.

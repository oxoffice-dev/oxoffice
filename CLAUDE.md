# CLAUDE.md

oxoffice: Word, PowerPoint and Excel files in pure Rust (workbooks open, save,
read, edit and are made new), with a Rust API, one `oxoffice` CLI and one
`oxoffice` Python package as equals.
A friendly fork of rdocx, see [NOTICE](NOTICE).

## Read when the task needs it

Not all of it, and not again in the same session: `grep '^#'` the page, then
read the section.

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): crates, dependency rule,
  model conventions, what is deliberately wrong.
- [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md): the loop, reviews, issues,
  commands.
- [docs/TESTING.md](docs/TESTING.md): test switches, scaling, render and
  writings tests. [docs/CI.md](docs/CI.md): the workflows.
  [docs/JAVASCRIPT.md](docs/JAVASCRIPT.md): the npm package and the demo.
- [specs/README.md](specs/README.md): when and how to write a spec.
- Roadmap: the open issues labelled `roadmap`, one per workstream; the
  principles are in
  [README.md](README.md#-how-the-library-is-meant-to-be-used).

## Rules

1. **Spec first** for any non-trivial change. `docs/` is a snapshot of today,
   `specs/` the timestamped log. Update both proactively.
2. **Conventional commits**, lowercase subject. Never commit or push unless
   asked. No `Co-Authored-By` or other attribution lines.
3. **Rust facade first**, then the CLI where it makes sense, then Python. A
   feature is done when it reaches all three, a new command declares its
   `Python:` line in its help, and the agent guide (`oxoffice <fmt> guide`)
   says how to use it (a task of more than one call gets an example). See
   [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md#the-agent-guide).
4. **Tests come with the change.** Name a test after the behaviour, never
   after a ticket. Run what you touched locally; CI runs the unit,
   integration and Python tests. A test that reaches the operating system
   goes in a `mod system` block (Rust) or a file of the `SYSTEM` list
   (Python); every CI job stays under five minutes ([docs/CI.md](docs/CI.md)).
5. **Exclude the Python crates from workspace `cargo test`**, they cannot link
   a test binary.
6. **Never open documents in Word, PowerPoint or another GUI app** and leave
   them open. LibreOffice headless for checks. Scripts that drive Word or
   PowerPoint close every document and quit.
7. **Keep unmodelled XML verbatim and child order exact.** See the model
   conventions in the architecture doc.
8. **Avoid known limitations.** A case a real file or a known producer can
   hit is fixed, not documented; one no real file and no producer shows is
   refused with a plain message naming no limitation id. A limitation
   stays only for a case that can happen and cannot be fixed now: one JSON
   file in `crates/oxoffice-cli/limitations/` named by its id (shown by
   `oxoffice limitations`), added with its issue, removed with the fix. The
   release builds the page; `docs/LIMITATIONS.md` is not committed. See
   [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md#known-limitations).
9. **An independent review before every merge**, posted on the pull request;
   every finding answered first (fixed, or why it is not a defect; a major
   is fixed unless the maintainer waives it), in one follow-up push. Sized
   by reach, not only by lines: read by a non-author (about 100 product
   lines or fewer, local reach, with a test that fails without the fix;
   docs; tests-only rows; pure moves), light (a fresh agent, read only:
   about 250 lines or fewer away from the core edit path, CI, and any small
   change with a wide reach: package readers and writers, open and save of
   every file, limits and refusals, identifier allocation) or full (a fresh
   agent, builds only its own tests, at most three mutation checks: larger
   changes and the core edit path). The author runs the loop and launches
   the reviewer with the review brief and the pull request's number only.
   No delta review, except when a major's fix is a redesign (over about 150
   product lines); otherwise a major's fix merges on its proof (a test that
   fails without it, suite and clippy green, the fix diff read). A minor is
   fixed in the pull request when the fix is cheap, with its proof, and not
   re-reviewed; a follow-up issue only for a real defect the pull request
   cannot carry, at most one per pull request, grouping its findings. See
   [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md#independent-review).
10. **Issues and fixes: finish what you start.** Fix the class, not the
    instance; a pull request closes its issue, and what it leaves stays
    in that issue; one root cause, one issue. Every issue has a severity
    (`S1`-`S4`), an area, a size (`size: XS`-`XL`) and a "Seen with"
    line. See
    [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md#issues-and-fixes).
11. **Design the trap away before labelling it.** A surprise in the API (a
    value accepted and ignored, an order that matters, a misleading
    default, a result that looks complete and is not) is removed in the
    code first: make the wrong call impossible, make the right thing the
    default, refuse it with a plain error, or report what was left out. A
    note in a docstring, the docs, a skill or a limitation file is the
    fallback when the design cannot change now, and the pull request says
    why. See
    [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md#design-before-labels).

## Spend few tokens

Every call reads the whole conversation again: its length, times the number
of calls, is the cost of a session.

- One session per pull request or topic. A new topic starts a new session,
  from a short written handover.
- Exploring (more than about five files, a log, a long output) goes to a
  subagent that returns the conclusion with `file:line`, not the text.
- Find the item first (`grep -n 'fn name'`), read its lines once, and keep
  command output short (`tail`, `grep`, `-q`).

## Commands

```bash
cargo check -p <crate> --all-targets
cargo test -p <crate>
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo clippy --workspace --all-targets --all-features --profile scaling -- -D warnings
cargo fmt --all
cargo build -p oxoffice-cli
maturin develop -m crates/oxoffice-py/Cargo.toml
```

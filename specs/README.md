# Specs

Timestamped, scoped records of what we decide to build and why.

`docs/` describes the project as it is today. `specs/` is the evolution log:
the plan before a change, then what shipped and what we learned.

## When to write one

Write a spec **before** any non-trivial change: a new feature, a public API
change in Rust, the CLI or Python, a format or output change, a refactor that
moves responsibilities, a test or release process change. The pull request
that implements it links the spec.

Skip it for bug fixes with an obvious cause, small internal refactors,
dependency bumps and documentation.

## Convention

- One file per topic, named `YYYY-MM-DD-kebab-name.md`. The date is the day
  the spec is opened. It never changes afterwards.
- Front matter:

  ```yaml
  ---
  date: YYYY-MM-DD
  status: draft | accepted | shipped | superseded | abandoned | reference
  scope: short tag (docx, pptx, xlsx, cli, python, perf, tests, release, ...)
  ---
  ```

- Sections:
  - **Context**: the problem, with numbers when there are any.
  - **Decision**: what we do, and what we deliberately do not do.
  - **Plan**: the steps or pull requests, and how each one is checked.
  - **Learnings** (or **Outcome**): added when the work ships.
  - **Links**: issues, pull requests, earlier specs.
- Keep it tight. A spec is a record, not a tutorial, and not a ledger.
- `draft` while it is discussed, `accepted` when work starts, `shipped` when
  it is merged. A spec that is replaced says `superseded` and links forward.
  Never delete one.

## Index

| Date | Title | Status |
| --- | --- | --- |
| 2026-11-20 | [A friendly fork of rdocx](2026-11-20-friendly-fork-of-rdocx.md) | accepted |
| 2026-11-20 | [Names, packaging and versions](2026-11-20-names-packaging-versions.md) | shipped |
| 2026-11-20 | [CI and release from scratch](2026-11-20-ci-and-release.md) | accepted |
| 2026-11-20 | [A test suite from scratch](2026-11-20-test-suite-from-scratch.md) | accepted |
| 2026-11-20 | [Skill helpers move into the library](2026-11-20-skill-helpers-in-the-library.md) | shipped |
| 2026-11-20 | [Known limitations, readable from the CLI and Python](2026-11-20-known-limitations-in-the-cli.md) | shipped |
| 2026-11-21 | [Corpus at scale and behaviour tests by area](2026-11-21-corpus-at-scale-and-behaviour-tests.md) | shipped |
| 2026-11-21 | [An independent review before every merge](2026-11-21-independent-review-before-merge.md) | shipped |
| 2026-11-21 | [Lighter CI on pull requests](2026-11-21-lighter-ci-on-pull-requests.md) | superseded |
| 2026-11-21 | [Nightly scaling on macOS and Windows](2026-11-21-nightly-scaling-on-macos-and-windows.md) | superseded |
| 2026-11-21 | [main builds on Linux, with one run waiting](2026-11-21-main-on-linux-with-one-waiting-run.md) | superseded |
| 2026-11-21 | [A faster build job](2026-11-21-faster-build-job.md) | shipped |
| 2026-11-21 | [A check without debug assertions on every pull request](2026-11-21-check-without-debug-assertions.md) | shipped |
| 2026-11-21 | [Code inspection and refactoring](2026-11-21-code-inspection-and-refactoring.md) | accepted |
| 2026-11-21 | [Edit cost at the root](2026-11-21-edit-cost-at-the-root.md) | accepted |
| 2026-11-21 | [Edit cost: publishing the one block an edit touched](2026-11-21-edit-cost-one-block-publication.md) | accepted |
| 2026-11-21 | [Fillable PDF forms](2026-11-21-fillable-pdf-forms.md) | shipped |
| 2026-11-21 | [Text list style levels live on the heap](2026-11-21-text-list-style-levels-on-the-heap.md) | shipped |
| 2026-11-21 | [Comparison: bookmark ids and generated TOC names are no change](2026-11-21-comparison-bookmark-identities.md) | shipped |
| 2026-11-21 | [Comparison: a footnote whose reference moved](2026-11-21-comparison-moved-footnotes.md) | shipped |
| 2026-11-21 | [A whole paragraph's simple field is tracked as Word tracks it](2026-11-21-simple-field-retired-with-its-paragraph.md) | shipped |
| 2026-11-21 | [Release wheels run on the main thread before publishing](2026-11-21-release-wheel-smoke-test.md) | shipped |
| 2026-11-21 | [Render fidelity: a baseline on every pull request, Word, PowerPoint and LibreOffice every night](2026-11-21-render-fidelity.md) | accepted |
| 2026-11-21 | [The limitations page is built at release](2026-11-21-limitations-page-built-at-release.md) | accepted |
| 2026-11-21 | [Python core property dates and shared helpers](2026-11-21-python-core-property-dates-and-shared-helpers.md) | accepted |
| 2026-11-21 | [Embedded content and signatures in oxoffice-opc](2026-11-21-embedded-content-and-signatures-in-opc.md) | shipped |
| 2026-11-21 | [Consumer workflows: the suite checks what a first user does](2026-11-21-consumer-workflows.md) | accepted |
| 2026-11-21 | [One rule for every Python length argument](2026-11-21-one-rule-for-python-length-arguments.md) | accepted |
| 2026-11-21 | [The release pushes main and the tag after every build is green](2026-11-21-release-pushes-after-the-builds.md) | shipped |
| 2026-11-22 | [One CI for pull requests and main, the full sets at night](2026-11-22-one-ci-for-pull-requests-and-main.md) | accepted |
| 2026-11-22 | [A short release: build, check each package, publish](2026-11-22-a-short-release.md) | accepted |
| 2026-11-22 | [Every release opens with its highlights](2026-11-22-release-highlights.md) | shipped |
| 2026-11-22 | [A smaller test suite: the docx tests that run 99 % of the lines](2026-11-22-a-smaller-test-suite.md) | accepted |
| 2026-11-22 | [PowerPoint binding: owners that do not depend on their slide position](2026-11-22-pptx-binding-owners-independent-of-slide-position.md) | shipped |
| 2026-11-22 | [A field operand that joins text and nested fields](2026-11-22-joined-field-operands.md) | accepted |
| 2026-11-22 | [A line break keeps where its text restarts](2026-11-22-line-break-clear.md) | shipped |
| 2026-11-22 | [Cut and pasted content keeps its bookmarks whole and its ids unique](2026-11-22-cut-content-keeps-its-bookmarks-and-ids.md) | accepted |
| 2026-11-22 | [Characters XML cannot carry: refused or dropped at the setter](2026-11-22-characters-xml-cannot-carry.md) | shipped |
| 2026-11-23 | [A deck draws the characters its fonts lack with a system font](2026-11-23-deck-system-font-fallback.md) | shipped |
| 2026-11-23 | [Restarting a list item numbered through its style](2026-11-23-restart-a-style-numbered-list-item.md) | shipped |
| 2026-11-23 | [Date controls with a time, and the US Gregorian calendar](2026-11-23-date-controls-with-times.md) | shipped |
| 2026-11-23 | [One font record addressed by its index](2026-11-23-font-records-by-index.md) | shipped |
| 2026-11-23 | [Comparison: endnotes compared like footnotes](2026-11-23-comparison-endnote-custody.md) | shipped |
| 2026-11-23 | [A note's custom mark held by the child after its reference](2026-11-23-a-note-mark-held-by-its-child.md) | shipped |
| 2026-11-23 | [A tagged link holds its text](2026-11-23-tagged-link-text.md) | shipped |
| 2026-11-23 | [Comparison: a bookmark both versions hold, in a paragraph replaced whole](2026-11-23-comparison-shared-bookmarks-in-replaced-paragraphs.md) | shipped |
| 2026-11-23 | [Chicago marks in the exports and in note policies](2026-11-23-chicago-marks.md) | shipped |
| 2026-11-23 | [Every OfficeMath construct is drawn](2026-11-23-every-officemath-construct-drawn.md) | shipped |
| 2026-11-23 | [Compare adds, removes and moves block content controls whole](2026-11-23-compare-block-content-controls.md) | shipped |
| 2026-11-23 | [Equation constructs as tall as Word draws them](2026-11-23-equation-sizes-as-word.md) | shipped |
| 2026-11-23 | [Equations in the RTF and ODT exports](2026-11-23-equations-in-rtf-and-odt.md) | shipped |
| 2026-11-23 | [A link in a paragraph added or removed whole is tracked as a HYPERLINK field](2026-11-23-whole-paragraph-hyperlink-as-field.md) | shipped |
| 2026-11-23 | [RTF keeps paragraph styles and section layout](2026-11-23-rtf-styles-and-sections.md) | shipped |
| 2026-11-23 | [A tracked insertion holds its simple fields as runs](2026-11-23-simple-fields-read-in-tracked-insertions.md) | shipped |
| 2026-11-23 | [Bibliography: every source type in every style, from the CLI and Python](2026-11-23-bibliography-styles-and-bindings.md) | shipped |
| 2026-11-24 | [Word binding: body handles follow their element across insertions and removals](2026-11-24-body-handles-follow-their-element.md) | accepted |
| 2026-11-24 | [Edit cost: one body paragraph edited in place](2026-11-24-one-body-paragraph-edited-in-place.md) | accepted |
| 2026-11-24 | [Edit cost: staged edits run in place](2026-11-24-staged-edits-in-place.md) | accepted |
| 2026-11-24 | [Word binding: a body splice updates the owner index in place](2026-11-24-word-owner-index-updated-in-place.md) | accepted |
| 2026-11-25 | [One block location resolver: paragraphs and ends inside block content controls](2026-11-25-block-locations-inside-content-controls.md) | accepted |
| 2026-11-25 | [Equivalent XML writings give the same result](2026-11-25-equivalent-xml-writings.md) | accepted |
| 2026-11-25 | [Full checks on demand](2026-11-25-full-checks-on-demand.md) | shipped |
| 2026-11-25 | [Edit cost: references found by a walk of what the body writes](2026-11-25-written-fragment-walk.md) | accepted |
| 2026-11-26 | [An element with nothing inside reads the same in both writings](2026-11-26-empty-elements-with-end-tags.md) | accepted |
| 2026-11-26 | [A table written in a block content control has a location](2026-11-26-block-control-table-locations.md) | accepted |
| 2026-11-26 | [A Word part written with the default namespace can be edited](2026-11-26-word-parts-with-a-default-namespace.md) | shipped |
| 2026-11-26 | [Resolving a removed last mark and the controls a resolution empties](2026-11-26-resolving-a-removed-last-mark.md) | accepted |
| 2026-11-27 | [A container empty in one version compares as one empty paragraph](2026-11-27-an-empty-container-compares-as-one-empty-paragraph.md) | accepted |
| 2026-11-27 | [Writing revisions and comments](2026-11-27-writing-revisions-and-comments.md) | accepted |
| 2026-11-27 | [Workbooks: open and save without loss, read and edit cells, a new workbook](2026-11-27-xlsx-open-read-edit.md) | accepted |
| 2026-11-27 | [Number format codes to the text Excel displays](2026-11-27-number-format-codes.md) | accepted |
| 2026-11-28 | [A faster CI for pull requests: parallel, sharded, light on macOS and Windows](2026-11-28-faster-pull-request-ci.md) | accepted |
| 2026-11-28 | [Workbooks, second set: compute formulas, restructure, write objects, compare](2026-11-28-xlsx-compute-restructure.md) | draft |
| 2026-11-28 | [Workbooks: render to PDF and PNG](2026-11-28-xlsx-render.md) | draft |
| 2026-11-29 | [Workbooks: set the grid lines, the tab colour and the page setup](2026-11-29-xlsx-grid-lines-tab-colour-page-setup.md) | accepted |
| 2026-11-29 | [Workbooks: set the headers and footers, the print area and titles, and the tab a workbook opens on](2026-11-29-xlsx-headers-print-area-active-tab.md) | accepted |
| 2026-11-29 | [Workbooks: read and write the hyperlinks of cells](2026-11-29-xlsx-hyperlinks.md) | accepted |
| 2026-11-29 | [Render: values calculated first, conditional formats a formula decides](2026-11-29-xlsx-render-values.md) | accepted |
| 2026-11-29 | [Workbooks: read and write the runs of rich text cells](2026-11-29-xlsx-rich-text-runs.md) | accepted |
| 2026-11-29 | [Workbooks: write one side of a border and every alignment part](2026-11-29-xlsx-style-border-sides-indent.md) | accepted |
| 2026-11-29 | [Workbooks: list the cells that carry a style and no value](2026-11-29-xlsx-styled-empty-cells.md) | accepted |
| 2026-11-29 | [Workbooks: put style parts back to their default, and copy a cell's style](2026-11-29-xlsx-style-reset-and-copy.md) | accepted |
| 2026-11-29 | [Workbooks: anchor colour scales and data bars on values, and size a note](2026-11-29-xlsx-scale-thresholds-note-size.md) | accepted |
| 2026-11-30 | [Date controls: names in more languages, and an explicit fallback](2026-11-30-docx-date-control-names.md) | accepted |
| 2026-11-30 | [Workbooks: calculate EXPAND, TEXTSPLIT, the LAMBDA family, GROUPBY and PIVOTBY](2026-11-30-xlsx-calc-lambda-and-grouping.md) | accepted |
| 2026-12-01 | [Workbook render: right-to-left text and right-to-left sheets](2026-12-01-xlsx-render-right-to-left.md) | accepted |
| 2026-12-01 | [Fillable PDF forms: fields in every text box the PDF draws](2026-12-01-docx-pdf-form-fields-in-text-boxes.md) | accepted |
| 2026-12-01 | [A JavaScript package at every release, and a web demo](2026-12-01-javascript-package-and-demo.md) | accepted |
| 2026-12-01 | [Workbooks: compact style records, `Style.to_dict()` and `copy_style` from a range](2026-12-01-xlsx-style-records.md) | accepted |
| 2026-12-01 | [The JavaScript checks of CI: two builds side by side](2026-12-01-parallel-javascript-builds.md) | accepted |
| 2026-12-01 | [Workbook render: a display locale for separators, short dates and names](2026-12-01-xlsx-render-locale.md) | accepted |
| 2026-12-01 | [Workbooks: copy rows like a block, and write stop_if_true on conditional formats](2026-12-01-xlsx-copy-rows.md) | accepted |
| 2026-12-01 | [CI: Rust caches that outlive runner image updates, and a timeout on every job](2026-12-01-rust-cache-key-and-job-timeouts.md) | accepted |
| 2026-12-02 | [One slide laid out or rendered costs one slide](2026-12-02-pptx-one-slide-layout-and-render.md) | shipped |
| 2026-12-02 | [Google Slides: classic comments and a check of what it shows differently](2026-12-02-pptx-google-slides-interop.md) | shipped |
| 2026-12-02 | [Workbooks: comment threads that Google Sheets shows, and reading them back](2026-12-02-xlsx-threads-google-sheets.md) | accepted |
| 2026-12-02 | [Duplicate one shape](2026-12-02-pptx-duplicate-shape.md) | shipped |
| 2026-12-03 | [Finding a handle's story without listing every story](2026-12-03-docx-owner-story-lookup.md) | shipped |
| 2026-12-03 | [An edit of one cell paragraph costs that paragraph](2026-12-03-docx-cell-paragraph-edit.md) | accepted |
| 2026-12-03 | [Conda packages are built on each platform and published from Linux](2026-12-03-conda-published-from-linux.md) | accepted |
| 2026-12-03 | [The default column width as the sheet stores it](2026-12-03-xlsx-stored-default-column-width.md) | accepted |
| 2026-12-03 | [A save over the source refuses a file that changed since the open](2026-12-03-save-over-source-if-unchanged.md) | accepted |
| 2026-12-03 | [Whether a cell font sets its own size or inherits it](2026-12-03-xlsx-font-size-own-or-inherited.md) | accepted |
| 2026-12-03 | [diff --form: the form of two versions of a workbook](2026-12-03-xlsx-diff-form.md) | accepted |
| 2026-12-05 | [A picture the render leaves out is reported; large PNGs and SVGs are drawn](2026-12-05-render-left-out-pictures.md) | accepted |
| 2026-12-05 | [docx diff --form: the form of two versions of a document](2026-12-05-docx-diff-form.md) | accepted |
| 2026-12-05 | [A search of the Python API](2026-12-05-api-search.md) | accepted |
| 2026-12-05 | [Paragraphs inside a block content control read flat and have a page](2026-12-05-docx-block-control-paragraphs.md) | accepted |
| 2026-12-06 | [docx: list the fields of a document with their place](2026-12-06-docx-field-list.md) | accepted |
| 2026-12-06 | [A move at the end of a redline resolves alone as Word resolves it](2026-12-06-resolve-a-final-move-alone.md) | accepted |
| 2026-12-06 | [The agent guide lives in the tool](2026-12-06-agent-guide-in-the-tool.md) | accepted |
| 2026-12-06 | [The traps found while moving the skills' facts](2026-12-06-traps-found-moving-the-skills.md) | accepted |
| 2026-12-07 | [docx: scoped replacements and tracked loops cost their own block](2026-12-07-docx-scoped-replacement-loops.md) | accepted |
| 2026-12-07 | [Matching across a deleted paragraph mark](2026-12-07-docx-match-across-deleted-paragraph-mark.md) | accepted |
| 2026-12-11 | [Comparing beside a bookmark start between paragraphs](2026-12-11-docx-compare-body-level-bookmarks.md) | accepted |
| 2026-12-11 | [One suite, every commit, under five minutes](2026-12-11-one-suite-under-five-minutes.md) | accepted |
| 2026-12-11 | [docx: what a read costs in memory, and the budget that bounds it](2026-12-11-docx-read-footprint.md) | accepted |
| 2026-12-12 | [docx: a crate split or no test-mode copy, measured](2026-12-12-docx-crate-split.md) | draft |
| 2026-12-12 | [Columns across continuous section breaks, balanced as Word does](2026-12-12-continuous-column-balancing.md) | accepted |
| 2026-12-12 | [docx compare: a bookmark across a moved section, unrelated comment ids, a second w:pPr](2026-12-12-docx-compare-bookmark-across-moved-section.md) | accepted |
| 2026-12-12 | [PowerPoint edits commit what they wrote](2026-12-12-pptx-incremental-commit.md) | accepted |
| 2026-12-12 | [Package maps shared fragment by fragment](2026-12-12-opc-shared-part-maps.md) | accepted |
| 2026-12-14 | [`validate --fix`: rewrite the faults of form that cannot change what a file shows](2026-12-14-validate-fix.md) | accepted |
| 2026-12-14 | [docx `validate --fix`, and why xlsx has none](2026-12-14-docx-validate-fix.md) | accepted |
| 2026-12-14 | [docx: a run's `w:rPr` written twice or after its content, read as Word reads it](2026-12-14-docx-repeated-run-properties.md) | accepted |

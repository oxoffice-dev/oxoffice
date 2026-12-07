---
date: 2026-12-07
status: accepted
scope: docx, perf
---

# docx: scoped replacements and tracked loops cost their own block

## Context

Issue #952, the performance part (its three reading defects are not here).
Since #950 a scoped replacement starts from the complex fields open before
its block (a TOC, a REF over paragraphs). The in-place routes find them by
walking every body paragraph before the target with a cheap look
(`open_fields_before_body_slot` / `_paragraph`, `replace.rs:215`, `:230`;
`OpenFields::advance`, `placeholder.rs:2152`). A tracked edit also takes its
revision ids from `DocumentIdentifiers::free_revision_ids`
(`identifiers.rs:1487`), which scans from id 0 past every id held by a
revision, a comment or a bookmark.

Measured on a `scaling` wheel of v0.18.0 (Linux), a Word-like body: each
paragraph "alpha beta k gamma" in three runs with a bookmark, a 20-entry TOC
with a PAGEREF per entry, Word's identifiers on every paragraph and run. The
loop is `for p in paragraphs: p.replace_text("alpha", "omega")`.

| Loop | Total | First call | Last call |
|---|---|---|---|
| 1,000, untracked | 2.9 s | 3.2 ms | 3.0 ms |
| 4,000, untracked | 14.1 s | 2.9 ms | 3.6 ms |
| 1,000, tracked | 6.2 s | 5.8 ms | 8.6 ms |
| 4,000, tracked | 32.7 s | 7.4 ms | 11.5 ms |

Where the time goes (in-process sampling, `pprof` at 1 kHz, 4,000 paragraphs):

| Share of a call | Tracked, calls 0-299 | Tracked, calls 3,000-3,999 | Untracked, calls 3,000-3,999 |
|---|---|---|---|
| open-field look | 1 % | 28 % | 25 % |
| `free_revision_ids` | 15 % | 15 % | - |
| `word_block_owners` (Python) | 43 % | 26 % | 22 % |

- **The look grows with the paragraphs before the target**, and four times
  faster in a tracked loop: a paragraph already edited holds a `w:ins` and a
  `w:del`, which the look reads into (`revision_may_hold_field_mark`).
- **`free_revision_ids` grows with every id of the shared sequence**: already
  1 ms on the first call (4,000 bookmark ids scanned, three hash lookups
  each), more with each revision written. `reserve_bookmark_id`
  (`identifiers.rs:1367`) scans the same way, and `reserve_comment_id`
  copies the whole comment id set on each call.
- **`word_block_owners` does not grow.** It costs the edited block: the same
  frames early and late (`body_item_owners` re-reading the paragraph's
  revisions through the field admission), nothing that walks the document.
  It is about 3 ms, the largest fixed share of a tracked call.
- **The Rust facade's scoped calls cost the whole document, for another
  reason.** `Document::try_replace_text_at`, tracked or not, takes the staged
  route (it reopens and proves the main part, `reopen_staged`,
  `prove_scoped_main_source`): 4.5 s a call at 1,000 paragraphs and 17 s at
  4,000, wherever the target is. The open-field read (`tracked.rs:180`,
  `open_fields_at`) is under 5 % of that. Python reaches the in-place routes
  (`replace_text_in_block`, `replace_cell_text_in_block`) through its owner
  inventory, which maps a location to its block.
- **The scaling harness cannot see these terms.** At 25 against 400
  paragraphs the look adds about 0.15 ms against its 5 ms floor, so no
  replacement call is in `GROWING` (the set is empty) and #950 passed it.

## Decision

Accepted by the maintainer: two changes, in two pull requests.

**1. One floor for each id sequence (this PR).**

- The revision, comment and bookmark id sets keep, with them, a floor for
  each allocator that searches the lowest free id: revisions over the three
  sets, bookmarks over bookmarks and revisions. Every id below a floor is
  held, so a search starts at its floor. An insertion needs no care (the
  floor stays a lower bound); a removal (the undo of a reservation,
  `retire_authored_comment_ids`) lowers it to the removed id. A search is
  then amortized O(1). Ids stay the smallest free, as today and as
  `identifiers.rs:2340` pins.
- `reserve_comment_id` keeps the highest comment id instead of copying the
  set, and recomputes it only when the set changed some other way.
- Debug builds check each search against a scan from 0.
- Tests: a unit test of the floors (advance over a loop, fall back on a
  removal and on an undo, ids still the smallest free) and a Rust test of a
  tracked loop over a body of bookmarks (state, not time, so it runs in debug
  CI). No timed 4,000-paragraph test.

**2. The Rust facade's scoped replacement in place (another pull request,
branch `perf/docx-rust-scoped-replace-in-place`).**
`Document::try_replace_text_at*` and `try_replace_text_in_cell*` for a direct
body paragraph take the in-place route Python already uses
(`replace_text_in_block`, `replace_cell_text_in_block`) instead of the staged
whole-document route, which reopens and proves the main part on every call.

**Not done, and why.**

- **An index of the open fields across body blocks** (15 to 25 % of a call in
  a long loop): a cache with an invalidation gate on the core edit path, kept
  across in-place edits. The complexity is not worth that share.
- **A fast path for `word_block_owners`**: a fixed cost of about 3 ms that
  does not grow with the document.
- **Matching across a deleted paragraph mark**: stays in #952.

## Links

- Issue #952; pull request #950 (the look, its reviews' measurements).
- [Edit cost at the root](2026-11-21-edit-cost-at-the-root.md),
  [publishing the one block an edit touched](2026-11-21-edit-cost-one-block-publication.md).

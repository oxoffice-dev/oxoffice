---
date: 2026-12-07
status: draft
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

**A. An index of the fields open across body blocks, kept with the body.**

- `DocumentModel` (`document.rs:856`) holds a lazily built
  `OnceLock<Arc<BodyFieldIndex>>`: for each top-level body block whose walk
  applies a field mark, its slot and the `OpenFields` after it, in slot
  order. Built by one walk of the body with today's look, on first need.
- `DerefMut` clears it, next to `opening_clone`. That is the one gate: the
  model's `value` is private, nothing in `oxoffice-docx` or the Python crates
  reaches it otherwise (no `unsafe`, no direct field access), and every
  Python edit is a `Document` call. A staged clone, a swap of the whole
  document or an `into_inner` carries the index that belongs to its own
  value. Header, footer, note and comment stories are not indexed: their
  scoped routes read their own part, which does not grow with the body.
- The fields open before slot `s` are those after the last indexed block
  before `s` (a binary search). Before a paragraph inside a table or a block
  control, the walk adds the paragraphs of that block before it, and only
  when the block is indexed: a block with no mark adds nothing.
- **Kept across in-place edits.** `edit_in_place` keeps the index it found
  before running the edit. At the end of the outermost call, for each
  `BodyBlocks { slot, count }` unit and its new count, it walks the new
  blocks from the fields open at `slot`. When the fields open after them
  equal those after the old blocks, it puts the index back: the unit's
  entries replaced by the new blocks' own, the later slots moved by the
  change in count (an O(indexed blocks) shift, none for a one-block
  replacement). Otherwise, the index stays cleared and is rebuilt on next
  need. Equal means the same stack of open fields (code, result read,
  holding text) and the same holding count, field numbers aside: they only
  tell fields apart within one walk. Comparing stops at a shared stack tail,
  so a hostile stack of 100,000 open fields costs nothing more.
- The other units keep the index: none of them writes a body paragraph's
  content (`SectionProperties`, `BodySection`, `Background` write only
  section and background properties). A refused or unwound edit puts the
  units back, and the index it kept with them.
- Debug builds check every answer of the index against the walk it
  replaces, as #950 checks the look against the walk.
- `OpenFields::advance` reports whether it applied a mark;
  `OpenFields::same_fields` compares two states as above.

**B. One floor for each id sequence.**

- The revision, comment and bookmark id sets move into one type that alone
  can change them and keeps, for each allocator that searches the lowest
  free id, a floor below which every id is held: revisions over the three
  sets, bookmarks over bookmarks and revisions. A search starts at its
  floor; a hold moves it up past held ids; a removal (the undo of a
  reservation, `retire_authored_comment_ids`) moves it down to the id. A
  search is then amortized O(1). Ids stay the smallest free, as today and
  as `identifiers.rs:2340` pins.
- `reserve_comment_id` keeps the highest comment id instead of copying the
  set, recomputed only when that id is removed.
- Debug builds check each search against a scan from 0.

**Deliberately not.**

- The Rust facade's staged scoped route (`try_replace_text_at` and its
  tracked twin): the index would not change its cost. The open question
  below.
- `word_block_owners` and the other fixed costs of a call (about 2.9 ms
  untracked, 6.4 ms tracked after this work, in the unoptimised `scaling`
  profile): they are flat. A loop becomes linear; it does not get
  ten times faster. At 4,000 paragraphs that is about 12 s untracked
  (from 14.1) and 26 s tracked (from 32.7); the gain grows with the
  document.
- An index keyed by block identity, or kept in `MainBodyScans`: the slots
  shift cheaply, and `MainBodyScans` describes serialized bytes, which are
  not refreshed on every model edit.
- A flag "no field crosses a block": a TOC raises it in most real documents.

## Plan

Two pull requests, independent; B is the smaller and goes first.

1. **`perf(docx): revision, bookmark and comment ids from a floor`** (B,
   about 200 lines with tests, `identifiers.rs` and its callers).
   - Unit tests: the floor through holds, an undo that frees an id below it,
     ids interleaved across the three kinds as Word writes them, a reopen;
     the smallest id is still given.
   - Rust integration test: after K tracked replacements in a body of B
     bookmarks, the floor is past B + 2K (state, not time, so it runs in
     debug CI).
2. **`perf(docx): an index of the fields open across body blocks`** (A,
   about 350 lines with tests: `placeholder.rs`, `document.rs`,
   `replace.rs`, `edit_in_place.rs`).
   - Correctness, Rust, each tracked and untracked, on `try_replace_text_at`
     and the in-place routes (`replace_text_in_block`,
     `replace_cell_text_in_block`): an edit between two calls that opens a
     REF over the next paragraphs (the next call refuses its text) and one
     that closes it (the next call replaces it); a paragraph inserted and
     one removed before an open field's result (slots shift); a cell after
     a table that leaves a field open; a refused call, then a call that
     must still see the field.
   - The index is kept: a loop of in-place replacements over every
     paragraph builds it once (a hidden `Document` probe, asserted in the
     test).
   - Debug cross-check on: every debug test proves the index against the
     walk.
3. **Both: a Python scaling test of the loop.** A new dimension in
   `test_docx_scaling.py` (as the table and long-cell ones): the paragraphs
   before the target hold the shape a tracked loop leaves (runs in tracked
   insertions and deletions, bookmarks, a field closed in each), sized so
   that v0.18.0 fails it; `Paragraph.replace_text`, `Cell.replace_text`,
   `Document.replace_text_at`, tracked and untracked, flat under `RATIO`.
   It lands with the first PR, its calls in `GROWING` tied to #952, and each
   PR moves the calls it makes flat out of the set. The PR shows the
   4,000-paragraph loops of the Context before and after.

Open questions for the maintainer:

- The Rust facade's `try_replace_text_at` costs the whole document per call
  (seconds on a 1,000-paragraph body in the `scaling` profile). A separate
  issue to route a direct body paragraph to the in-place route from Rust?
- `word_block_owners` is a third of a tracked call, flat: leave it, or a
  follow-up that gives a paragraph of plain runs and plain revisions the
  fast owners `plain_paragraph_owners` gives a plain paragraph?

## Links

- Issue #952; pull request #950 (the look, its reviews' measurements).
- [Edit cost at the root](2026-11-21-edit-cost-at-the-root.md),
  [publishing the one block an edit touched](2026-11-21-edit-cost-one-block-publication.md).

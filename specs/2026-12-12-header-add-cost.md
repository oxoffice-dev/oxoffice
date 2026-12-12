---
date: 2026-12-12
status: accepted
scope: docx
---

# What an add to a header costs

## Context

Refs #999. An add to a header (`HeaderFooter.add_paragraph`, `add_table`, a
text watermark) cost about 220 KB for each paragraph already in that header,
and on a real file of 2950 paragraphs, 9 sections and 28 header and footer
parts, every header add cost 147 MB and 0.48 s, where a body add costs 1 MB.

Measured with the alloc-counter wheel, these are the costs:

- **147 MB: the section stories, read again and again.** The Python owner
  index lists the story of each section, header and footer (6 for each
  section). Each lookup walked every earlier section and ran a typed read
  (`CT_HdrFtr::from_xml`) of each part it referenced, to check that a
  section can show it. That made about 270 typed reads for each call, twice
  for each add. This is not a cost every first edit pays: only header
  edits pay it.
- **6 KB (a plain paragraph) to 14 KB (a form field) for each header
  paragraph: a typed read of the part just written**, to check that it can
  still be shown.
- **0.4 KB (a plain paragraph) to 5 KB (a form field) for each header
  paragraph: a second item scan of the story**, to know where the block was
  added.
- **About 120 KB for each header paragraph: the Python owner index reads
  every owner of the edited part again** (`WordPieces::read_part`). A story
  location carries its part's fingerprint, so after an edit, every owner of
  the part gets a new address.

## Decision

- What each header or footer part's bytes say (whether a section can show
  it, and its root story owner) is read once for each content. It is keyed
  by the part's length and hash, and shared with staged clones.
  `section_story_table` gives every section's six stories in one walk.
- An insert into a header or footer part keeps that read for the bytes it
  writes. This holds when the part was usable and the inserted fragment reads
  usable on its own in the part's root, because the typed reader reads each
  child of the root on its own. A debug assertion checks this against the
  full read. A unit test checks that the read is kept; the band below is
  too wide to see it.
- `Document::append_content` (doc hidden) returns the item index of the
  first block it adds. For a header or footer part, it takes that index from
  the insert's own scan.
- The owner index still re-reads the part's owners. Changing that means
  splicing the owners of a part piece, a size-L redesign of the binding's
  part pieces. Real headers hold a few paragraphs, so the risk is not worth
  it. The scaling test records this cost as a band: a header-length
  dimension (headers of N and 4N paragraphs) with a ceiling of 200 KB for
  each header paragraph.
- The end insert still resolves its slot in full, at about 0.5 KB for each
  plain paragraph. That is not worth a second route.

## Result

| Measure | Before | After |
|---|---|---|
| Header add on the 2950-paragraph file | 147 MB, 0.48 s | first add 17 MB, 0.06 s (the reads fill); then 1.7 MB, 0.01 s |
| Cost for each header paragraph | about 220 KB | 126 to 137 KB, all of it the owners read again |
| Other calls that write the header (image watermark, link) | | 12 to 446 B for each header paragraph |

---
date: 2026-12-12
status: accepted
scope: pptx, perf
---

# PowerPoint edits commit what they wrote

## Context

After #1004, 116 public PowerPoint calls still allocate for every slide of
the deck (`GROWING_BANDS` in `test_pptx_scaling.py`, 3.5 to 22 KB a slide).
Every one commits through `Presentation::reopen`: the staged package is
reread (`OpcPackage::reread`) and opened again (`from_package_reusing`,
`Parsed::of`, `MediaStore::rescan`).

Measured with a counting allocator, a deck of 5 and one of 20 slides of the
scaling decks, the slide each counted call adds first included (the bytes
each slide added costs, `scaling` profile, a Python call through the
binding):

| Step | `CoreProperties.title` | `SlideTransition.type` | `Slide.notes_text` |
| --- | ---: | ---: | ---: |
| before the commit (the edit) | 650 | 45 | 3847 |
| staging | 895 | 896 | 898 |
| `reread`: graph checks | 1546 | 1583 | 1690 |
| `reread`: content types written and parsed | 3849 | 3756 | 3714 |
| `reread`: relationships written, parsed, put back | 3079 | 3501 | 3501 |
| media store rescanned | 632 | 632 | 632 |
| presentation part parsed | 2179 | 2179 | 2179 |
| slide records looked up | 126 | 126 | 126 |
| `Parsed::of` | 550 | 550 | 550 |

Four causes:

1. `reread` checks and writes the whole package: every part name, every
   relationship set, and the content types and the relationship sets an edit
   changed are written whole and parsed again (the presentation's
   relationships and the content types list every slide).
2. The presentation part changes with the slide list (the counted calls run
   after a slide is added in place), and parsing it costs 2.2 KB a slide for
   a list that grows by 32 bytes of XML a slide: each `sldId` copies the
   namespace bindings in scope twice.
3. The derived indexes are rebuilt from the whole package: the media store
   (every media part, a map from bytes to hash), the field identities and
   the records of `Parsed` (maps keyed by every part).
4. The first write to a package map after a clone copies the whole map
   (`oxoffice_opc::Shared` is a copy on write of a `HashMap`): the parts, the
   relationships of every part (each set copied item by item, about 1.4 KB a
   slide), the content type overrides.

## Decision

A commit costs what the edit wrote, not the deck. The commit keeps its
shape (stage, reread, reopen); each step reads what differs from the last
opening instead of the whole package. The user chose (b), the incremental
commit, first, and (a), persistent maps, only if the measures still call for
it (see Outcome: they are the main slope left, and not small, so they are
reported, not done).

- **`OpcPackage::reread` checks only what differs from `read`** (the trusted
  read or reread the package was edited from, which passed every check of a
  write): new part names and relationship owners (renamed entries, part
  identities), changed or new parts (size, forbidden characters), changed
  relationship sets (identifiers of the items that differ, against all
  others), changed content type overrides (identities). What differs comes
  back alike through a write and a read of those items alone, so nothing is
  written whole: the relationships and content types keep their items, the
  identifier counters are set as a read sets them, and the next save writes
  them from the items. Anything else (a renamed entry, a changed default, an
  item that does not come back alike, any error) falls back to the whole
  reread, which raises the error a write raises. `same_package_as` compares
  the bytes a save writes, not the source a relationship set was read from.
  Word shares this path.
- **The presentation model a staging wrote is kept**
  (`Presentation::reopen_staged`): the part it wrote holds that model's XML,
  and reading it gives the model again when no section edit waits and the
  slide and master lists hold no unmodelled child
  (`CT_Presentation::rereads_alike`). A slide list without unmodelled
  children no longer records the relationship ids read (they only placed
  those children).
- **Namespace bindings are shared** (`oxoffice-pptx-oxml`): entering an
  element that declares no namespace copies nothing (an `Arc`, copied on the
  first declaration). This fixes the parse of every PowerPoint part, not only
  the slide list.
- **The derived indexes carry over**: the media store keeps its entries
  when every media part is the same bytes (`Arc` identity) with the same
  content type, and only rescans the media namers; the slide records of
  `Parsed` are found by their position in the slide list before any lookup
  by name; the field identities are carried and checked by the identity of
  the bytes they were listed from.
- **The notes count of the application properties** asks whether the notes
  text is blank without building it.
- **The safety net stays and gets sharper.** Debug builds (and the `ci`
  profile, which has debug assertions) run every commit twice through
  `checked_commit`: the incremental one, and one that forgets what the last
  opening parsed and reopens through the ZIP, as every commit did before.
  Any difference panics naming the part (content types, a part, a
  relationship set) or the field (the XML of each record, the slide and
  master lists and sizes of the presentation, properties, masters, slides,
  layouts, media, `Parsed`) and showing the lines that differ. The
  presentation model is compared by its XML and its public lists, not by
  its whole `Debug`: a reparse keeps the same XML with different
  bookkeeping (namespaces kept on the root or as raw attributes). Release
  and `scaling` builds skip it, so the scaling tests measure the real path.

Not done here: the Word and Excel commit paths (reported in the pull
request), the cost of an in-place slide add itself (`SlideCollection.*`,
which write the slide list), and anything that changes what a save writes:
saves stay byte-identical, unmodelled XML verbatim.

## Plan

One pull request, `Refs #999` (or `Closes` if the sets end empty, or the
rest is accepted with its reason written in the test).

1. `reread` incremental (oxoffice-opc), with `same_package_as` on written
   bytes. Checked by the opc, pptx and docx suites (their debug oracles
   compare every reread with the ZIP).
2. Shared namespace bindings; the presentation model kept by
   `reopen_staged`; the oracle compares the model.
3. Media store and `Parsed` carried over.
4. Each call that becomes flat leaves `GROWING_BANDS`; the bands of the rest
   are measured again. `full-checks.yml` before ready.

## Outcome

Measured again the same way (2026-12-12, `scaling` profile, through the
binding), the bytes each slide added costs:

| Step | before | after |
| --- | ---: | ---: |
| `reread` | about 8 000 | about 0 |
| presentation part parsed | 2 179 | 0 (kept) |
| media store rescanned | 632 | 32 (namers) |
| `Parsed::of`, slide records | 676 | about 0 |
| notes count | 143 | 0 |
| slide list written | about 108 | about 0 |

`SlideCollection.move` left `GROWING_BANDS`; the other 115 calls went from
3.5 to 22 KB a slide down to 0.27 to 6 KB (the slide imports to 12.8 KB).
Rebased on #1024 (the relationships shared owner by owner, the part of (a)
done in parallel), `Hyperlink.address` and `Hyperlink.target_slide` are
flat too, and the 113 calls left cost 0.27 to 4.2 KB a slide (the slide
imports 11.4 KB), in four bands measured again.

What is left is cause 4 on the other maps, the first write to a package
map after a clone: the parts and the content type overrides (about 200
bytes a slide for the parts map in staging, about 700 for the core and
application property edits, 1.4 KB for a notes edit), and about 130 bytes a
slide in the binding's carried parts. Persistent maps (`imbl` 7, MPL-2.0,
pure Rust) would make those writes O(log n), but they change the maps of
`OpcPackage`, which Word, Excel and PowerPoint all read and write: not
small, and a new dependency. They are reported in issue #999 with these
numbers, not done here.

## Links

- Issue #999 ("State after #1004")
- #1004 (shared package maps, first half)
- #1024 (relationships shared owner by owner)
